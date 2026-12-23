//! The application: wires the tray, the PrintScreen hook, capture, overlays,
//! clipboard and saving together on the winit event loop.

use crate::config::{self, Config};
use crate::idle::{IdleRelease, Step};
use crate::platform::{self, autostart, capture, clipboard, save, snipping, tray};
use crate::recording::{RecordingSession, SessionEvent};
use image::RgbaImage;
use printai_editor::annotation::Style;
use printai_editor::compose::crop_desktop;
use printai_editor::desktop::Recording;
use printai_editor::desktop::{DeskRect, Desktop};
use printai_editor::edit_bar::BarButton;
use printai_editor::menu_ui::{MenuItem, MenuOutcome};
use printai_editor::menu_window::MenuWindow;
use printai_editor::options::{EnterAction, ImageFormat};
use printai_editor::overlay_ui::{Action, CaptureMode, OverlayOutcome};
use printai_editor::overlay_window::{OverlayWindow, overlay_window_size};
use printai_editor::recording::compose::{OutputFormat, choose_format};
use printai_editor::recording::gif::encode_gif;
use printai_editor::recording::store::FrameReader;
use printai_editor::session::Session;
use printai_editor::settings_ui::{SettingsAction, SettingsModel};
use printai_editor::settings_window::SettingsWindow;
use printai_editor::toast_ui::{Notice, ToastOutcome};
use printai_editor::toast_window::ToastWindow;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tray_icon::TrayIconEvent;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::WindowId;

pub enum AppEvent {
    PrintScreen,
    Tray(TrayIconEvent),
    /// The user answered the Snipping Tool conflict question.
    SnippingAnswer(SnippingAnswer),
    /// The folder picker opened from Settings closed (`None`: cancelled).
    SaveFolderPicked(Option<PathBuf>),
    /// A delayed capture (number `id`) has `left` seconds to go.
    DelayTick {
        id: u64,
        left: u32,
    },
    /// A delayed capture's wait is over.
    DelayDone(u64),
    /// A finished recording was saved or copied (`None`: the Save As dialog
    /// was closed), or couldn't be.
    RecordingDone(Result<Option<Action>, String>),
    /// Launched with `--settings`, or another launch asked for Settings.
    OpenSettings,
    /// A screenshot was copied or saved (or not): say so on monitor
    /// `monitor` (an overlay index); the saved file, if any.
    Exported {
        notice: Notice,
        file: Option<PathBuf>,
        monitor: usize,
    },
}

/// A recording over the open selection.
struct ActiveRecording {
    /// `None` once it is being saved.
    session: Option<RecordingSession>,
    /// The recorded monitor (an overlay index).
    monitor: usize,
    /// The frames' temp file (kept if saving fails).
    temp: PathBuf,
    /// The drawings last handed to the session, by `Desktop::revision`.
    revision: u64,
    /// GIF or MP4 as picked on the bar for this recording; else the
    /// settings decide.
    picked: Option<OutputFormat>,
}

/// How the recording looks to the overlay now: where, whether paused, how
/// long, and what Save and Copy would make of it.
fn recording_status(
    monitor: usize,
    picked: Option<OutputFormat>,
    session: &RecordingSession,
    config: &Config,
    now: Instant,
) -> Recording {
    let elapsed = session.recorded(now);
    Recording {
        monitor,
        paused: session.is_paused(),
        elapsed,
        format: picked
            .unwrap_or_else(|| choose_format(config.record_format, elapsed, config.gif_limit)),
    }
}

/// How often the app checks on a recording: the timer, the drawings,
/// whether clicks go through.
const RECORDING_TICK: Duration = Duration::from_millis(30);

pub enum SnippingAnswer {
    Fixed,
    FixFailed,
    Declined,
}

const SNIPPING_TITLE: &str = "printaí";
const SNIPPING_QUESTION: &str = "Windows is set to open Snipping Tool when you press Print Screen, so both open at the same time.\n\nTurn that off so Print Screen opens only printaí?\n\nYou can turn it back on any time in Settings > Accessibility > Keyboard.";

/// A monitor as `(x, y, width, height)` in physical pixels.
type MonitorKey = (i32, i32, u32, u32);

