//! The application: wires the tray, the PrintScreen hook, capture, overlays,
//! clipboard and saving together on the winit event loop.

use crate::config::{self, Config};
use crate::platform::{self, capture, clipboard, save, snipping, tray};
use image::RgbaImage;
use screenxoter_editor::compose::compose_all;
use screenxoter_editor::geometry::PxRect;
use screenxoter_editor::overlay_ui::{CaptureMode, OverlayOutcome};
use screenxoter_editor::overlay_window::{OverlayWindow, overlay_window_size};
use screenxoter_editor::session::Session;
use std::path::PathBuf;
use std::time::Instant;
use tray_icon::TrayIconEvent;
use tray_icon::menu::MenuEvent;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::WindowId;

pub enum AppEvent {
    PrintScreen,
    Tray(TrayIconEvent),
    Menu(MenuEvent),
    /// The user answered the Snipping Tool conflict question.
    SnippingAnswer(SnippingAnswer),
}

pub enum SnippingAnswer {
    Fixed,
    FixFailed,
    Declined,
}

const SNIPPING_TITLE: &str = "screenxoter";
const SNIPPING_QUESTION: &str = "Windows is set to open Snipping Tool when you press Print Screen, so both open at the same time.\n\nTurn that off so Print Screen opens only screenxoter?\n\nYou can turn it back on any time in Settings > Accessibility > Keyboard.";

/// A monitor as `(x, y, width, height)` in physical pixels.
type MonitorKey = (i32, i32, u32, u32);

/// True when the set of monitors differs from the one the overlays were built for.
pub fn monitors_changed(current: &[MonitorKey], overlays: &[MonitorKey]) -> bool {
    let (mut a, mut b) = (current.to_vec(), overlays.to_vec());
    a.sort_unstable();
    b.sort_unstable();
    a != b
}

/// Index of the monitor containing `point` (physical pixels), if any.
pub fn monitor_at(monitors: &[MonitorKey], point: (i32, i32)) -> Option<usize> {
    let (px, py) = (i64::from(point.0), i64::from(point.1));
    monitors.iter().position(|&(x, y, w, h)| {
        let (x, y) = (i64::from(x), i64::from(y));
        px >= x && py >= y && px < x + i64::from(w) && py < y + i64::from(h)
    })
}

/// Where overlay windows should be for these monitors (slightly shorter than
/// the monitor, see `WINDOW_HEIGHT_INSET_PX`).
pub fn expected_window_keys(monitors: &[MonitorKey]) -> Vec<MonitorKey> {
    monitors
        .iter()
        .map(|&(x, y, w, h)| {
            let size = overlay_window_size(PhysicalSize::new(w, h));
            (x, y, size.width, size.height)
        })
        .collect()
}

/// True when the overlays no longer fit the monitors: either the monitor set
/// changed, or Windows moved/resized a hidden overlay window (e.g. after a
/// monitor slept or a dock reconnected) while the monitor set stayed the same.
pub fn overlays_stale(
    current: &[MonitorKey],
    overlay_monitors: &[MonitorKey],
    overlay_windows: &[MonitorKey],
) -> bool {
    monitors_changed(current, overlay_monitors)
        || monitors_changed(&expected_window_keys(current), overlay_windows)
}

/// Gives each overlay (by monitor position) its capture: exact position
/// matches first, then the nearest remaining capture for the rest.
pub fn assign_captures(
    positions: &[(i32, i32)],
    captures: Vec<capture::MonitorCapture>,
) -> Vec<Option<RgbaImage>> {
    let mut left: Vec<Option<capture::MonitorCapture>> = captures.into_iter().map(Some).collect();
    let mut take = |pick: &dyn Fn(&capture::MonitorCapture) -> Option<u32>| {
        let best = left
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.as_ref().and_then(pick).map(|d| (d, i)))
            .min()
            .map(|(_, i)| i);
        best.and_then(|i| left[i].take()).map(|c| c.image)
    };
    let mut assigned: Vec<Option<RgbaImage>> = positions
        .iter()
        .map(|&(x, y)| take(&|c| (c.x == x && c.y == y).then_some(0)))
        .collect();
    for (slot, &(x, y)) in assigned.iter_mut().zip(positions) {
        if slot.is_none() {
            *slot = take(&|c| Some((c.x - x).unsigned_abs() + (c.y - y).unsigned_abs()));
        }
    }
    assigned
}

