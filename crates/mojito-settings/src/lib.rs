slint::include_modules!();

mod catalog;
mod draft;
pub mod keysym;
mod platform;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use mojito_core::config;
use mojito_core::{ConfigStore, PhysicalKey, SwitcherTrigger};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::keyboard::{ModifiersState, PhysicalKey as WinitKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Image, ModelRc, SharedString, Timer, TimerMode, VecModel};

use draft::{Draft, Press};

pub use platform::{CatalogApp, LayoutInfo, SystemHost};
pub use slint::winit_030::winit::keyboard::KeyCode;

pub trait Host {
    fn permission_ready(&self) -> bool;
    fn request_permission(&self);
    fn reset_permission(&self);
    fn remap_installed(&self) -> bool;
    fn set_remap(&self, install: bool) -> Result<(), String>;
    fn hint_layouts(&self) -> Vec<LayoutInfo>;
    fn use_hint_layout(&self, id: Option<String>);
    fn glyph(&self, key: PhysicalKey) -> Option<char>;
    fn app_icon(&self, id: &str) -> Option<Image>;
    fn scan_apps(&self, done: Sender<Vec<CatalogApp>>);
    fn config_saved(&self);
}

const PERMISSION_POLL: Duration = Duration::from_secs(1);
const SAVED_STATUS_FOR: Duration = Duration::from_secs(4);
const CATALOG_POLL: Duration = Duration::from_millis(30);
const FOLLOW_CURRENT_LAYOUT: &str = "Follow current layout";

pub fn run(settings_path: PathBuf) {
    let store = Arc::new(ConfigStore::open(settings_path));
    let host = SystemHost::open(&store.handle().load());
    let backend = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_window_attributes_hook(platform::window_attributes)
        .select();
    if let Err(error) = backend {
        eprintln!("mojito: settings window backend: {error}");
        return;
    }
    let app = match SettingsApp::open(store, Rc::new(host)) {
        Ok(app) => app,
        Err(error) => {
            eprintln!("mojito: settings window: {error}");
            return;
        }
    };
    app.listen_to_keyboard();
    Timer::single_shot(Duration::ZERO, platform::activate_window);
    if let Err(error) = app.ui.run() {
        eprintln!("mojito: settings window: {error}");
    }
}

pub struct SettingsApp {
    pub ui: SettingsWindow,
    state: Rc<State>,
}

struct LayoutChoice {
    name: String,
    id: Option<String>,
}

enum Catalog {
    Idle,
    Loading(Receiver<Vec<CatalogApp>>),
    Ready(Vec<CatalogApp>),
}

struct State {
    ui: slint::Weak<SettingsWindow>,
    store: Arc<ConfigStore>,
    host: Rc<dyn Host>,
    draft: RefCell<Draft>,
    catalog: RefCell<Catalog>,
    matches: RefCell<Vec<CatalogApp>>,
    icons: RefCell<HashMap<String, Option<Image>>>,
    layouts: Vec<LayoutInfo>,
    remap_installed: Cell<bool>,
    modifiers: Cell<ModifiersState>,
    status_timer: Timer,
    permission_timer: Timer,
    catalog_timer: Timer,
}

impl SettingsApp {
    pub fn open(store: Arc<ConfigStore>, host: Rc<dyn Host>) -> Result<Self, slint::PlatformError> {
        let ui = SettingsWindow::new()?;
        let draft = Draft::from_config(&store.handle().load());
        let state = Rc::new(State {
            ui: ui.as_weak(),
            layouts: host.hint_layouts(),
            remap_installed: Cell::new(host.remap_installed()),
            draft: RefCell::new(draft),
            store,
            host,
            catalog: RefCell::new(Catalog::Idle),
            matches: RefCell::new(Vec::new()),
            icons: RefCell::new(HashMap::new()),
            modifiers: Cell::new(ModifiersState::empty()),
            status_timer: Timer::default(),
            permission_timer: Timer::default(),
            catalog_timer: Timer::default(),
        });

        let settings = ui.global::<Settings>();
        let permission_ready = state.host.permission_ready();
        settings.set_permission_ready(permission_ready);
        settings.set_pane(if permission_ready {
            Pane::Apps
        } else {
            Pane::System
        });
        settings.set_triggers(strings(
            SwitcherTrigger::ALL
                .iter()
                .map(|t| platform::trigger_name(*t)),
        ));
        settings.set_titlebar_inset(platform::TITLEBAR_INSET);
        settings.set_version(env!("CARGO_PKG_VERSION").into());

        wire_actions(&ui, &state);
        let weak = Rc::downgrade(&state);
        state
            .permission_timer
            .start(TimerMode::Repeated, PERMISSION_POLL, move || {
                if let Some(state) = weak.upgrade() {
                    state.refresh_permission();
                }
            });
        state.render();
        Ok(Self { ui, state })
    }

