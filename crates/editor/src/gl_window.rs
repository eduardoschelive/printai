//! A winit window with its own OpenGL context and egui instance: what the
//! overlays and the settings window are drawn in.

use egui_glow::EguiGlow;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{
    ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext,
    PossiblyCurrentGlContext,
};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::{ApiPreference, DisplayBuilder, GlWindow as _};
use raw_window_handle::HasWindowHandle;
use std::ffi::CString;
use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

pub struct GlWindow {
    // Field order is drop order: egui and GL objects go before the window.
    egui: EguiGlow,
    gl_surface: Surface<WindowSurface>,
    gl_context: PossiblyCurrentContext,
    window: Window,
}

impl GlWindow {
    /// Creates the window from `attributes` with an OpenGL context and egui
    /// set up with `font` (a TTF/OTF file) as its UI font when given.
    /// `vsync`: wait for vertical sync on each frame (fine for one window;
    /// several windows waiting in turn would halve their frame rate).
    pub fn new(
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        font: Option<&[u8]>,
        vsync: bool,
    ) -> Result<Self, String> {
        // glutin's config picker and egui_glow's painter setup can only report
        // failure by panicking; turn that into an error instead of a crash.
        catch_unwind(AssertUnwindSafe(|| {
            Self::create(event_loop, attributes, font, vsync)
        }))
        .unwrap_or_else(|_| Err("OpenGL setup panicked".into()))
    }

    fn create(
        event_loop: &ActiveEventLoop,
        attributes: WindowAttributes,
        font: Option<&[u8]>,
        vsync: bool,
    ) -> Result<Self, String> {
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
        let interval = if vsync {
            SwapInterval::Wait(NonZeroU32::MIN)
        } else {
            SwapInterval::DontWait
        };
        if let Err(e) = gl_surface.set_swap_interval(&gl_context, interval) {
            log::warn!("setting the swap interval: {e}");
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
        egui.egui_ctx
            .set_fonts(crate::fonts::font_definitions(font));

        Ok(Self {
            egui,
            gl_surface,
            gl_context,
            window,
        })
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn egui_ctx(&self) -> &egui::Context {
        &self.egui.egui_ctx
    }

    pub fn resize(&self, size: PhysicalSize<u32>) {
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            self.gl_surface.resize(&self.gl_context, w, h);
        }
    }

    /// Feeds a window event to egui; true when it wants a new frame.
    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        self.egui.on_window_event(&self.window, event).repaint
    }

    /// Runs `ui` for one frame and paints it; `present` puts it on screen
    /// (a hidden window's frame is only for freeing textures). Returns false
    /// if the GL context couldn't be used.
    pub fn frame(&mut self, ui: impl FnMut(&mut egui::Ui), present: bool) -> bool {
        if let Err(e) = self.gl_context.make_current(&self.gl_surface) {
            log::error!("activating OpenGL context: {e}");
            return false;
        }
        self.egui.run(&self.window, ui);
        self.egui.paint(&self.window);
        if present && let Err(e) = self.gl_surface.swap_buffers(&self.gl_context) {
            log::error!("swapping buffers: {e}");
        }
        true
    }

    /// Whether egui asked for another frame (an animation is running).
    pub fn wants_repaint(&self) -> bool {
        self.egui.egui_ctx.has_requested_repaint()
    }
}

impl Drop for GlWindow {
    fn drop(&mut self) {
        if self.gl_context.make_current(&self.gl_surface).is_ok() {
            self.egui.destroy();
        }
    }
}
