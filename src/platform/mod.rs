//! Everything that changes per operating system lives here.

pub mod capture;
pub mod clipboard;
pub mod hotkey;
pub mod save;
pub mod snipping;
pub mod tray;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{
    acquire_single_instance, ask_yes_no, cursor_position, disable_snipping_printscreen,
    read_snipping_value, release_mouse_capture, start_printscreen_hook, tweak_overlay, ui_font,
    windows_build,
};