    pub fn press_key(&self, code: KeyCode, with_modifiers: bool) -> bool {
        self.state.press_key(code, with_modifiers)
    }

    fn listen_to_keyboard(&self) {
        let state = self.state.clone();
        self.ui
            .window()
            .on_winit_window_event(move |_, event| match event {
                WindowEvent::ModifiersChanged(modifiers) => {
                    state.modifiers.set(modifiers.state());
                    EventResult::Propagate
                }
                WindowEvent::Focused(false) => {
                    state.cancel_capture();
                    EventResult::Propagate
                }
                WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                    let WinitKey::Code(code) = event.physical_key else {
                        return EventResult::Propagate;
                    };
                    let modifiers = state.modifiers.get();
                    let command = modifiers.super_key() || modifiers.control_key();
                    if command && matches!(code, KeyCode::KeyW | KeyCode::KeyQ) {
                        let _ = slint::quit_event_loop();
                        return EventResult::PreventDefault;
                    }
                    if event.repeat && state.draft.borrow().capturing.is_some() {
                        return EventResult::PreventDefault;
                    }
                    if state.press_key(code, !modifiers.is_empty()) {
                        EventResult::PreventDefault
                    } else {
                        EventResult::Propagate
                    }
                }
                _ => EventResult::Propagate,
            });
    }
}

fn wire_actions(ui: &SettingsWindow, state: &Rc<State>) {
    let actions = ui.global::<Actions>();
    let on = |f: fn(&State)| {
        let state = state.clone();
        move || f(&state)
    };
    let on_index = |f: fn(&State, usize)| {
        let state = state.clone();
        move |i: i32| f(&state, i as usize)
    };
    actions.on_capture(on_index(|s, row| {
        s.draft.borrow_mut().capturing = Some(row);
        s.render();
    }));
    actions.on_remove(on_index(|s, row| {
        s.draft.borrow_mut().remove(row);
        s.save();
    }));
    actions.on_open_catalog({
        let state = state.clone();
        move || state.open_catalog()
    });
    actions.on_close_catalog(on(State::close_catalog));
    actions.on_query_edited(on(State::render));
    actions.on_add(on_index(State::add_from_catalog));
    actions.on_choose_trigger(on_index(|s, i| {
        s.draft.borrow_mut().trigger = SwitcherTrigger::ALL[i];
        s.save();
    }));
    actions.on_step_tap({
        let state = state.clone();
        move |up| {
            state.draft.borrow_mut().step_tap(up);
            state.save();
        }
    });
    actions.on_choose_layout(on_index(State::choose_layout));
    actions.on_request_permission(on(|s| s.host.request_permission()));
    actions.on_reset_permission(on(|s| s.host.reset_permission()));
    actions.on_toggle_remap(on(State::toggle_remap));
    actions.on_drag_window(on(|s| {
        if let Some(ui) = s.ui.upgrade() {
            ui.window().with_winit_window(|window| window.drag_window());
        }
    }));
}

impl State {
    fn press_key(&self, code: KeyCode, with_modifiers: bool) -> bool {
        let press = self
            .draft
            .borrow_mut()
            .press(keysym::physical(code), with_modifiers);
        match press {
            Press::NotCapturing => return false,
            Press::Ignored => {}
            Press::Cancelled => self.render(),
            Press::Assigned => self.save(),
            Press::Reserved => self.set_status(
                "That key is reserved (Caps Lock, Esc, Return, E, Tab)",
                Tone::Error,
                None,
            ),
            Press::Unmappable => self.set_status("That key can't be a trigger", Tone::Error, None),
        }
        true
    }

