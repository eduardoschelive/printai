//! One borderless, always-on-top overlay window per monitor, each with its own
//! OpenGL context and egui instance. Created hidden at startup; `show` only
//! uploads the capture and makes it visible, so PrintScreen responds at once.

use crate::blur::blurred_thumbnail;
use crate::desktop::Desktop;
use crate::gl_window::GlWindow;
use crate::overlay_ui::{OverlayOutcome, OverlayState, OverlayView, overlay_ui};
use image::RgbaImage;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowId, WindowLevel};

/// Overlay windows are this many pixels shorter than their monitor. A GPU
/// window that exactly covers a monitor is treated as a fullscreen game by
/// GPU overlays (the NVIDIA "Alt+Z" popup), so the overlay is never exactly
/// fullscreen; the capture is still shown at 1:1.
pub const WINDOW_HEIGHT_INSET_PX: u32 = 1;

/// The overlay window size for a monitor of `monitor` physical pixels.
pub fn overlay_window_size(monitor: PhysicalSize<u32>) -> PhysicalSize<u32> {
    PhysicalSize::new(
        monitor.width,
        monitor.height.saturating_sub(WINDOW_HEIGHT_INSET_PX).max(1),
    )
}

/// A hidden overlay's size: the driver keeps buffers as big as the window
/// for as long as it exists, so it only covers its monitor while shown.
const HIDDEN_SIZE: PhysicalSize<u32> = PhysicalSize::new(1, 1);

/// How much smaller the blurred copy behind the glass panels is.
const BLUR_FACTOR: u32 = 16;

struct Capture {
    texture: egui::TextureHandle,
    blurred: egui::TextureHandle,
    size: [u32; 2],
}

pub struct OverlayWindow {
    gl: GlWindow,
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    capture: Option<Capture>,
    state: OverlayState,
    visible: bool,
    /// Clicks currently go through to the window below.
    click_through: std::cell::Cell<bool>,
}

impl OverlayWindow {
    /// Creates the overlay for `monitor`, hidden. `font` (a TTF/OTF file)
    /// replaces egui's default UI font when given.
    pub fn new(
        event_loop: &ActiveEventLoop,
        monitor: MonitorHandle,
        font: Option<&[u8]>,
    ) -> Result<Self, String> {
        let monitor_position = monitor.position();
        let monitor_size = monitor.size();
        let attributes = Window::default_attributes()
            .with_title("printaí")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(monitor_position)
            .with_inner_size(HIDDEN_SIZE)
            .with_visible(false);
        // Don't wait for vsync: with one window per monitor, each swap would
        // wait for the others and halve the animation frame rate. The
        // overlays are ordinary composed windows, so there is no tearing.
        let gl = GlWindow::new(event_loop, attributes, font, false, true)?;
        Ok(Self {
            gl,
            monitor_position,
            monitor_size,
            capture: None,
            state: OverlayState::default(),
            visible: false,
            click_through: std::cell::Cell::new(false),
        })
    }

    pub fn id(&self) -> WindowId {
        self.gl.window().id()
    }

    pub fn window(&self) -> &Window {
        self.gl.window()
    }

    pub fn monitor_position(&self) -> PhysicalPosition<i32> {
        self.monitor_position
    }

    pub fn monitor_size(&self) -> PhysicalSize<u32> {
        self.monitor_size
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Shows `capture` frozen under the dimmed overlay. The first frame is
    /// painted before the window becomes visible, so stale content never shows.
    /// `index` is this overlay's monitor in `desk`; `now` the shared clock.
    /// Taking keyboard focus is left to the platform layer: winit's
    /// `focus_window` fakes an Alt press, which can leave the previous app's
    /// menu bar active.
    pub fn show(&mut self, capture: &RgbaImage, desk: &mut Desktop, index: usize, now: f64) {
        // Placed every time: Windows may have moved the hidden window (a
        // monitor slept, a dock came back).
        let window = self.gl.window();
        window.set_outer_position(self.monitor_position);
        if let Some(applied) = window.request_inner_size(overlay_window_size(self.monitor_size)) {
            self.gl.resize(applied);
        }
        self.set_capture(capture);
        self.state = OverlayState::default();
        self.visible = true;
        self.redraw(desk, index, now);
        self.gl.window().set_visible(true);
    }

    /// Lets clicks through to the window below (`true`), or takes them
    /// again. Only touches the window when that changes.
    pub fn set_click_through(&self, on: bool) {
        if self.click_through.get() == on {
            return;
        }
        match self.gl.window().set_cursor_hittest(!on) {
            Ok(()) => self.click_through.set(on),
            Err(e) => log::warn!("letting clicks through the overlay: {e}"),
        }
    }

    /// The editing bar and its open popover as last drawn, in global
    /// desktop pixels.
    pub fn bar_rect_global(&self) -> Option<egui::Rect> {
        let scale = self.gl.window().scale_factor() as f32;
        let origin = egui::pos2(
            self.monitor_position.x as f32,
            self.monitor_position.y as f32,
        );
        self.state.bar_rect().map(|r| {
            egui::Rect::from_min_max(
                origin + r.min.to_vec2() * scale,
                origin + r.max.to_vec2() * scale,
            )
        })
    }

    /// Whether a click at `cursor` (global pixels) should go to the app
    /// below (see `overlay_ui::click_through`).
    pub fn clicks_through_at(&self, desk: &Desktop, cursor: (i32, i32)) -> bool {
        let p = egui::pos2(cursor.0 as f32, cursor.1 as f32);
        crate::overlay_ui::click_through(desk, self.bar_rect_global(), p)
    }

    /// Shows `text` over the bar for a few seconds.
    pub fn notify(&mut self, text: &'static str) {
        self.state.notify(text);
        self.gl.window().request_redraw();
    }

    /// Shows only `toast` and ignores input (a recording is being saved)
    /// until `close`.
    pub fn hold(&mut self, toast: &'static str) {
        self.state.hold(toast);
        self.gl.window().request_redraw();
    }

    /// Asks for a frame, e.g. because the shared selection changed.
    pub fn request_redraw(&self) {
        if self.visible {
            self.gl.window().request_redraw();
        }
    }

    /// Swaps the frozen capture while open, keeping the selection in progress.
    pub fn replace_capture(&mut self, capture: &RgbaImage) {
        self.set_capture(capture);
        self.gl.window().request_redraw();
    }

    fn set_capture(&mut self, capture: &RgbaImage) {
        let size = [capture.width(), capture.height()];
        let ctx = self.gl.egui_ctx();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [size[0] as usize, size[1] as usize],
            capture.as_raw(),
        );
        let texture = ctx.load_texture("capture", image, egui::TextureOptions::NEAREST);
        let small = blurred_thumbnail(capture, BLUR_FACTOR);
        let blurred_image = egui::ColorImage::from_rgba_unmultiplied(
            [small.width() as usize, small.height() as usize],
            small.as_raw(),
        );
        let blurred = ctx.load_texture("blurred", blurred_image, egui::TextureOptions::LINEAR);
        self.capture = Some(Capture {
            texture,
            blurred,
            size,
        });
    }

