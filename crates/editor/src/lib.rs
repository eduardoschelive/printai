//! Portable screenshot editor: selection, session/export, and overlay windows.
//! This crate must never depend on OS-specific APIs.

pub mod anim;
pub mod annotation;
pub mod blur;
pub mod compose;
pub mod desktop;
pub mod edit_bar;
pub mod fonts;
pub mod geometry;
pub mod keys;
pub mod menu_ui;
pub mod menu_window;
pub mod options;
pub mod overlay_ui;
pub mod overlay_window;
pub mod picker;
pub mod recording;
pub mod render;
pub mod session;
pub mod settings_ui;
pub mod settings_window;
pub mod soft;
pub mod soft_window;
pub mod toast_ui;
pub mod toast_window;
