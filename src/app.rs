//! The application: wires the tray, the PrintScreen hook, capture, overlays,
//! clipboard and saving together on the winit event loop.

use crate::config::{self, Config};
use crate::platform::{self, capture, clipboard, save, tray};
use image::RgbaImage;
use screenxoter_editor::geometry::PxRect;
use screenxoter_editor::overlay_ui::OverlayOutcome;
use screenxoter_editor::overlay_window::OverlayWindow;
use screenxoter_editor::session::Session;
use std::path::PathBuf;
use std::time::Instant;
use tray_icon::TrayIconEvent;
use tray_icon::menu::MenuEvent;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

pub enum AppEvent {
    PrintScreen,
    Tray(TrayIconEvent),
    Menu(MenuEvent),
}

/// A monitor as `(x, y, width, height)` in physical pixels.
type MonitorKey = (i32, i32, u32, u32);

/// True when the set of monitors differs from the one the overlays were built for.
pub fn monitors_changed(current: &[MonitorKey], overlays: &[MonitorKey]) -> bool {
    let (mut a, mut b) = (current.to_vec(), overlays.to_vec());
    a.sort_unstable();
    b.sort_unstable();
    a != b
}

pub struct App {
    config: Config,
    config_path: Option<PathBuf>,
    tray: Option<tray::Tray>,
    overlays: Vec<OverlayWindow>,
    /// While a selection is open: the capture shown on each overlay, by index.
    session: Option<Vec<Option<RgbaImage>>>,
    started: bool,
}

impl App {
    pub fn new(config: Config, config_path: Option<PathBuf>) -> Self {
        Self {
            config,
            config_path,
            tray: None,
            overlays: Vec::new(),
            session: None,
            started: false,
        }
    }

    fn build_overlays(&mut self, event_loop: &ActiveEventLoop) {
        self.overlays.clear();
        for monitor in event_loop.available_monitors() {
            match OverlayWindow::new(event_loop, monitor) {
                Ok(overlay) => {
                    platform::tweak_overlay(overlay.window());
                    self.overlays.push(overlay);
                }
                Err(e) => log::error!("creating overlay window: {e}"),
            }
        }
        log::info!("{} overlay window(s) ready", self.overlays.len());
    }

    fn overlay_keys(&self) -> Vec<MonitorKey> {
        self.overlays
            .iter()
            .map(|o| {
                let (p, s) = (o.monitor_position(), o.monitor_size());
                (p.x, p.y, s.width, s.height)
            })
            .collect()
    }

    fn start_selection(&mut self, event_loop: &ActiveEventLoop) {
        if self.session.is_some() {
            return;
        }
        let current: Vec<MonitorKey> = event_loop
            .available_monitors()
            .map(|m| {
                let (p, s) = (m.position(), m.size());
                (p.x, p.y, s.width, s.height)
            })
            .collect();
        if monitors_changed(&current, &self.overlay_keys()) {
            log::info!("monitors changed, rebuilding overlays");
            self.build_overlays(event_loop);
        }

        let started = Instant::now();
        let mut captures = match capture::capture_all() {
            Ok(captures) => captures,
            Err(e) => {
                log::error!("capture failed: {e}");
                return;
            }
        };
        let captured_ms = started.elapsed().as_millis();

        let cursor = platform::cursor_position();
        let mut session = Vec::with_capacity(self.overlays.len());
        for overlay in &mut self.overlays {
            let (p, s) = (overlay.monitor_position(), overlay.monitor_size());
            // Exact position match first; nearest one as a fallback.
            let best = captures
                .iter()
                .enumerate()
                .min_by_key(|(_, c)| (c.x - p.x).unsigned_abs() + (c.y - p.y).unsigned_abs())
                .map(|(i, _)| i);
            let Some(image) = best.map(|i| captures.swap_remove(i).image) else {
                log::warn!("no capture for monitor at ({}, {})", p.x, p.y);
                session.push(None);
                continue;
            };
            let focus = cursor.is_some_and(|(x, y)| {
                x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
            });
            overlay.show(&image, focus);
            session.push(Some(image));
        }

        if session.iter().all(Option::is_none) {
            log::error!("nothing to show: no overlay matched a capture");
            return;
        }
        log::info!(
            "selection open: capture {captured_ms} ms, total {} ms",
            started.elapsed().as_millis()
        );
        self.session = Some(session);
    }

    fn close_selection(&mut self) -> Option<Vec<Option<RgbaImage>>> {
        for overlay in &mut self.overlays {
            if overlay.is_visible() {
                overlay.hide();
            }
        }
        self.session.take()
    }

    fn finish(&mut self, index: usize, rect: PxRect) {
        let capture = self
            .close_selection()
            .and_then(|mut captures| captures.get_mut(index).and_then(Option::take));
        let Some(capture) = capture else {
            log::error!("selection finished on a monitor without a capture");
            return;
        };
        let save_dir = self.config.save_to_file.then(save::default_dir).flatten();
        let spawned = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || export(capture, rect, save_dir));
        if let Err(e) = spawned {
            log::error!("starting export thread: {e}");
        }
    }

    fn toggle_save(&mut self) {
        self.config.save_to_file = !self.config.save_to_file;
        if let Some(tray) = &self.tray {
            tray.set_save_checked(self.config.save_to_file);
        }
        if let Some(path) = &self.config_path
            && let Err(e) = config::store(path, &self.config)
        {
            log::error!("saving config: {e}");
        }
    }
}

/// Runs on a worker thread after the overlay is hidden.
fn export(capture: RgbaImage, rect: PxRect, save_dir: Option<PathBuf>) {
    let image = Session::new(capture).export(rect);
    if let Err(e) = clipboard::copy_image(&image) {
        log::error!("{e}");
    }
    if let Some(dir) = save_dir {
        match save::save_png(&image, &dir, chrono::Local::now().naive_local()) {
            Ok(path) => log::info!("saved {}", path.display()),
            Err(e) => log::error!("saving screenshot to {}: {e}", dir.display()),
        }
    }
}

impl ApplicationHandler<AppEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        match tray::create_tray(self.config.save_to_file) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => log::error!("{e}"),
        }
        self.build_overlays(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::PrintScreen => self.start_selection(event_loop),
            AppEvent::Tray(e) if tray::is_left_click(&e) => self.start_selection(event_loop),
            AppEvent::Tray(_) => {}
            AppEvent::Menu(e) => {
                let Some(tray) = &self.tray else { return };
                if e.id == tray.take_id {
                    self.start_selection(event_loop);
                } else if e.id == tray.save_id {
                    self.toggle_save();
                } else if e.id == tray.quit_id {
                    event_loop.exit();
                }
            }
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(index) = self.overlays.iter().position(|o| o.id() == id) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            self.close_selection();
            return;
        }
        match self.overlays[index].on_window_event(&event) {
            Some(OverlayOutcome::Selected(rect)) => self.finish(index, rect),
            Some(OverlayOutcome::Cancelled) => {
                self.close_selection();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_set_any_order() {
        assert!(!monitors_changed(
            &[(0, 0, 1920, 1080), (1920, 0, 2560, 1440)],
            &[(1920, 0, 2560, 1440), (0, 0, 1920, 1080)]
        ));
    }

    #[test]
    fn unplugged() {
        assert!(monitors_changed(
            &[(0, 0, 1920, 1080)],
            &[(0, 0, 1920, 1080), (1920, 0, 2560, 1440)]
        ));
    }

    #[test]
    fn resolution_changed() {
        assert!(monitors_changed(
            &[(0, 0, 2560, 1440)],
            &[(0, 0, 1920, 1080)]
        ));
    }
}