    fn cancel_capture(&self) {
        if self.draft.borrow_mut().capturing.take().is_some() {
            self.render();
        }
    }

    fn open_catalog(self: &Rc<Self>) {
        self.draft.borrow_mut().capturing = None;
        if let Some(ui) = self.ui.upgrade() {
            let settings = ui.global::<Settings>();
            settings.set_query(SharedString::new());
            settings.set_highlighted(0);
            settings.set_catalog_open(true);
        }
        if matches!(*self.catalog.borrow(), Catalog::Idle) {
            let (done, results) = mpsc::channel();
            *self.catalog.borrow_mut() = Catalog::Loading(results);
            self.host.scan_apps(done);
            let weak = Rc::downgrade(self);
            self.catalog_timer
                .start(TimerMode::Repeated, CATALOG_POLL, move || {
                    if let Some(state) = weak.upgrade() {
                        state.poll_catalog();
                    }
                });
        }
        self.render();
    }

    fn poll_catalog(&self) {
        let arrived = match &*self.catalog.borrow() {
            Catalog::Loading(results) => results.try_recv().ok(),
            _ => None,
        };
        if let Some(apps) = arrived {
            *self.catalog.borrow_mut() = Catalog::Ready(apps);
            self.catalog_timer.stop();
            self.render();
        }
    }

    fn close_catalog(&self) {
        if let Some(ui) = self.ui.upgrade() {
            let settings = ui.global::<Settings>();
            settings.set_catalog_open(false);
            settings.set_query(SharedString::new());
        }
    }

    fn add_from_catalog(&self, index: usize) {
        let Some(app) = self.matches.borrow().get(index).cloned() else {
            return;
        };
        if self.draft.borrow().is_pinned(&app.bundle_id) {
            self.set_status(
                format!("{} is already pinned", app.name),
                Tone::Neutral,
                None,
            );
            return;
        }
        self.draft.borrow_mut().pin(&app.name, &app.bundle_id);
        self.close_catalog();
        self.save();
    }

    fn choose_layout(&self, index: usize) {
        let id = self
            .layout_choices()
            .into_iter()
            .nth(index)
            .and_then(|choice| choice.id);
        self.host.use_hint_layout(id.clone());
        self.draft.borrow_mut().hint_layout = id;
        self.save();
    }

    fn toggle_remap(&self) {
        let install = !self.remap_installed.get();
        match self.host.set_remap(install) {
            Ok(()) => {
                let installed = self.host.remap_installed();
                self.remap_installed.set(installed);
                let text = if installed {
                    "Remap installed"
                } else {
                    "Caps Lock restored"
                };
                self.set_status(text, Tone::Neutral, None);
            }
            Err(error) => self.set_status(error, Tone::Error, None),
        }
        self.render();
    }

