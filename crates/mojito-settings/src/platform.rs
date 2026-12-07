use std::sync::mpsc::Sender;

use mojito_core::config::Config;
use mojito_core::lifecycle::{self, Remap};
use mojito_core::{PhysicalKey, SwitcherTrigger};
use slint::winit_030::winit::window::WindowAttributes;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[cfg(target_os = "macos")]
use mojito_macos as os;
#[cfg(target_os = "windows")]
use mojito_windows as os;

pub use os::apps::catalog::CatalogApp;
pub use os::keyboard::layout::LayoutInfo;

use os::keyboard::caps::CapsMap;
use os::keyboard::{layout, synth};
use os::shell::{permission, status_item};

use crate::Host;

const ICON_PIXELS: usize = 64;

pub const TITLEBAR_INSET: f32 = if cfg!(target_os = "macos") { 28.0 } else { 0.0 };

pub fn trigger_name(trigger: SwitcherTrigger) -> &'static str {
    match trigger {
        SwitcherTrigger::CapsE => "Caps Lock + E",
        SwitcherTrigger::CmdTab if cfg!(target_os = "macos") => "⌘ Tab",
        SwitcherTrigger::CmdTab => "Alt Tab",
        SwitcherTrigger::Both => "Either",
    }
}

pub fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    #[cfg(target_os = "macos")]
    {
        use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
        attributes
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
    }
    #[cfg(not(target_os = "macos"))]
    attributes
}

pub fn activate_window() {
    status_item::activate_self();
}

pub struct SystemHost;

impl SystemHost {
    pub fn open(config: &Config) -> Self {
        #[cfg(target_os = "windows")]
        mojito_windows::sync_capture_from_config(config.capture_enabled);
        layout::snapshot();
        layout::set_display_layout(config.hint_layout.clone());
        Self
    }
}

impl Host for SystemHost {
    fn permission_ready(&self) -> bool {
        permission::state() == permission::PermissionState::Ready
    }

    fn request_permission(&self) {
        permission::prompt();
    }

    fn reset_permission(&self) {
        permission::offer_stale_reset();
    }

    fn remap_installed(&self) -> bool {
        CapsMap.is_active()
    }

    fn set_remap(&self, install: bool) -> Result<(), String> {
        lifecycle::set_capture(&CapsMap, install)
    }

    fn hint_layouts(&self) -> Vec<LayoutInfo> {
        layout::installed()
    }

    fn use_hint_layout(&self, id: Option<String>) {
        layout::set_display_layout(id);
    }

    fn glyph(&self, key: PhysicalKey) -> Option<char> {
        layout::glyph(key)
    }

    fn app_icon(&self, id: &str) -> Option<Image> {
        let pixels = os::apps::icons::rgba(id, ICON_PIXELS)?;
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &pixels,
            ICON_PIXELS as u32,
            ICON_PIXELS as u32,
        );
        Some(Image::from_rgba8_premultiplied(buffer))
    }

    fn scan_apps(&self, done: Sender<Vec<CatalogApp>>) {
        os::apps::catalog::scan(done);
    }

    fn config_saved(&self) {
        synth::post_reload();
    }
}