/// Which overlays flash (a copy happened) as they close.
#[derive(Clone, Copy)]
enum Flash {
    None,
    One(usize),
    All,
}

pub struct App {
    proxy: EventLoopProxy<AppEvent>,
    config: Config,
    config_path: Option<PathBuf>,
    tray: Option<tray::Tray>,
    overlays: Vec<OverlayWindow>,
    /// The UI font file, loaded once and shared by every overlay.
    font: Option<Vec<u8>>,
    /// While a selection is open: the capture shown on each overlay, by index.
    session: Option<Vec<Option<RgbaImage>>>,
    started: bool,
}

impl App {
    pub fn new(
        proxy: EventLoopProxy<AppEvent>,
        config: Config,
        config_path: Option<PathBuf>,
    ) -> Self {
        Self {
            proxy,
            config,
            config_path,
            tray: None,
            overlays: Vec::new(),
            font: platform::ui_font(),
            session: None,
            started: false,
        }
    }

    fn build_overlays(&mut self, event_loop: &ActiveEventLoop) {
        self.overlays.clear();
        for monitor in event_loop.available_monitors() {
            match OverlayWindow::new(event_loop, monitor, self.font.as_deref()) {
                Ok(overlay) => {
                    platform::tweak_overlay(overlay.window());
                    self.overlays.push(overlay);
                }
                Err(e) => log::error!("creating overlay window: {e}"),
            }
        }
        log::info!(
            "{} overlay window(s) ready; monitors {:?}, windows {:?}",
            self.overlays.len(),
            self.overlay_monitor_keys(),
            self.overlay_window_keys()
        );
    }

    fn overlay_monitor_keys(&self) -> Vec<MonitorKey> {
        self.overlays
            .iter()
            .map(|o| {
                let (p, s) = (o.monitor_position(), o.monitor_size());
                (p.x, p.y, s.width, s.height)
            })
            .collect()
    }

    /// Where the overlay windows actually are now.
    fn overlay_window_keys(&self) -> Vec<MonitorKey> {
        self.overlays
            .iter()
            .map(|o| {
                let window = o.window();
                let p = window.outer_position().unwrap_or_default();
                let s = window.outer_size();
                (p.x, p.y, s.width, s.height)
            })
            .collect()
    }

    /// PrintScreen: opens the selection, or refreshes the frozen capture when
    /// the selection is already open.
    fn on_printscreen(&mut self, event_loop: &ActiveEventLoop) {
        if self.session.is_some() {
            self.recapture();
        } else {
            self.start_selection(event_loop);
        }
    }

    /// Captures every monitor and matches the images to the overlays.
    fn capture_for_overlays(&self) -> Option<Vec<Option<RgbaImage>>> {
        let captures = match capture::capture_all() {
            Ok(captures) => captures,
            Err(e) => {
                log::error!("capture failed: {e}");
                return None;
            }
        };
        let positions: Vec<(i32, i32)> = self
            .overlays
            .iter()
            .map(|o| (o.monitor_position().x, o.monitor_position().y))
            .collect();
        Some(assign_captures(&positions, captures))
    }

