#![windows_subsystem = "windows"]

mod app;
mod config;
mod idle;
mod logging;
mod platform;
mod recording;

use app::{App, AppEvent};
use std::sync::Mutex;
use winit::event_loop::{ControlFlow, EventLoop, EventLoopProxy};

/// Wraps a proxy so it can be called from `Send + Sync` callbacks. Each
/// callback owns its own mutex, so it is never contended.
fn forward<E>(
    proxy: EventLoopProxy<AppEvent>,
    wrap: impl Fn(E) -> AppEvent + Send + Sync,
) -> impl Fn(E) + Send + Sync {
    let proxy = Mutex::new(proxy);
    move |event| {
        if let Ok(proxy) = proxy.lock() {
            let _ = proxy.send_event(wrap(event));
        }
    }
}

/// The flag the Start menu and desktop shortcuts and the installer launch
/// with: open Settings, so that starting a tray app visibly does something.
const SETTINGS_FLAG: &str = "--settings";

fn wants_settings(mut args: impl Iterator<Item = String>) -> bool {
    args.any(|a| a == SETTINGS_FLAG)
}

fn main() {
    logging::install_panic_hook();
    let open_settings = wants_settings(std::env::args().skip(1));
    let dir = config::default_dir();
    if let (Some(old), Some(new)) = (config::old_dir(), &dir) {
        config::migrate_settings(&old, new);
    }

    // Check for a running instance before opening the log, so a second
    // launch never starts the running instance's log over.
    let instance = platform::acquire_single_instance();
    let first = !matches!(instance, Ok(None));
    if let Some(dir) = &dir {
        logging::init(dir, first);
    }
    let _instance = match instance {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => {
            if open_settings && platform::ask_running_to_open_settings() {
                log::info!("asked the running instance to open Settings");
            } else {
                log::info!("another instance is running, exiting");
            }
            return;
        }
        Err(e) => {
            log::warn!("single-instance check failed: {e}");
            None
        }
    };

    let config_path = dir.map(|d| d.join("config.txt"));
    let config = config_path.as_deref().map(config::load).unwrap_or_default();

    let event_loop = match EventLoop::<AppEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(e) => {
            log::error!("creating event loop: {e}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    tray_icon::TrayIconEvent::set_event_handler(Some(forward(
        event_loop.create_proxy(),
        AppEvent::Tray,
    )));
    let on_printscreen = forward(event_loop.create_proxy(), |()| AppEvent::PrintScreen);
    let _hook = match platform::start_printscreen_hook(move || on_printscreen(())) {
        Ok(guard) => Some(guard),
        Err(e) => {
            log::error!("installing PrintScreen hook: {e}");
            None
        }
    };

    let on_open_settings = forward(event_loop.create_proxy(), |()| AppEvent::OpenSettings);
    if let Err(e) = platform::listen_for_open_settings(move || on_open_settings(())) {
        log::warn!("listening for other launches: {e}");
    }
    if open_settings {
        let _ = event_loop.create_proxy().send_event(AppEvent::OpenSettings);
    }

    log::info!("printai started");
    let mut app = App::new(event_loop.create_proxy(), config, config_path);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("event loop: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_flag_is_found_among_the_arguments() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert!(wants_settings(args(&["--settings"]).into_iter()));
        assert!(wants_settings(args(&["x", "--settings"]).into_iter()));
        assert!(!wants_settings(args(&[]).into_iter()));
        assert!(!wants_settings(args(&["--setting"]).into_iter()));
    }
}
