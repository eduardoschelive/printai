//! One borderless, always-on-top overlay window per monitor, each with its own
//! OpenGL context and egui instance. Created hidden at startup; `show` only
//! uploads the capture and makes it visible, so PrintScreen responds at once.

use crate::blur::blurred_thumbnail;
use crate::overlay_ui::{CaptureMode, OverlayOutcome, OverlayView, SelectionState, overlay_ui};
use egui_glow::EguiGlow;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{
    ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext,
    PossiblyCurrentGlContext,
};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{ApiPreference, DisplayBuilder, GlWindow};
use image::RgbaImage;
use raw_window_handle::HasWindowHandle;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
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

/// How much smaller the blurred copy behind the glass panels is.
const BLUR_FACTOR: u32 = 16;

struct Capture {
    texture: egui::TextureHandle,
    blurred: egui::TextureHandle,
    size: [u32; 2],
}

pub struct OverlayWindow {
    // Field order is drop order: egui and GL objects go before the window.
    egui: EguiGlow,
    gl_surface: Surface<WindowSurface>,
    gl_context: PossiblyCurrentContext,
    window: Window,
    monitor_position: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    capture: Option<Capture>,
    state: SelectionState,
    mode: CaptureMode,
    visible: bool,
}

impl OverlayWindow {
    /// Creates the overlay for `monitor`, hidden.
    /// Creates the overlay for `monitor`, hidden. `font` (a TTF/OTF file)
    /// replaces egui's default UI font when given.
    pub fn new(
        event_loop: &ActiveEventLoop,
        monitor: MonitorHandle,
        font: Option<&[u8]>,
    ) -> Result<Self, String> {
        // glutin's config picker and egui_glow's painter setup can only report
        // failure by panicking; turn that into an error instead of a crash.
        catch_unwind(AssertUnwindSafe(|| Self::create(event_loop, monitor, font)))
            .unwrap_or_else(|_| Err("OpenGL setup panicked".into()))
    }

    fn create(
        event_loop: &ActiveEventLoop,
        monitor: MonitorHandle,
        font: Option<&[u8]>,
    ) -> Result<Self, String> {
        let monitor_position = monitor.position();
        let monitor_size = monitor.size();
        let attributes = Window::default_attributes()
            .with_title("screenxoter")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(monitor_position)
            .with_inner_size(overlay_window_size(monitor_size))
            .with_visible(false);

        let template = ConfigTemplateBuilder::new()
            .prefer_hardware_accelerated(None)
            .with_depth_size(0)
            .with_stencil_size(0)
            .with_transparency(false);
        let (window, gl_config) = DisplayBuilder::new()
            .with_preference(ApiPreference::FallbackEgl)
            .with_window_attributes(Some(attributes.clone()))
            .build(event_loop, template, |mut configs| {
                configs.next().expect("no OpenGL config available")
            })
            .map_err(|e| format!("choosing OpenGL config: {e}"))?;
        let window = match window {
            Some(window) => window,
            None => glutin_winit::finalize_window(event_loop, attributes, &gl_config)
                .map_err(|e| format!("creating window: {e}"))?,
        };

        let gl_display = gl_config.display();
        let raw_handle = window
            .window_handle()
            .map_err(|e| format!("window handle: {e}"))?
            .as_raw();
        let context_attributes = ContextAttributesBuilder::new().build(Some(raw_handle));
        let gles_attributes = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(None))
            .build(Some(raw_handle));
        // SAFETY: the raw window handle belongs to `window`, which outlives the
        // context (it is dropped after it, see the field order).
        let context = unsafe {
            gl_display
                .create_context(&gl_config, &context_attributes)
                .or_else(|_| gl_display.create_context(&gl_config, &gles_attributes))
        }
        .map_err(|e| format!("creating OpenGL context: {e}"))?;

        let surface_attributes = window
            .build_surface_attributes(SurfaceAttributesBuilder::<WindowSurface>::new())
            .map_err(|e| format!("surface attributes: {e}"))?;
        // SAFETY: same window handle as above; the surface is dropped before the window.
        let gl_surface =
            unsafe { gl_display.create_window_surface(&gl_config, &surface_attributes) }
                .map_err(|e| format!("creating OpenGL surface: {e}"))?;
        let gl_context = context
            .make_current(&gl_surface)
            .map_err(|e| format!("activating OpenGL context: {e}"))?;
        // Don't block on vsync: with one window per monitor, each swap would
        // wait for the others and halve the animation frame rate. The
        // overlays are ordinary composed windows, so there is no tearing.
        if let Err(e) = gl_surface.set_swap_interval(&gl_context, SwapInterval::DontWait) {
            log::warn!("disabling vsync wait: {e}");
        }