    fn start_selection(&mut self, event_loop: &ActiveEventLoop) {
        let current: Vec<MonitorKey> = event_loop
            .available_monitors()
            .map(|m| {
                let (p, s) = (m.position(), m.size());
                (p.x, p.y, s.width, s.height)
            })
            .collect();
        if overlays_stale(
            &current,
            &self.overlay_monitor_keys(),
            &self.overlay_window_keys(),
        ) {
            log::info!("monitors or overlay windows changed, rebuilding overlays");
            self.build_overlays(event_loop);
        }

        let started = Instant::now();
        let Some(session) = self.capture_for_overlays() else {
            return;
        };
        let captured_ms = started.elapsed().as_millis();

        let cursor = platform::cursor_position();
        for (overlay, image) in self.overlays.iter_mut().zip(&session) {
            let (p, s) = (overlay.monitor_position(), overlay.monitor_size());
            let Some(image) = image else {
                log::warn!("no capture for monitor at ({}, {})", p.x, p.y);
                continue;
            };
            let focus = cursor.is_some_and(|(x, y)| {
                x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
            });
            overlay.show(image, focus, self.config.capture_mode);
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

    /// Replaces the frozen capture on every open overlay, keeping the
    /// selection in progress. Overlays are excluded from screen capture
    /// (see `platform::tweak_overlay`), so they don't end up in the image.
    fn recapture(&mut self) {
        let started = Instant::now();
        let Some(fresh) = self.capture_for_overlays() else {
            return;
        };
        let Some(session) = self.session.as_mut() else {
            return;
        };
        for ((overlay, old), new) in self.overlays.iter_mut().zip(session.iter_mut()).zip(fresh) {
            if let Some(image) = new
                && overlay.is_visible()
            {
                overlay.replace_capture(&image);
                *old = Some(image);
            }
        }
        log::info!("recaptured in {} ms", started.elapsed().as_millis());
    }

    /// Fades the overlays out (flashing the ones `flash` picks, which were
    /// copied) and returns the session's captures.
    fn close_selection(&mut self, flash: Flash) -> Option<Vec<Option<RgbaImage>>> {
        for (i, overlay) in self.overlays.iter_mut().enumerate() {
            let flashes = match flash {
                Flash::None => false,
                Flash::One(index) => i == index,
                Flash::All => true,
            };
            overlay.close(flashes);
        }
        self.session.take()
    }

    /// The selection being moved on overlay `from` left its monitor: give it
    /// to the overlay under the pointer, which keeps moving it.
    fn hand_off_move(&mut self, from: usize, size_px: [u32; 2], grab_px: [f32; 2]) {
        let Some(cursor) = platform::cursor_position() else {
            return;
        };
        let Some(to) = monitor_at(&self.overlay_monitor_keys(), cursor) else {
            return; // Between monitors: keep it where it is.
        };
        if to == from || !self.overlays[to].is_visible() {
            return;
        }
        // The source window holds the mouse capture while the button is down;
        // release it so the target window gets the pointer.
        platform::release_mouse_capture();
        self.overlays[from].drop_selection();
        self.overlays[to].adopt_move(size_px, grab_px);
    }

    /// Applies a capture mode to every overlay and remembers it.
    fn set_mode(&mut self, mode: CaptureMode) {
        for overlay in &mut self.overlays {
            overlay.set_mode(mode);
        }
        if self.config.capture_mode != mode {
            self.config.capture_mode = mode;
            self.store_config();
        }
    }

    /// Copies every monitor in one image, laid out as the monitors are.
    fn finish_all(&mut self) {
        let positions: Vec<(i32, i32)> = self
            .overlays
            .iter()
            .map(|o| (o.monitor_position().x, o.monitor_position().y))
            .collect();
        let Some(captures) = self.close_selection(Flash::All) else {
            return;
        };
        let parts: Vec<((i32, i32), RgbaImage)> = positions
            .into_iter()
            .zip(captures)
            .filter_map(|(pos, capture)| capture.map(|c| (pos, c)))
            .collect();
        self.spawn_export(move || {
            let refs: Vec<((i32, i32), &RgbaImage)> = parts.iter().map(|(p, c)| (*p, c)).collect();
            compose_all(&refs)
        });
    }

    fn finish(&mut self, index: usize, rect: PxRect) {
        let capture = self
            .close_selection(Flash::One(index))
            .and_then(|mut captures| captures.get_mut(index).and_then(Option::take));
        let Some(capture) = capture else {
            log::error!("selection finished on a monitor without a capture");
            return;
        };
        self.spawn_export(move || Some(Session::new(capture).export(rect)));
    }

    /// Builds the image on a worker thread, then copies and maybe saves it.
    fn spawn_export(&self, build: impl FnOnce() -> Option<RgbaImage> + Send + 'static) {
        let save_dir = self.config.save_to_file.then(save::default_dir).flatten();
        let spawned =
            std::thread::Builder::new()
                .name("export".into())
                .spawn(move || match build() {
                    Some(image) => export(&image, save_dir),
                    None => log::error!("nothing to export"),
                });
        if let Err(e) = spawned {
            log::error!("starting export thread: {e}");
        }
    }

    /// Asks on a worker thread (the dialog blocks) whether to turn off
    /// Snipping Tool's PrintScreen option, and turns it off on Yes.
    fn ask_about_snipping(&self) {
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("snipping-prompt".into())
            .spawn(move || {
                let answer = if !platform::ask_yes_no(SNIPPING_TITLE, SNIPPING_QUESTION) {
                    SnippingAnswer::Declined
                } else if let Err(e) = platform::disable_snipping_printscreen() {
                    log::error!("{e}");
                    SnippingAnswer::FixFailed
                } else {
                    log::info!("turned off Snipping Tool's PrintScreen option");
                    SnippingAnswer::Fixed
                };
                let _ = proxy.send_event(AppEvent::SnippingAnswer(answer));
            });
        if let Err(e) = spawned {
            log::error!("starting Snipping Tool prompt: {e}");
        }
    }

    fn on_snipping_answer(&mut self, answer: SnippingAnswer) {
        match answer {
            SnippingAnswer::Fixed => {
                if let Some(tray) = &self.tray {
                    tray.remove_fix_item();
                }
                if self.config.snipping_prompt_dismissed {
                    self.config.snipping_prompt_dismissed = false;
                    self.store_config();
                }
            }
            SnippingAnswer::FixFailed => {}
            SnippingAnswer::Declined => {
                self.config.snipping_prompt_dismissed = true;
                self.store_config();
            }
        }
    }

    fn store_config(&self) {
        if let Some(path) = &self.config_path
            && let Err(e) = config::store(path, &self.config)
        {
            log::error!("saving config: {e}");
        }
    }

    fn toggle_save(&mut self) {
        self.config.save_to_file = !self.config.save_to_file;
        if let Some(tray) = &self.tray {
            tray.set_save_checked(self.config.save_to_file);
        }
        self.store_config();
    }
}

/// Runs on a worker thread after the overlay is hidden.
fn export(image: &RgbaImage, save_dir: Option<PathBuf>) {
    if let Err(e) = clipboard::copy_image(image) {
        log::error!("{e}");
    }
    if let Some(dir) = save_dir {
        match save::save_png(image, &dir, chrono::Local::now().naive_local()) {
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
        let conflict =
            snipping::snipping_enabled(platform::read_snipping_value(), platform::windows_build());
        match tray::create_tray(self.config.save_to_file, conflict) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => log::error!("{e}"),
        }
        if conflict {
            log::info!("Snipping Tool also uses PrintScreen");
            if !self.config.snipping_prompt_dismissed {
                self.ask_about_snipping();
            }
        }
        self.build_overlays(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::PrintScreen => self.on_printscreen(event_loop),
            AppEvent::Tray(e) if tray::is_left_click(&e) => self.on_printscreen(event_loop),
            AppEvent::Tray(_) => {}
            AppEvent::SnippingAnswer(answer) => self.on_snipping_answer(answer),
            AppEvent::Menu(e) => {
                let Some(tray) = &self.tray else { return };
                if e.id == tray.take_id {
                    self.on_printscreen(event_loop);
                } else if e.id == tray.save_id {
                    self.toggle_save();
                } else if e.id == tray.fix_id {
                    self.ask_about_snipping();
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
            self.close_selection(Flash::None);
            return;
        }
        match self.overlays[index].on_window_event(&event) {
            Some(OverlayOutcome::Selected(rect)) => self.finish(index, rect),
            Some(OverlayOutcome::SelectedAll) => self.finish_all(),
            Some(OverlayOutcome::ModeChanged(mode)) => self.set_mode(mode),
            Some(OverlayOutcome::MovedOut { size_px, grab_px }) => {
                self.hand_off_move(index, size_px, grab_px);
            }
            Some(OverlayOutcome::Cancelled) => {
                self.close_selection(Flash::None);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(x: i32, y: i32, tag: u8) -> capture::MonitorCapture {
        capture::MonitorCapture {
            x,
            y,
            image: RgbaImage::from_pixel(1, 1, image::Rgba([tag, 0, 0, 255])),
        }
    }

    fn tags(assigned: &[Option<RgbaImage>]) -> Vec<Option<u8>> {
        assigned
            .iter()
            .map(|i| i.as_ref().map(|i| i.get_pixel(0, 0).0[0]))
            .collect()
    }

    #[test]
    fn assigns_captures_by_exact_position() {
        let assigned = assign_captures(
            &[(0, 0), (-1920, 357)],
            vec![cap(-1920, 357, 2), cap(0, 0, 1)],
        );
        assert_eq!(tags(&assigned), vec![Some(1), Some(2)]);
    }

    #[test]
    fn assigns_nearest_capture_when_positions_differ_slightly() {
        let assigned = assign_captures(&[(0, 0), (2560, 0)], vec![cap(2558, 1, 2), cap(1, 0, 1)]);
        assert_eq!(tags(&assigned), vec![Some(1), Some(2)]);
    }

    #[test]
    fn exact_match_is_not_stolen_by_an_earlier_overlay() {
        // Overlay 0 has no exact capture; its nearest is overlay 1's exact one.
        let assigned = assign_captures(
            &[(0, 0), (1920, 0)],
            vec![cap(1920, 0, 2), cap(-3000, 0, 1)],
        );
        assert_eq!(tags(&assigned), vec![Some(1), Some(2)]);
    }

    #[test]
    fn overlay_without_capture_gets_none() {
        let assigned = assign_captures(&[(0, 0), (1920, 0)], vec![cap(0, 0, 1)]);
        assert_eq!(tags(&assigned), vec![Some(1), None]);
    }

    #[test]
    fn finds_the_monitor_under_a_point() {
        let monitors = [(0, 0, 3440, 1440), (-1920, 357, 1920, 1080)];
        assert_eq!(monitor_at(&monitors, (100, 100)), Some(0));
        assert_eq!(monitor_at(&monitors, (-1, 400)), Some(1));
        assert_eq!(monitor_at(&monitors, (-1920, 357)), Some(1));
        // Edges are exclusive; the gap above the left monitor is nobody's.
        assert_eq!(monitor_at(&monitors, (3440, 100)), None);
        assert_eq!(monitor_at(&monitors, (-100, 100)), None);
    }

    #[test]
    fn overlay_windows_are_one_row_shorter_than_monitors() {
        assert_eq!(
            expected_window_keys(&[(0, 0, 3440, 1440), (-1920, 357, 1920, 1080)]),
            vec![(0, 0, 3440, 1439), (-1920, 357, 1920, 1079)]
        );
    }

    #[test]
    fn overlays_fresh_when_monitors_and_windows_match() {
        let m = [(0, 0, 3440, 1440), (-1920, 357, 1920, 1080)];
        let w = [(0, 0, 3440, 1439), (-1920, 357, 1920, 1079)];
        assert!(!overlays_stale(&m, &m, &w));
    }

    #[test]
    fn overlays_stale_when_windows_moved_but_monitors_did_not() {
        let m = [(0, 0, 3440, 1440), (-1920, 357, 1920, 1080)];
        let moved = [(0, 0, 3440, 1439), (0, 0, 1920, 1079)];
        assert!(overlays_stale(&m, &m, &moved));
    }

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