/// True when the set of monitors differs from the one the overlays were built for.
pub fn monitors_changed(current: &[MonitorKey], overlays: &[MonitorKey]) -> bool {
    let (mut a, mut b) = (current.to_vec(), overlays.to_vec());
    a.sort_unstable();
    b.sort_unstable();
    a != b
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

/// The drawing style to start with: the one used last time, if any.
pub fn initial_style(config: &Config) -> Style {
    let default = Style::default();
    Style::from_parts(
        config.draw_color.unwrap_or(default.rgb()),
        config.draw_width.unwrap_or(default.width),
    )
}

/// Records `style` as the one to start with next time; true if it changed.
pub fn remember_style(config: &mut Config, style: Style) -> bool {
    let (color, width) = (Some(style.rgb()), Some(style.width));
    if !config.remember_style || (config.draw_color == color && config.draw_width == width) {
        return false;
    }
    config.draw_color = color;
    config.draw_width = width;
    true
}

/// The mode the overlay opens in: the one chosen in Settings, else the last
/// one used.
pub fn initial_mode(config: &Config) -> CaptureMode {
    config.start_mode.unwrap_or(config.capture_mode)
}

/// Where Save writes: the folder chosen in Settings, else
/// Pictures\Screenshots.
pub fn save_folder(config: &Config) -> Option<PathBuf> {
    config.save_dir.clone().or_else(save::default_dir)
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
    /// The selection shared by every overlay, across the whole desktop.
    desk: Desktop,
    /// One clock for every overlay's animations.
    clock: Instant,
    started: bool,
    /// Settings was asked for before the app finished starting.
    settings_pending: bool,
    /// When to hand idle memory back to Windows.
    idle: IdleRelease,
    /// The settings window, while open.
    settings: Option<SettingsWindow>,
    /// The tray menu, created hidden at startup.
    menu: Option<MenuWindow>,
    /// The note that says a copy or save is done, and the file it is about.
    toast: Option<ToastWindow>,
    toast_file: Option<PathBuf>,
    /// Snipping Tool also opens on PrintScreen.
    snipping_conflict: bool,
    /// printaí starts with Windows (read when Settings opens).
    autostart: bool,
    /// The folder picker is open; don't open a second one.
    picking_folder: bool,
    /// Counts delayed captures; only the latest one's ticks count, and
    /// PrintScreen calls a pending one off.
    delay_id: u64,
    /// The recording in progress, if any.
    recording: Option<ActiveRecording>,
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
            desk: Desktop::from_pixels(&[], CaptureMode::Area, None),
            clock: Instant::now(),
            started: false,
            settings_pending: false,
            idle: IdleRelease::default(),
            settings: None,
            menu: None,
            toast: None,
            toast_file: None,
            snipping_conflict: false,
            autostart: false,
            picking_folder: false,
            delay_id: 0,
            recording: None,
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
    /// A capture asked for from the tray: after the delay set in Settings,
    /// counted down in the tray icon's hover text.
    fn capture_from_tray(&mut self, event_loop: &ActiveEventLoop) {
        let seconds = self.config.tray_delay;
        if seconds == 0 || self.session.is_some() {
            self.on_printscreen(event_loop);
            return;
        }
        self.delay_id += 1;
        let (id, proxy) = (self.delay_id, self.proxy.clone());
        let spawned = std::thread::Builder::new()
            .name("capture-delay".into())
            .spawn(move || {
                for left in (1..=seconds).rev() {
                    let _ = proxy.send_event(AppEvent::DelayTick { id, left });
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                let _ = proxy.send_event(AppEvent::DelayDone(id));
            });
        if let Err(e) = spawned {
            log::error!("starting the capture delay: {e}");
            self.on_printscreen(event_loop);
        }
    }

    /// Ends a pending delayed capture's countdown.
    fn cancel_delay(&mut self) {
        self.delay_id += 1;
        if let Some(tray) = &self.tray {
            tray.set_tooltip(tray::TOOLTIP);
        }
    }

    /// The Record button, key or PrintScreen while recording: starts a
    /// recording of the selection, or pauses and resumes it.
    fn on_record(&mut self) {
        let now = Instant::now();
        if let Some(active) = self.recording.as_mut() {
            let Some(session) = active.session.as_mut() else {
                return; // Being saved.
            };
            session.toggle_pause(now);
            let status =
                recording_status(active.monitor, active.picked, session, &self.config, now);
            self.desk.set_recording(Some(status));
            self.redraw_overlays();
            return;
        }
        let (Some(monitor), Some(selection)) =
            (self.desk.recordable_monitor(), self.desk.selection())
        else {
            return;
        };
        let Some(overlay) = self.overlays.get(monitor) else {
            return;
        };
        let (p, s) = (overlay.monitor_position(), overlay.monitor_size());
        let region = DeskRect::covering(selection);
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
        let temp = std::env::temp_dir()
            .join("printai")
            .join(format!("recording-{stamp}.bin"));
        match RecordingSession::start((p.x, p.y, s.width, s.height), region, temp.clone()) {
            Ok(session) => {
                log::info!(
                    "recording {}x{} at {},{}",
                    region.w,
                    region.h,
                    region.x,
                    region.y
                );
                self.recording = Some(ActiveRecording {
                    session: Some(session),
                    monitor,
                    temp,
                    revision: u64::MAX,
                    picked: None,
                });
                // The move tool lets clicks through to what is recorded.
                self.desk.set_tool(printai_editor::annotation::Tool::Move);
                self.desk.set_recording(Some(Recording {
                    monitor,
                    paused: false,
                    elapsed: Duration::ZERO,
                    format: choose_format(
                        self.config.record_format,
                        Duration::ZERO,
                        self.config.gif_limit,
                    ),
                }));
                self.redraw_overlays();
            }
            Err(e) => {
                log::error!("starting a recording: {e}");
                if let Some(overlay) = self.overlays.get_mut(monitor) {
                    overlay.notify("Couldn't start recording");
                }
            }
        }
    }

    /// The bar's GIF | MP4 switch: this recording becomes `format`.
    fn pick_record_format(&mut self, format: OutputFormat) {
        let Some(active) = self.recording.as_mut() else {
            return;
        };
        active.picked = Some(format);
        if let Some(session) = active.session.as_ref() {
            let status = recording_status(
                active.monitor,
                active.picked,
                session,
                &self.config,
                Instant::now(),
            );
            self.desk.set_recording(Some(status));
            self.redraw_overlays();
        }
    }

    fn redraw_overlays(&self) {
        for overlay in &self.overlays {
            overlay.request_redraw();
        }
    }

    /// Every `RECORDING_TICK` while recording: the elapsed time, the
    /// drawings for the frames, where clicks go, the limit and failures.
    fn recording_tick(&mut self) {
        let now = Instant::now();
        let Some(active) = self.recording.as_mut() else {
            return;
        };
        let Some(session) = active.session.as_mut() else {
            return;
        };
        let revision = self.desk.revision();
        if revision != active.revision {
            active.revision = revision;
            let annotations = self.desk.annotations();
            session.set_annotations(
                annotations.iter().cloned().collect(),
                annotations.is_drawing(),
            );
        }
        let notice = match session.poll(now) {
            SessionEvent::Running => None,
            SessionEvent::HitLimit => Some("Paused at 10 minutes"),
            SessionEvent::Failed(reason) => {
                log::error!("recording stopped: {reason}");
                Some("Recording stopped")
            }
        };
        let status = recording_status(active.monitor, active.picked, session, &self.config, now);
        let monitor = active.monitor;
        let before = self.desk.revision();
        self.desk.set_recording(Some(status));
        // A paused recording stands still: drawn again only when it changes.
        let redraw = !status.paused || self.desk.revision() != before;
        // Every screen stays usable: each overlay takes only the clicks
        // meant for the bar or a drawing.
        let cursor = platform::cursor_position();
        for (i, overlay) in self.overlays.iter_mut().enumerate() {
            let through =
                cursor.is_some_and(|cursor| overlay.clicks_through_at(&self.desk, cursor));
            overlay.set_click_through(through);
            if i != monitor {
                continue;
            }
            if let Some(text) = notice {
                overlay.notify(text);
            }
            if redraw {
                overlay.request_redraw();
            }
        }
    }

    /// Save or Copy on a paused recording: the overlay holds "Saving…" while
    /// a worker encodes it and puts it where `action` says.
    fn finish_recording(&mut self, action: Action) {
        let Some(active) = self.recording.as_mut() else {
            return;
        };
        let Some(session) = active.session.take() else {
            return;
        };
        let (monitor, picked) = (active.monitor, active.picked);
        // Enter does what the user set; "both" is a save that also copies.
        let (action, copy) = match (action, self.config.enter_action) {
            (Action::Enter, EnterAction::Copy) => (Action::Copy, true),
            (Action::Enter, EnterAction::Save) => (Action::Save, self.config.copy_on_save),
            (Action::Enter, EnterAction::CopyAndSave) => (Action::Save, true),
            (Action::Copy, _) => (Action::Copy, true),
            (action, _) => (action, self.config.copy_on_save),
        };
        let custom_changed = self.config.custom != self.desk.custom();
        self.config.custom = self.desk.custom();
        if remember_style(&mut self.config, self.desk.style()) || custom_changed {
            self.store_config();
        }
        let holder = self.desk.toolbar_monitor().unwrap_or(monitor);
        for (i, overlay) in self.overlays.iter_mut().enumerate() {
            if i == holder {
                overlay.hold("Saving…");
                overlay.set_click_through(true);
            } else {
                overlay.close(false, None);
            }
        }
        let job = SaveJob {
            action,
            copy,
            picked,
            setting: self.config.record_format,
            gif_limit: self.config.gif_limit,
            save_dir: save_folder(&self.config),
            file_name: self.config.file_name.clone(),
        };
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("save-recording".into())
            .spawn(move || {
                let result = session
                    .finish(Instant::now())
                    .and_then(|reader| save_recording(&reader, &job));
                let _ = proxy.send_event(AppEvent::RecordingDone(result));
            });
        if let Err(e) = spawned {
            log::error!("starting to save the recording: {e}");
            self.recording_done(Err(e.to_string()));
        }
    }

    /// A recording was saved (or not): says so and closes the overlay.
    fn recording_done(&mut self, result: Result<Option<Action>, String>) {
        let temp = self.recording.take().map(|r| r.temp);
        let toast = match result {
            Ok(saved) => {
                if let Some(temp) = &temp
                    && let Err(e) = std::fs::remove_file(temp)
                {
                    log::warn!("deleting {}: {e}", temp.display());
                }
                match saved {
                    Some(Action::Copy) => Some("Copied"),
                    Some(_) => Some("Saved"),
                    None => None,
                }
            }
            Err(e) => {
                log::error!(
                    "saving the recording: {e} (frames kept in {})",
                    temp.as_deref()
                        .map_or_else(String::new, |p| p.display().to_string())
                );
                Some("Couldn't save the recording")
            }
        };
        // Kept until the overlay is gone (see the discard path).
        self.close_selection(None, toast);
    }

    fn on_printscreen(&mut self, event_loop: &ActiveEventLoop) {
        self.cancel_delay();
        // While recording, PrintScreen pauses and resumes.
        if self.recording.is_some() {
            self.on_record();
            return;
        }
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
        if let Some(menu) = self.menu.as_mut() {
            menu.hide();
        }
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
        self.desk = Desktop::from_pixels(
            &self.overlay_monitor_keys(),
            initial_mode(&self.config),
            cursor,
        );
        self.desk.set_custom(self.config.custom);
        self.desk.set_palette(self.config.palette.clone());
        self.desk.set_toolbar(self.config.toolbar.clone());
        self.desk.set_enter_action(self.config.enter_action);
        self.desk.set_keymap(self.config.keymap.clone());
        self.desk.set_magnifier(self.config.magnifier);
        if self
            .config
            .toolbar
            .shows(BarButton::Tool(self.config.start_tool))
        {
            self.desk.set_tool(self.config.start_tool);
        }
        self.desk.set_style(initial_style(&self.config));
        self.desk.set_show_hints(self.config.show_hints);
        let now = self.now();
        for (index, (overlay, image)) in self.overlays.iter_mut().zip(&session).enumerate() {
            let (p, s) = (overlay.monitor_position(), overlay.monitor_size());
            let Some(image) = image else {
                log::warn!("no capture for monitor at ({}, {})", p.x, p.y);
                continue;
            };
            let focus = cursor.is_some_and(|(x, y)| {
                x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
            });
            overlay.show(image, &mut self.desk, index, now);
            if focus {
                platform::focus_overlay(overlay.window());
            }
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

    /// Seconds on the clock every overlay animates with.
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Fades the overlays out (flashing those showing part of `copied`) and
    /// returns the session's captures.
    fn close_selection(
        &mut self,
        copied: Option<DeskRect>,
        toast: Option<&'static str>,
    ) -> Option<Vec<Option<RgbaImage>>> {
        let custom_changed = self.config.custom != self.desk.custom();
        self.config.custom = self.desk.custom();
        if remember_style(&mut self.config, self.desk.style()) || custom_changed {
            self.store_config();
        }
        let toast_on = self.desk.toolbar_monitor();
        for (i, overlay) in self.overlays.iter_mut().enumerate() {
            let (p, s) = (overlay.monitor_position(), overlay.monitor_size());
            let flashes = copied.is_some_and(|r| {
                i64::from(r.x) < i64::from(p.x) + i64::from(s.width)
                    && i64::from(p.x) < i64::from(r.x) + i64::from(r.w)
                    && i64::from(r.y) < i64::from(p.y) + i64::from(s.height)
                    && i64::from(p.y) < i64::from(r.y) + i64::from(r.h)
            });
            overlay.close(flashes, toast.filter(|_| toast_on == Some(i)));
        }
        self.session.take()
    }

    /// The overlay (monitor) whose screen holds `p`, global pixels; the
    /// first one when none does.
    fn monitor_at(&self, p: (i32, i32)) -> usize {
        self.overlays
            .iter()
            .position(|o| {
                let (at, size) = (o.monitor_position(), o.monitor_size());
                let (x, y) = (i64::from(p.0), i64::from(p.1));
                i64::from(at.x) <= x
                    && x < i64::from(at.x) + i64::from(size.width)
                    && i64::from(at.y) <= y
                    && y < i64::from(at.y) + i64::from(size.height)
            })
            .unwrap_or(0)
    }

    /// Says a screenshot was copied or saved (or not), at the bottom of
    /// monitor `monitor`.
    fn show_toast(&mut self, notice: Notice, file: Option<PathBuf>, monitor: usize) {
        let now = self.now();
        let (Some(toast), Some(overlay)) = (self.toast.as_mut(), self.overlays.get(monitor)) else {
            return;
        };
        let place = (overlay.monitor_position(), overlay.monitor_size());
        toast.show(notice, place, overlay.window().scale_factor(), now);
        self.toast_file = file;
    }

    /// Remembers the capture mode the user switched to.
    fn mode_changed(&mut self, mode: CaptureMode) {
        if self.config.capture_mode != mode {
            self.config.capture_mode = mode;
            self.store_config();
        }
    }

    /// Exports `rect` of the desktop (the monitors it touches, cut together,
    /// with the drawings burned in) the way `action` says.
    fn finish(&mut self, rect: DeskRect, action: Action) {
        // Enter does what the user set; "both" is a save that also copies.
        let (action, copy_on_save) = match (action, self.config.enter_action) {
            (Action::Enter, EnterAction::Copy) => (Action::Copy, self.config.copy_on_save),
            (Action::Enter, EnterAction::Save) => (Action::Save, self.config.copy_on_save),
            (Action::Enter, EnterAction::CopyAndSave) => (Action::Save, true),
            (action, _) => (action, self.config.copy_on_save),
        };
        let positions: Vec<(i32, i32)> = self
            .overlays
            .iter()
            .map(|o| (o.monitor_position().x, o.monitor_position().y))
            .collect();
        let annotations: Vec<_> = self.desk.annotations().iter().cloned().collect();
        // The note comes once the work is done, on the screen the area's
        // middle is on.
        let flash = matches!(action, Action::Copy | Action::Save).then_some(rect);
        let center = (
            rect.x.saturating_add((rect.w / 2) as i32),
            rect.y.saturating_add((rect.h / 2) as i32),
        );
        let monitor = self.monitor_at(center);
        let Some(captures) = self.close_selection(flash, None) else {
            return;
        };
        let parts: Vec<((i32, i32), RgbaImage)> = positions
            .into_iter()
            .zip(captures)
            .filter_map(|(pos, capture)| capture.map(|c| (pos, c)))
            .collect();
        let target = ExportTarget {
            save_dir: save_folder(&self.config),
            copy_on_save,
            file_name: self.config.file_name.clone(),
            format: self.config.format,
        };
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let refs: Vec<((i32, i32), &RgbaImage)> =
                    parts.iter().map(|(p, c)| (*p, c)).collect();
                let image = crop_desktop(&refs, rect);
                let image = Session::new(image, (rect.x, rect.y), annotations).export();
                if let Some((notice, file)) = export(&image, action, &target) {
                    let _ = proxy.send_event(AppEvent::Exported {
                        notice,
                        file,
                        monitor,
                    });
                }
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

    /// Turns off Snipping Tool's PrintScreen option without asking: the user
    /// just pressed "Fix it" in Settings.
    fn fix_snipping(&self) {
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("snipping-fix".into())
            .spawn(move || {
                let answer = match platform::disable_snipping_printscreen() {
                    Ok(()) => {
                        log::info!("turned off Snipping Tool's PrintScreen option");
                        SnippingAnswer::Fixed
                    }
                    Err(e) => {
                        log::error!("{e}");
                        SnippingAnswer::FixFailed
                    }
                };
                let _ = proxy.send_event(AppEvent::SnippingAnswer(answer));
            });
        if let Err(e) = spawned {
            log::error!("starting the Snipping Tool fix: {e}");
        }
    }

    fn on_snipping_answer(&mut self, answer: SnippingAnswer) {
        match answer {
            SnippingAnswer::Fixed => {
                self.snipping_conflict = false;
                self.redraw_settings();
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

    /// Opens the tray menu next to the icon, on the monitor under the
    /// cursor (all in physical desktop pixels).
    fn open_menu(&mut self, event_loop: &ActiveEventLoop, cursor: (f64, f64), icon: [f64; 4]) {
        if self.session.is_some() {
            return;
        }
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let contains = |m: &winit::monitor::MonitorHandle| {
            let (p, s) = (m.position(), m.size());
            let (x, y) = (cursor.0 - f64::from(p.x), cursor.1 - f64::from(p.y));
            (0.0..f64::from(s.width)).contains(&x) && (0.0..f64::from(s.height)).contains(&y)
        };
        let Some(monitor) = event_loop
            .available_monitors()
            .find(contains)
            .or_else(|| event_loop.primary_monitor())
        else {
            return;
        };
        menu.open(cursor, icon, &monitor, self.snipping_conflict);
        platform::focus_overlay(menu.window());
    }

    fn menu_chose(&mut self, event_loop: &ActiveEventLoop, item: MenuItem) {
        match item {
            MenuItem::Take | MenuItem::Record => self.capture_from_tray(event_loop),
            MenuItem::Settings => self.open_settings(event_loop),
            MenuItem::FixConflict => self.ask_about_snipping(),
            MenuItem::Quit => event_loop.exit(),
        }
    }

    /// Opens Settings, or brings it to the front when it is already open.
    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.settings {
            window.raise();
            return;
        }
        self.autostart = autostart::is_enabled();
        let mut window = match SettingsWindow::new(event_loop, self.font.as_deref()) {
            Ok(window) => window,
            Err(e) => {
                log::error!("opening settings: {e}");
                return;
            }
        };
        platform::tweak_settings_window(window.window());
        let (model, now) = (self.settings_model(), self.now());
        let actions = window.show(&model, now);
        self.settings = Some(window);
        log::info!("settings opened");
        for action in actions {
            self.apply_setting(action);
        }
    }

    fn redraw_settings(&self) {
        if let Some(window) = &self.settings {
            window.request_redraw();
        }
    }

    /// What the settings screen shows.
    fn settings_model(&self) -> SettingsModel {
        SettingsModel {
            autostart: self.autostart,
            snipping_conflict: self.snipping_conflict,
            start_mode: self.config.start_mode,
            show_hints: self.config.show_hints,
            style: initial_style(&self.config),
            remember_style: self.config.remember_style,
            save_dir: save_folder(&self.config)
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
            save_dir_is_default: self.config.save_dir.is_none(),
            copy_on_save: self.config.copy_on_save,
            version: env!("CARGO_PKG_VERSION").into(),
            custom: self.config.custom,
            palette: self.config.palette.clone(),
            toolbar: self.config.toolbar.clone(),
            start_tool: self.config.start_tool,
            enter_action: self.config.enter_action,
            tray_delay: self.config.tray_delay,
            magnifier: self.config.magnifier,
            format: self.config.format,
            file_name: self.config.file_name.clone(),
            keymap: self.config.keymap.clone(),
            record_format: self.config.record_format,
            gif_limit: self.config.gif_limit,
            file_name_example: save::screenshot_file_name(
                &self.config.file_name,
                chrono::Local::now().naive_local(),
                0,
                self.config.format,
            ),
        }
    }

    fn settings_event(&mut self, event: &WindowEvent) {
        let model = self.settings_model();
        let now = self.now();
        let Some(window) = self.settings.as_mut() else {
            return;
        };
        for action in window.on_window_event(event, &model, now) {
            self.apply_setting(action);
        }
    }

    fn apply_setting(&mut self, action: SettingsAction) {
        let before = self.config.clone();
        let config = &mut self.config;
        match action {
            SettingsAction::Close => {
                self.settings = None;
                return;
            }
            SettingsAction::Minimize => {
                if let Some(window) = &self.settings {
                    window.window().set_minimized(true);
                }
                return;
            }
            SettingsAction::DragWindow => {
                if let Some(window) = &self.settings
                    && let Err(e) = window.window().drag_window()
                {
                    log::warn!("moving the settings window: {e}");
                }
                return;
            }
            SettingsAction::SetAutostart(on) => match autostart::set_enabled(on) {
                Ok(()) => {
                    log::info!(
                        "start with Windows turned {}",
                        if on { "on" } else { "off" }
                    );
                    self.autostart = on;
                }
                Err(e) => log::error!("{e}"),
            },
            SettingsAction::FixSnipping => self.fix_snipping(),
            SettingsAction::ChooseSaveFolder => self.choose_save_folder(),
            SettingsAction::OpenSaveFolder => {
                if let Some(dir) = save_folder(config) {
                    platform::open_folder(&dir);
                }
            }
            SettingsAction::OpenLink(url) => platform::open_url(url),
            SettingsAction::ResetSaveFolder => config.save_dir = None,
            SettingsAction::SetStartMode(mode) => config.start_mode = mode,
            SettingsAction::SetShowHints(on) => config.show_hints = on,
            SettingsAction::SetColor(color) => {
                config.draw_color = Some([color.r(), color.g(), color.b()]);
            }
            SettingsAction::SetWidth(width) => config.draw_width = Some(width),
            SettingsAction::SetCustomColor(color) => {
                config.custom.set_color(color);
                config.custom.remember(color);
                config.draw_color = Some([color.r(), color.g(), color.b()]);
            }
            SettingsAction::SetPaletteColor(index, color) => {
                // The start color follows the palette color it was.
                let old = config
                    .palette
                    .colors()
                    .get(index)
                    .map(|c| [c.r(), c.g(), c.b()]);
                config.palette.set(index, color);
                config.custom.remember(color);
                if old.is_some() && config.draw_color == old {
                    config.draw_color = Some([color.r(), color.g(), color.b()]);
                }
            }
            SettingsAction::AddPaletteColor(color) => {
                config.palette.add(color);
            }
            SettingsAction::RemovePaletteColor(index) => config.palette.remove(index),
            SettingsAction::ResetPalette => config.palette = Default::default(),
            SettingsAction::SetCustomWidth(width) => {
                config.custom.set_width(width);
                config.draw_width = config.custom.width;
            }
            SettingsAction::SetRememberStyle(on) => config.remember_style = on,
            SettingsAction::SetCopyOnSave(on) => config.copy_on_save = on,
            SettingsAction::SetToolbarShown(button, on) => config.toolbar.set_shown(button, on),
            SettingsAction::MoveToolbarItem(from, to) => config.toolbar.move_item(from, to),
            SettingsAction::ResetToolbar => config.toolbar = Default::default(),
            SettingsAction::SetStartTool(tool) => config.start_tool = tool,
            SettingsAction::SetEnterAction(action) => config.enter_action = action,
            SettingsAction::SetTrayDelay(seconds) => config.tray_delay = seconds,
            SettingsAction::SetMagnifier(on) => config.magnifier = on,
            SettingsAction::SetFormat(format) => config.format = format,
            SettingsAction::SetFileName(name) => config.file_name = name,
            SettingsAction::OpenLogFolder => {
                if let Some(dir) = self.config_path.as_deref().and_then(|p| p.parent()) {
                    platform::open_folder(dir);
                }
            }
            SettingsAction::SetRecordFormat(format) => config.record_format = format,
            SettingsAction::SetGifLimit(seconds) => config.gif_limit = seconds,
            SettingsAction::SetShortcut(command, combo) => {
                config.keymap.bind(command, combo);
            }
            SettingsAction::ResetSettings => {
                // Only printaí's own file: Start with Windows lives in the
                // registry and keeps its switch.
                *config = Config {
                    snipping_prompt_dismissed: config.snipping_prompt_dismissed,
                    ..Config::default()
                };
                log::info!("settings reset");
            }
        }
        if self.config != before {
            self.store_config();
        }
        self.redraw_settings();
    }

    /// Opens the folder picker on a worker thread (it blocks until closed).
    fn choose_save_folder(&mut self) {
        if self.picking_folder {
            return;
        }
        let start = save_folder(&self.config);
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("folder-picker".into())
            .spawn(move || {
                let picked = platform::pick_folder(start.as_deref());
                let _ = proxy.send_event(AppEvent::SaveFolderPicked(picked));
            });
        match spawned {
            Ok(_) => self.picking_folder = true,
            Err(e) => log::error!("opening the folder picker: {e}"),
        }
    }

    fn on_save_folder_picked(&mut self, picked: Option<PathBuf>) {
        self.picking_folder = false;
        if let Some(dir) = picked {
            log::info!("screenshots now save to {}", dir.display());
            self.config.save_dir = Some(dir);
            self.store_config();
        }
        self.redraw_settings();
    }

    fn store_config(&self) {
        if let Some(path) = &self.config_path
            && let Err(e) = config::store(path, &self.config)
        {
            log::error!("saving config: {e}");
        }
    }
}

/// Where and how the export thread saves, from the settings.
struct ExportTarget {
    save_dir: Option<PathBuf>,
    copy_on_save: bool,
    /// How saved files are named, and their format.
    file_name: String,
    format: ImageFormat,
}

/// Runs on a worker thread: copies or saves the finished image. Says how
/// it went, with the saved file if any; `None` when the Save As dialog was
/// closed.
fn export(
    image: &RgbaImage,
    action: Action,
    target: &ExportTarget,
) -> Option<(Notice, Option<PathBuf>)> {
    let now = chrono::Local::now().naive_local();
    let copy = |image: &RgbaImage| match clipboard::copy_image(image) {
        Ok(()) => true,
        Err(e) => {
            log::error!("{e}");
            false
        }
    };
    let saved = |path: PathBuf, copied: bool| {
        log::info!("saved {}", path.display());
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        (Notice::Saved { file, copied }, Some(path))
    };
    const NOT_SAVED: Notice = Notice::Failed("Couldn't save the screenshot");
    Some(match action {
        Action::Copy | Action::Enter => match copy(image) {
            true => (Notice::Copied, None),
            false => (Notice::Failed("Couldn't copy the screenshot"), None),
        },
        Action::Save => {
            let copied = target.copy_on_save && copy(image);
            let Some(dir) = &target.save_dir else {
                log::error!("no folder to save the screenshot in");
                return Some((NOT_SAVED, None));
            };
            match save::save_image(image, dir, &target.file_name, target.format, now) {
                Ok(path) => saved(path, copied),
                Err(e) => {
                    log::error!("saving screenshot to {}: {e}", dir.display());
                    (NOT_SAVED, None)
                }
            }
        }
        Action::SaveAs => {
            let name = save::screenshot_file_name(&target.file_name, now, 0, target.format);
            let dir = target.save_dir.as_deref();
            // `None`: the user closed the dialog.
            let path = save::ask_save_path(dir, &name, target.format)?;
            match save::save_image_to(image, &path) {
                Ok(()) => saved(path, false),
                Err(e) => {
                    log::error!("saving screenshot to {}: {e}", path.display());
                    (NOT_SAVED, None)
                }
            }
        }
    })
}

/// What saving a recording needs from the settings.
struct SaveJob {
    action: Action,
    /// Also put the file on the clipboard.
    copy: bool,
    /// The format picked on the bar, over `setting`.
    picked: Option<OutputFormat>,
    setting: printai_editor::options::RecordFormat,
    gif_limit: u32,
    save_dir: Option<PathBuf>,
    file_name: String,
}

/// Encodes `reader` as GIF or MP4 into the place `job.action` says: the
/// save folder, a Save As path, or the clips folder for Copy. `None` when
/// the Save As dialog was closed.
fn save_recording(reader: &FrameReader, job: &SaveJob) -> Result<Option<Action>, String> {
    let format = job
        .picked
        .unwrap_or_else(|| choose_format(job.setting, reader.duration(), job.gif_limit));
    let ext = match format {
        OutputFormat::Gif => "gif",
        OutputFormat::Mp4 => "mp4",
    };
    let now = chrono::Local::now().naive_local();
    let path = match job.action {
        Action::SaveAs => {
            let name = save::file_name(&job.file_name, now, 0, ext);
            match save::ask_recording_path(job.save_dir.as_deref(), &name, ext) {
                Some(path) => path,
                None => return Ok(None),
            }
        }
        Action::Copy => save::new_file(&platform::record::clips_dir(), &job.file_name, ext, now)
            .map_err(|e| format!("making the clip file: {e}"))?,
        Action::Save | Action::Enter => {
            let dir = job.save_dir.as_deref().ok_or("no folder to save in")?;
            save::new_file(dir, &job.file_name, ext, now)
                .map_err(|e| format!("making the file in {}: {e}", dir.display()))?
        }
    };
    match format {
        OutputFormat::Gif => {
            encode_gif(reader, &path).map_err(|e| format!("writing the GIF: {e}"))?
        }
        OutputFormat::Mp4 => platform::mp4::encode_mp4(reader, &path)?,
    }
    log::info!("recording saved to {}", path.display());
    if job.copy {
        clipboard::copy_file(&path)?;
    }
    Ok(Some(job.action))
}

impl ApplicationHandler<AppEvent> for App {
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        use winit::event_loop::ControlFlow;
        let recording = self.recording.as_ref().is_some_and(|r| r.session.is_some());
        if recording {
            self.recording_tick();
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + RECORDING_TICK));
        }
        let busy = self.recording.is_some()
            || self.session.is_some()
            || self.settings.is_some()
            || self.menu.as_ref().is_some_and(MenuWindow::is_visible)
            || self.toast.as_ref().is_some_and(ToastWindow::is_visible)
            || self.overlays.iter().any(OverlayWindow::is_visible);
        match self.idle.step(busy, Instant::now()) {
            Step::Release => {
                platform::release_idle_memory();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Step::WakeAt(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            Step::Wait if !recording => event_loop.set_control_flow(ControlFlow::Wait),
            Step::Wait => {}
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        let conflict =
            snipping::snipping_enabled(platform::read_snipping_value(), platform::windows_build());
        self.snipping_conflict = conflict;
        match tray::create_tray() {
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
        platform::record::clean_clips();
        match MenuWindow::new(event_loop, self.font.as_deref()) {
            Ok(menu) => {
                platform::tweak_menu_window(menu.window());
                self.menu = Some(menu);
            }
            Err(e) => log::error!("creating the tray menu: {e}"),
        }
        match ToastWindow::new(event_loop, self.font.as_deref()) {
            Ok(toast) => {
                // Out of the taskbar and of captures, like the overlays.
                platform::tweak_overlay(toast.window());
                self.toast = Some(toast);
            }
            Err(e) => log::error!("creating the done note: {e}"),
        }
        if std::mem::take(&mut self.settings_pending) {
            self.open_settings(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::PrintScreen => self.on_printscreen(event_loop),
            AppEvent::Tray(e) if tray::is_left_click(&e) => self.capture_from_tray(event_loop),
            AppEvent::DelayTick { id, left } => {
                if id == self.delay_id
                    && let Some(tray) = &self.tray
                {
                    tray.set_tooltip(&format!("printaí: capturing in {left}…"));
                }
            }
            AppEvent::RecordingDone(result) => self.recording_done(result),
            AppEvent::Exported {
                notice,
                file,
                monitor,
            } => self.show_toast(notice, file, monitor),
            AppEvent::OpenSettings if !self.started => self.settings_pending = true,
            AppEvent::OpenSettings => self.open_settings(event_loop),
            AppEvent::DelayDone(id) => {
                if id == self.delay_id {
                    self.on_printscreen(event_loop);
                }
            }
            AppEvent::Tray(e) => {
                if let Some((cursor, icon)) = tray::right_click_at(&e) {
                    self.open_menu(event_loop, cursor, icon);
                }
            }
            AppEvent::SnippingAnswer(answer) => self.on_snipping_answer(answer),
            AppEvent::SaveFolderPicked(picked) => self.on_save_folder_picked(picked),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let now = self.now();
        if let Some(toast) = self.toast.as_mut()
            && toast.id() == id
        {
            if toast.on_window_event(&event, now) == Some(ToastOutcome::ShowFile)
                && let Some(file) = &self.toast_file
            {
                platform::show_in_folder(file);
            }
            return;
        }
        if let Some(menu) = self.menu.as_mut()
            && menu.id() == id
        {
            match menu.on_window_event(&event) {
                Some(MenuOutcome::Chose(item)) => {
                    menu.hide();
                    self.menu_chose(event_loop, item);
                }
                Some(MenuOutcome::Close) => menu.hide(),
                None => {}
            }
            return;
        }
        if self.settings.as_ref().is_some_and(|w| w.id() == id) {
            self.settings_event(&event);
            return;
        }
        let Some(index) = self.overlays.iter().position(|o| o.id() == id) else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested) {
            self.close_selection(None, None);
            return;
        }
        let revision = self.desk.revision();
        let now = self.now();
        let outcome = self.overlays[index].on_window_event(&event, &mut self.desk, index, now);
        if self.desk.revision() != revision {
            // The shared selection changed: every monitor shows its part.
            for (i, overlay) in self.overlays.iter().enumerate() {
                if i != index {
                    overlay.request_redraw();
                }
            }
        }
        match outcome {
            Some(OverlayOutcome::Finish(_, action)) if self.recording.is_some() => {
                self.finish_recording(action);
            }
            Some(OverlayOutcome::Finish(rect, action)) => self.finish(rect, action),
            Some(OverlayOutcome::Cancelled) if self.recording.is_some() => {
                if let Some(session) = self.recording.take().and_then(|r| r.session) {
                    session.discard();
                }
                // The recording state stays until the overlay is gone, so its
                // fade shows the live screen, not the old frozen capture (the
                // next capture starts a new desktop).
                self.close_selection(None, None);
            }
            Some(OverlayOutcome::ModeChanged(mode)) => self.mode_changed(mode),
            Some(OverlayOutcome::Cancelled) => {
                self.close_selection(None, None);
            }
            Some(OverlayOutcome::Record) => self.on_record(),
            Some(OverlayOutcome::RecordFormat(format)) => self.pick_record_format(format),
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
    fn a_fresh_config_starts_with_the_default_style() {
        assert_eq!(initial_style(&Config::default()), Style::default());
    }

    #[test]
    fn the_last_style_is_remembered_and_restored() {
        let mut config = Config::default();
        let green_thick = Style::from_parts([34, 197, 94], 10.0);
        assert!(remember_style(&mut config, green_thick));
        assert_eq!(initial_style(&config), green_thick);
        // Nothing changed: nothing to save.
        assert!(!remember_style(&mut config, green_thick));
    }

    #[test]
    fn the_overlay_opens_in_the_chosen_mode_or_the_last_one() {
        let mut config = Config {
            capture_mode: CaptureMode::AllScreens,
            ..Config::default()
        };
        assert_eq!(initial_mode(&config), CaptureMode::AllScreens);
        config.start_mode = Some(CaptureMode::Screen);
        assert_eq!(initial_mode(&config), CaptureMode::Screen);
    }

    #[test]
    fn the_style_is_not_remembered_when_that_is_turned_off() {
        let mut config = Config {
            remember_style: false,
            ..Config::default()
        };
        assert!(!remember_style(
            &mut config,
            Style::from_parts([1, 2, 3], 10.0)
        ));
        assert_eq!(config.draw_color, None);
    }

    #[test]
    fn saving_goes_to_the_chosen_folder() {
        let config = Config {
            save_dir: Some(PathBuf::from("D:\\Prints")),
            ..Config::default()
        };
        assert_eq!(save_folder(&config), Some(PathBuf::from("D:\\Prints")));
        assert_eq!(save_folder(&Config::default()), save::default_dir());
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
