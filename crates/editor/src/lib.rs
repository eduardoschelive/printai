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
pub mod overlay_ui;
pub mod overlay_window;
pub mod render;
pub mod session;
