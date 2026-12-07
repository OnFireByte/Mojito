#![allow(dead_code)]

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use i_slint_backend_testing::ElementHandle;
use mojito_core::config::{self, Config, PinnedApp};
use mojito_core::{ConfigStore, PhysicalKey};
use mojito_settings::keysym::physical;
use mojito_settings::{CatalogApp, Host, KeyCode, LayoutInfo, SettingsApp};
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

pub struct FakeHost {
    pub apps: Vec<CatalogApp>,
}

impl Host for FakeHost {
    fn permission_ready(&self) -> bool {
        true
    }
    fn request_permission(&self) {}
    fn reset_permission(&self) {}
    fn remap_installed(&self) -> bool {
        true
    }
    fn set_remap(&self, _install: bool) -> Result<(), String> {
        Ok(())
    }
    fn hint_layouts(&self) -> Vec<LayoutInfo> {
        Vec::new()
    }
    fn use_hint_layout(&self, _id: Option<String>) {}
    fn glyph(&self, _key: PhysicalKey) -> Option<char> {
        None
    }
    fn app_icon(&self, _id: &str) -> Option<slint::Image> {
        None
    }
    fn scan_apps(&self, done: Sender<Vec<CatalogApp>>) {
        done.send(self.apps.clone()).unwrap();
    }
    fn config_saved(&self) {}
}

pub fn app(name: &str, bundle_id: &str) -> CatalogApp {
    CatalogApp {
        name: name.into(),
        bundle_id: bundle_id.into(),
    }
}

pub fn pinned(name: &str, bundle_id: &str, code: KeyCode) -> PinnedApp {
    PinnedApp {
        name: name.into(),
        bundle_id: bundle_id.into(),
        key: key(code),
    }
}

pub fn key(code: KeyCode) -> PhysicalKey {
    physical(code).unwrap()
}

pub struct Session {
    pub app: SettingsApp,
    pub path: PathBuf,
}

pub fn open(test: &str, pinned: Vec<PinnedApp>, apps: Vec<CatalogApp>) -> Session {
    i_slint_backend_testing::init_integration_test_with_mock_time();
    let dir = std::env::temp_dir().join(format!("mojito-settings-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let store = Arc::new(ConfigStore::open(path.clone()));
    store
        .save(Config {
            pinned,
            ..Config::default()
        })
        .unwrap();
    let app = SettingsApp::open(store, Rc::new(FakeHost { apps })).unwrap();
    app.ui.show().unwrap();
    Session { app, path }
}

impl Session {
    pub fn activate(&self, label: &str) {
        let element = ElementHandle::find_by_accessible_label(&self.app.ui, label)
            .next()
            .unwrap_or_else(|| panic!("no element labelled {label:?}"));
        element.invoke_accessible_default_action();
    }

    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.press(c.to_string().into());
        }
    }

    pub fn press_return(&self) {
        self.press(Key::Return.into());
    }

    fn press(&self, text: slint::SharedString) {
        let window = self.app.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    }

    pub fn wait(&self) {
        i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(100));
    }

    pub fn status(&self) -> String {
        self.app
            .ui
            .global::<mojito_settings::Settings>()
            .get_status()
            .to_string()
    }

    pub fn saved(&self) -> Config {
        config::parse(&std::fs::read(&self.path).unwrap()).0
    }
}
