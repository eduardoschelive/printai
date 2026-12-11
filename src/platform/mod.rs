//! Everything that changes per operating system lives here.

pub mod hotkey;
pub mod save;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{
    HookGuard, InstanceGuard, acquire_single_instance, cursor_position, start_printscreen_hook,
};
