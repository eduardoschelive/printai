//! A winit window with egui, drawn on the CPU by `soft::SoftRenderer` into
//! a buffer the platform layer owns and puts on screen: what the overlays,
//! the tray menu, the note and the settings window are drawn in.

use crate::soft::{Dirty, SoftRenderer, Target};
use egui::{ViewportId, ViewportInfo};
use std::time::{Duration, Instant};
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

/// Where a window's pixels go, provided by the platform layer (this crate
/// has no OS code): a buffer of premultiplied BGRA pixels it can hand to
/// the OS as is.
pub trait Surface {
    /// The buffer for a `width` x `height` frame, kept between frames, and
    /// whether its contents are new (so the whole frame must be drawn).
    /// `None` when there is nothing to draw into.
    fn buffer(&mut self, width: u32, height: u32) -> Option<(&mut [u32], bool)>;
    /// Puts the frame on screen; `dirty` is what changed since the last one.
    fn present(&mut self, dirty: Option<Dirty>);
    /// Shows or hides a see-through window (an opaque one goes through
    /// winit).
    fn set_visible(&mut self, visible: bool);
    /// Lets clicks through to what is below (`true`), or takes them.
    fn set_click_through(&mut self, on: bool);
}

/// Makes the surface for a window: `see_through` windows blend with what
/// is behind them, pixel by pixel.
pub type MakeSurface = fn(&Window, bool) -> Result<Box<dyn Surface>, String>;

/// When a window wants its next frame: at once (something moves), at a
/// set moment (egui asked for one later, say when a tooltip is due), or
/// not until something happens.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RepaintClock {
    at: Option<Instant>,
}

impl RepaintClock {
    /// After a frame that asked for the next one `delay` from `now`
    /// (`Duration::MAX`: no need), never sooner than `FRAME_GAP`.
    pub fn after_frame(&mut self, delay: Duration, now: Instant) {
        self.at = (delay < Duration::MAX)
            .then(|| now.checked_add(delay.max(FRAME_GAP)))
            .flatten();
    }

    /// Whether the frame asked for later is due at `now` (then it is
    /// forgotten), else when it will be.
    pub fn poll(&mut self, now: Instant) -> (bool, Option<Instant>) {
        match self.at {
            Some(at) if at <= now => {
                self.at = None;
                (true, None)
            }
            at => (false, at),
        }
    }
}

/// The shortest time between two frames: about 60 a second, however
/// often egui asks.
pub const FRAME_GAP: Duration = Duration::from_micros(16_600);

/// egui's own textures: its font atlas is this wide. Captures don't go
/// through egui (see `upload_image`), so it can stay small.
const MAX_TEXTURE_SIDE: usize = 2048;

pub struct SoftWindow {
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    viewport_info: ViewportInfo,
    renderer: SoftRenderer,
    surface: Box<dyn Surface>,
    see_through: bool,
    repaint: RepaintClock,
    // Last: the surface and egui go before the window they belong to.
    window: Window,
}