    fn refresh_permission(&self) {
        let ready = self.host.permission_ready();
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<Settings>().set_permission_ready(ready);
        }
    }

    fn save(&self) {
        let draft = self.draft.borrow().clone();
        let unkeyed = draft.unkeyed();
        let (next, warnings) = config::validate(draft.apply_to(&self.store.handle().load()));
        let next = self.store.with_disk_labels(next);
        let (text, tone) = match self.store.save(next) {
            Ok(()) => {
                self.host.config_saved();
                let mut text = if unkeyed > 0 {
                    format!("Saved · {unkeyed} app(s) still need a trigger key")
                } else {
                    "Saved".to_string()
                };
                for warning in &warnings {
                    text.push_str(" · ");
                    text.push_str(&warning.0);
                }
                let tone = if !warnings.is_empty() && unkeyed == 0 {
                    Tone::Error
                } else if unkeyed > 0 {
                    Tone::Neutral
                } else {
                    Tone::Success
                };
                (text, tone)
            }
            Err(error) => (format!("Save failed: {error}"), Tone::Error),
        };
        self.set_status(text, tone, Some(SAVED_STATUS_FOR));
        self.render();
    }

    fn set_status(&self, text: impl Into<SharedString>, tone: Tone, expires: Option<Duration>) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let settings = ui.global::<Settings>();
        settings.set_status(text.into());
        settings.set_status_tone(tone);
        self.status_timer.stop();
        if let Some(after) = expires {
            let ui = ui.as_weak();
            self.status_timer
                .start(TimerMode::SingleShot, after, move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.global::<Settings>().set_status(SharedString::new());
                    }
                });
        }
    }

    fn icon(&self, id: &str) -> Image {
        self.icons
            .borrow_mut()
            .entry(id.to_string())
            .or_insert_with(|| self.host.app_icon(id))
            .clone()
            .unwrap_or_default()
    }

    fn layout_choices(&self) -> Vec<LayoutChoice> {
        let mut choices = vec![LayoutChoice {
            name: FOLLOW_CURRENT_LAYOUT.to_string(),
            id: None,
        }];
        for layout in &self.layouts {
            choices.push(LayoutChoice {
                name: layout.name.clone(),
                id: Some(layout.id.clone()),
            });
        }
        if let Some(chosen) = self.draft.borrow().hint_layout.clone()
            && !self.layouts.iter().any(|layout| layout.id == chosen)
        {
            choices.push(LayoutChoice {
                name: chosen.clone(),
                id: Some(chosen),
            });
        }
        choices
    }

    fn render(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let settings = ui.global::<Settings>();
        let draft = self.draft.borrow();

        let rows = draft.rows.iter().enumerate().map(|(i, row)| PinnedRow {
            name: row.name.as_str().into(),
            initial: initial(&row.name),
            icon: self.icon(&row.bundle_id),
            detail: row.bundle_id.as_str().into(),
            glyph: row
                .key
                .and_then(|key| self.host.glyph(key))
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default()
                .into(),
            capturing: draft.capturing == Some(i),
        });
        settings.set_pinned(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
        settings.set_tap_ms(draft.tap_max as i32);
        settings.set_trigger(
            SwitcherTrigger::ALL
                .iter()
                .position(|t| *t == draft.trigger)
                .unwrap_or_default() as i32,
        );
        settings.set_remap_installed(self.remap_installed.get());

        let chosen = draft.hint_layout.clone();
        drop(draft);
        let choices = self.layout_choices();
        settings.set_layout(
            choices
                .iter()
                .position(|choice| choice.id == chosen)
                .unwrap_or_default() as i32,
        );
        settings.set_layouts(strings(choices.iter().map(|choice| choice.name.as_str())));

        self.render_catalog(&settings);
    }

    fn render_catalog(&self, settings: &Settings) {
        let catalog = self.catalog.borrow();
        let (phase, all): (CatalogPhase, &[CatalogApp]) = match &*catalog {
            Catalog::Ready(apps) => (CatalogPhase::Ready, apps),
            Catalog::Idle | Catalog::Loading(_) => (CatalogPhase::Loading, &[]),
        };
        let query = settings.get_query();
        let matches: Vec<CatalogApp> = catalog::search(all, &query).into_iter().cloned().collect();
        let draft = self.draft.borrow();
        let rows: Vec<CatalogRow> = matches
            .iter()
            .map(|app| CatalogRow {
                name: app.name.as_str().into(),
                initial: initial(&app.name),
                icon: self.icon(&app.bundle_id),
                detail: app.bundle_id.as_str().into(),
                pinned: draft.is_pinned(&app.bundle_id),
            })
            .collect();
        settings.set_catalog_phase(phase);
        settings.set_catalog_total(all.len() as i32);
        settings.set_catalog(ModelRc::new(VecModel::from(rows)));
        let last = matches.len().saturating_sub(1) as i32;
        settings.set_highlighted(settings.get_highlighted().clamp(0, last));
        *self.matches.borrow_mut() = matches;
    }
}

fn strings<'a>(items: impl Iterator<Item = &'a str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn initial(name: &str) -> SharedString {
    name.chars()
        .next()
        .map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
        .into()
}
