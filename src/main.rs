#![windows_subsystem = "windows"]

mod app;
mod config;
mod logging;
mod platform;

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

fn main() {
    logging::install_panic_hook();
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
            log::info!("another instance is running, exiting");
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
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(forward(
        event_loop.create_proxy(),
        AppEvent::Menu,
    ))));
    let on_printscreen = forward(event_loop.create_proxy(), |()| AppEvent::PrintScreen);
    let _hook = match platform::start_printscreen_hook(move || on_printscreen(())) {
        Ok(guard) => Some(guard),
        Err(e) => {
            log::error!("installing PrintScreen hook: {e}");
            None
        }
    };

    log::info!("printai started");
    let mut app = App::new(event_loop.create_proxy(), config, config_path);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("event loop: {e}");
    }
}