impl SoftWindow {
    /// Creates the window from `attributes`, egui with `font` (a TTF/OTF
    /// file) as its UI font when given, and its surface from `make`.
    /// `see_through`: what isn't painted shows what is behind the window.
    pub fn new(
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        font: Option<&[u8]>,
        see_through: bool,
        make: MakeSurface,
    ) -> Result<Self, String> {
        let window = event_loop
            .create_window(attributes)
            .map_err(|e| format!("creating window: {e}"))?;
        let surface = make(&window, see_through)?;
        let egui_ctx = egui::Context::default();
        egui_ctx.set_fonts(crate::fonts::font_definitions(font));
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            event_loop.system_theme(),
            Some(MAX_TEXTURE_SIDE),
        );
        Ok(Self {
            egui_ctx,
            egui_winit,
            viewport_info: ViewportInfo::default(),
            renderer: SoftRenderer::default(),
            surface,
            see_through,
            repaint: RepaintClock::default(),
            window,
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn egui_ctx(&self) -> &egui::Context {
        &self.egui_ctx
    }

    /// The buffer follows the window's size on the next frame.
    pub fn resize(&self, _size: PhysicalSize<u32>) {}

    /// Feeds a window event to egui; true when it wants a new frame.
    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        self.egui_winit.on_window_event(&self.window, event).repaint
    }

    /// Runs `ui` for one frame and draws it; `present` puts it on screen (a
    /// hidden window's frame is only for letting textures go). Returns
    /// false if there was nothing to draw into.
    pub fn frame(&mut self, ui: impl FnMut(&mut egui::Ui), present: bool) -> bool {
        let raw_input = self.egui_winit.take_egui_input(&self.window);
        let output = self.egui_ctx.run_ui(raw_input, ui);
        let delay = output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.repaint.after_frame(delay, Instant::now());
        for (_, viewport) in output.viewport_output {
            let mut actions = Default::default();
            egui_winit::process_viewport_commands(
                &self.egui_ctx,
                &mut self.viewport_info,
                viewport.commands,
                &self.window,
                &mut actions,
            );
        }
        self.egui_winit
            .handle_platform_output(&self.window, output.platform_output);
        let mut delta = output.textures_delta;
        self.renderer.set_textures(&delta);
        let mut drew = true;
        if present {
            let size = self.window.inner_size();
            match self.surface.buffer(size.width, size.height) {
                Some((pixels, fresh)) => {
                    let primitives = self
                        .egui_ctx
                        .tessellate(output.shapes, output.pixels_per_point);
                    let dirty = self.renderer.paint(
                        Target {
                            pixels,
                            width: size.width,
                            height: size.height,
                            fresh,
                        },
                        &primitives,
                        output.pixels_per_point,
                    );
                    self.surface.present(dirty);
                }
                None => drew = false,
            }
        }
        self.renderer.free_textures(&delta);
        // Handled: egui insists on being told.
        delta.clear();
        drew
    }

    /// Asks for the next frame egui wanted (at once for an animation, later
    /// for a tooltip's delay, never sooner than `FRAME_GAP` after the last)
    /// if it is due at `now`; else says when it will be, for the event loop
    /// to wake up then.
    pub fn poll_repaint(&mut self, now: Instant) -> Option<Instant> {
        let (due, next) = self.repaint.poll(now);
        if due {
            self.window.request_redraw();
        }
        next
    }

    /// Takes `image` as a texture to draw by the returned id, straight
    /// from its pixels; `smooth`: filtered when scaled. Give it back with
    /// `free_image`.
    pub fn upload_image(&mut self, image: &image::RgbaImage, smooth: bool) -> egui::TextureId {
        self.renderer.set_image(image, smooth)
    }

    pub fn free_image(&mut self, id: egui::TextureId) {
        self.renderer.free_image(id);
    }

    pub fn set_visible(&mut self, visible: bool) {
        if self.see_through {
            self.surface.set_visible(visible);
            // Windows keeps showing what a see-through window last drew, so
            // showing it asks for no frame: a frame asked for while it was
            // hidden got lost, and an animation would stop on its first.
            if visible {
                self.window.request_redraw();
            }
        } else {
            self.window.set_visible(visible);
        }
    }

    pub fn set_click_through(&mut self, on: bool) {
        self.surface.set_click_through(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_come_when_wanted_and_never_faster_than_the_gap() {
        let now = Instant::now();
        let mut clock = RepaintClock::default();
        // An animation: the next frame, but not before the gap.
        clock.after_frame(Duration::ZERO, now);
        assert_eq!(clock.poll(now), (false, Some(now + FRAME_GAP)));
        assert_eq!(clock.poll(now + FRAME_GAP), (true, None));
        // Later: at its moment, once.
        let delay = Duration::from_millis(500);
        clock.after_frame(delay, now);
        assert_eq!(clock.poll(now), (false, Some(now + delay)));
        assert_eq!(clock.poll(now + delay), (true, None));
        assert_eq!(clock.poll(now + delay * 2), (false, None), "only once");
        clock.after_frame(Duration::MAX, now);
        assert_eq!(clock.poll(now), (false, None), "nothing wanted");
    }
}
