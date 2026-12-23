//! Everything that changes per operating system lives here.

pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod cursor;
pub mod hotkey;
pub mod mp4;
pub mod record;
pub mod save;
pub mod snipping;
pub mod surface;
pub mod tray;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{
    acquire_single_instance, ask_running_to_open_settings, ask_yes_no, cursor_position,
    disable_snipping_printscreen, focus_overlay, listen_for_open_settings, open_folder, open_url,
    pick_folder, read_snipping_value, release_idle_memory, show_in_folder, start_printscreen_hook,
    tweak_menu_window, tweak_overlay, tweak_settings_window, ui_font, windows_build,
};