    /// Plays the close animation (with a copy flash when `flash`, holding
    /// `toast` on screen first when given), then hides.
    pub fn close(&mut self, flash: bool, toast: Option<&'static str>) {
        if self.visible {
            self.state.begin_close_with(flash, toast);
            self.gl.window().request_redraw();
        }
    }

    /// Hides the window and frees the capture textures.
    pub fn hide(&mut self) {
        // Hidden first: changing how it takes clicks redraws a shown window.
        self.gl.window().set_visible(false);
        self.set_click_through(false);
        self.visible = false;
        self.capture = None;
        self.state = OverlayState::default();
        // One more frame, never presented, so egui hands the textures' memory
        // back to the GPU.
        self.gl.frame(|_| {}, false);
        self.shrink();
    }

    /// Down to `HIDDEN_SIZE`, so the driver lets go of the screen-sized
    /// buffers a window this big draws into (tens of megabytes each).
    fn shrink(&mut self) {
        if let Some(applied) = self.gl.window().request_inner_size(HIDDEN_SIZE) {
            self.gl.resize(applied);
        }
        // Drawn once at the new size, never shown, for the old buffers to go.
        self.gl.frame(|_| {}, true);
    }

    pub fn on_window_event(
        &mut self,
        event: &WindowEvent,
        desk: &mut Desktop,
        index: usize,
        now: f64,
    ) -> Option<OverlayOutcome> {
        match event {
            WindowEvent::Resized(size) => {
                self.gl.resize(*size);
                None
            }
            WindowEvent::ScaleFactorChanged {
                inner_size_writer, ..
            } => {
                // Keep covering the monitor pixel for pixel; Windows would
                // otherwise rescale the window when it lands on a monitor with
                // a different DPI.
                let size = if self.visible {
                    overlay_window_size(self.monitor_size)
                } else {
                    HIDDEN_SIZE
                };
                let mut writer = inner_size_writer.clone();
                if let Err(e) = writer.request_inner_size(size) {
                    log::warn!("keeping overlay size on DPI change: {e}");
                }
                None
            }
            WindowEvent::RedrawRequested if self.visible => self.redraw(desk, index, now),
            // egui drops a button release it can't place (the pointer left the
            // window mid-drag), and a drag never gets one if focus is lost: end
            // drags from the raw window events too.
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            }
            | WindowEvent::Focused(false) => {
                self.state.primary_released(desk);
                if self.visible {
                    self.gl.on_window_event(event);
                    self.gl.window().request_redraw();
                }
                None
            }
            _ => {
                if self.visible && self.gl.on_window_event(event) {
                    self.gl.window().request_redraw();
                }
                None
            }
        }
    }

    fn redraw(&mut self, desk: &mut Desktop, index: usize, now: f64) -> Option<OverlayOutcome> {
        let mut outcome = None;
        let state = &mut self.state;
        let capture = &self.capture;
        let window = self.gl.window().inner_size();
        let origin = egui::pos2(
            self.monitor_position.x as f32,
            self.monitor_position.y as f32,
        );
        let drew = self.gl.frame(
            |ui| {
                if let Some(c) = capture {
                    let view = OverlayView {
                        capture: &c.texture,
                        blurred: &c.blurred,
                        image_size: c.size,
                        view_px: [c.size[0].min(window.width), c.size[1].min(window.height)],
                        monitor: index,
                        origin,
                    };
                    outcome = overlay_ui(ui, state, desk, &view, now);
                }
            },
            true,
        );
        if !drew {
            return None;
        }
        if self.state.close_finished() {
            self.hide();
        } else if self.gl.wants_repaint() {
            // An animation is running: keep drawing until it settles.
            self.gl.window().request_redraw();
        }
        outcome
    }
}