        // SAFETY: the loader returns function pointers from the context made
        // current just above; a name with a NUL byte yields a null pointer.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                CString::new(name)
                    .map(|name| gl_display.get_proc_address(&name))
                    .unwrap_or(std::ptr::null())
            })
        };
        let egui = EguiGlow::new(
            event_loop,
            Arc::new(gl),
            None,
            Some(window.scale_factor() as f32),
            true,
        );

        if let Some(font) = font {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "ui".to_owned(),
                Arc::new(egui::FontData::from_owned(font.to_vec())),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "ui".to_owned());
            egui.egui_ctx.set_fonts(fonts);
        }

        Ok(Self {
            egui,
            gl_surface,
            gl_context,
            window,
            monitor_position,
            monitor_size,
            capture: None,
            state: SelectionState::default(),
            mode: CaptureMode::default(),
            visible: false,
        })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn window(&self) -> &Window {
        &self.window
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
    pub fn show(&mut self, capture: &RgbaImage, focus: bool, mode: CaptureMode) {
        self.set_capture(capture);
        self.mode = mode;
        self.state = SelectionState::default();
        self.redraw();
        self.window.set_visible(true);
        self.visible = true;
        if focus {
            self.window.focus_window();
        }
    }

    /// Drops the selection (it moved to another monitor).
    pub fn drop_selection(&mut self) {
        self.state.clear_selection();
        self.window.request_redraw();
    }

    /// Takes over a selection being moved from another monitor and focuses
    /// this window so Enter/Esc reach it.
    pub fn adopt_move(&mut self, size_px: [u32; 2], grab_px: [f32; 2]) {
        self.state.adopt_move(size_px, grab_px);
        self.window.focus_window();
        self.window.request_redraw();
    }

    /// Switches the capture mode, dropping any selection in progress.
    pub fn set_mode(&mut self, mode: CaptureMode) {
        self.mode = mode;
        self.state.clear_selection();
        if self.visible {
            self.window.request_redraw();
        }
    }

    /// Swaps the frozen capture while open, keeping the selection in progress.
    pub fn replace_capture(&mut self, capture: &RgbaImage) {
        self.set_capture(capture);
        self.window.request_redraw();
    }

    fn set_capture(&mut self, capture: &RgbaImage) {
        let size = [capture.width(), capture.height()];
        let ctx = &self.egui.egui_ctx;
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

    /// Plays the close animation (with a copy flash when `flash`), then hides.
    pub fn close(&mut self, flash: bool) {
        if self.visible {
            self.state.begin_close(flash);
            self.window.request_redraw();
        }
    }

    /// Hides the window and frees the capture texture.
    pub fn hide(&mut self) {
        self.window.set_visible(false);
        self.visible = false;
        self.capture = None;
        self.state = SelectionState::default();
        // One more (invisible) frame so egui hands the texture free to the GPU.
        self.redraw();
    }

    pub fn on_window_event(&mut self, event: &WindowEvent) -> Option<OverlayOutcome> {
        match event {
            WindowEvent::Resized(size) => {
                if let (Some(w), Some(h)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                {
                    self.gl_surface.resize(&self.gl_context, w, h);
                }
                None
            }
            WindowEvent::ScaleFactorChanged {
                inner_size_writer, ..
            } => {
                // Keep covering the monitor pixel for pixel; Windows would
                // otherwise rescale the window when it lands on a monitor with
                // a different DPI.
                let mut writer = inner_size_writer.clone();
                if let Err(e) = writer.request_inner_size(overlay_window_size(self.monitor_size)) {
                    log::warn!("keeping overlay size on DPI change: {e}");
                }
                None
            }
            WindowEvent::RedrawRequested if self.visible => self.redraw(),
            _ => {
                if self.visible && self.egui.on_window_event(&self.window, event).repaint {
                    self.window.request_redraw();
                }
                None
            }
        }
    }

    fn redraw(&mut self) -> Option<OverlayOutcome> {
        if let Err(e) = self.gl_context.make_current(&self.gl_surface) {
            log::error!("activating OpenGL context: {e}");
            return None;
        }
        let mut outcome = None;
        let state = &mut self.state;
        let capture = &self.capture;
        let window = self.window.inner_size();
        let mode = self.mode;
        self.egui.run(&self.window, |ui| {
            if let Some(c) = capture {
                let view = OverlayView {
                    capture: &c.texture,
                    blurred: &c.blurred,
                    image_size: c.size,
                    view_px: [c.size[0].min(window.width), c.size[1].min(window.height)],
                    mode,
                };
                outcome = overlay_ui(ui, state, &view);
            }
        });
        self.egui.paint(&self.window);
        // A hidden window's frame is only for freeing textures. Presenting it
        // would flash an empty (black) frame while Windows is still taking
        // the window off screen.
        if self.visible
            && let Err(e) = self.gl_surface.swap_buffers(&self.gl_context)
        {
            log::error!("swapping buffers: {e}");
        }
        if self.visible && self.state.close_finished() {
            self.hide();
        } else if self.visible && self.egui.egui_ctx.has_requested_repaint() {
            // An animation is running: keep drawing until it settles.
            self.window.request_redraw();
        }
        outcome
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        if self.gl_context.make_current(&self.gl_surface).is_ok() {
            self.egui.destroy();
        }
    }
}
