//! The note's window: borderless, see-through, always on top, created
//! hidden at startup. It never takes the focus (a copy is usually followed
//! by a paste somewhere else) and lets clicks through unless the note can
//! be clicked.

use crate::soft_window::{MakeSurface, SoftWindow};
use crate::toast_ui::{
    Notice, ToastOutcome, ToastState, text_width, toast_position, toast_size, toast_ui,
};
use egui::{pos2, vec2};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId, WindowLevel};

pub struct ToastWindow {
    gl: SoftWindow,
    state: ToastState,
    visible: bool,
}

impl ToastWindow {
    /// Creates the window, hidden; `font` is the UI font file, if any.
    pub fn new(
        event_loop: &ActiveEventLoop,
        font: Option<&[u8]>,
        make: MakeSurface,
    ) -> Result<Self, String> {
        let attributes = Window::default_attributes()
            .with_title("printaí")
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(1.0, 1.0))
            .with_visible(false);
        let gl = SoftWindow::new(event_loop, attributes, font, true, make)?;
        Ok(Self {
            gl,
            state: ToastState::default(),
            visible: false,
        })
    }

    pub fn id(&self) -> WindowId {
        self.gl.window().id()
    }

    pub fn window(&self) -> &Window {
        self.gl.window()
    }

    /// Shows `notice` at the bottom of the monitor at `position` sized
    /// `size` (physical pixels), whose scale is `scale`; replaces the note
    /// on show, if any.
    pub fn show(
        &mut self,
        notice: Notice,
        (position, size): (PhysicalPosition<i32>, PhysicalSize<u32>),
        scale: f64,
        now: f64,
    ) {
        // Restyled hidden only: changing how a shown window takes clicks
        // makes it flash.
        self.hide();
        let scale = scale as f32;
        // Measured in a frame of its own, never shown.
        let mut width = 0.0;
        self.gl
            .frame(|ui| width = text_width(ui.painter(), &notice), false);
        let points = toast_size(width);
        let pixels = points * scale;
        let window = self.gl.window();
        let monitor = egui::Rect::from_min_size(
            pos2(position.x as f32, position.y as f32),
            vec2(size.width as f32, size.height as f32),
        );
        let at = toast_position(monitor, pixels, scale);
        window.set_outer_position(PhysicalPosition::new(
            at.x.round() as i32,
            at.y.round() as i32,
        ));
        let inner = PhysicalSize::new(pixels.x.round() as u32, pixels.y.round() as u32);
        if let Some(applied) = window.request_inner_size(inner) {
            self.gl.resize(applied);
        }
        self.gl.set_click_through(!notice.clickable());
        self.state.show(notice, now);
        self.visible = true;
        self.redraw(now);
        self.gl.set_visible(true);
    }

    /// A frame egui wanted later: asked for if due, else when it will be
    /// (see `SoftWindow::poll_repaint`).
    pub fn poll_repaint(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.gl.poll_repaint(now)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.gl.set_visible(false);
            self.visible = false;
        }
    }

    /// Handles a window event; returns what a click on the note asks for.
    pub fn on_window_event(&mut self, event: &WindowEvent, now: f64) -> Option<ToastOutcome> {
        match event {
            WindowEvent::Resized(size) => {
                self.gl.resize(*size);
                None
            }
            WindowEvent::RedrawRequested if self.visible => self.redraw(now),
            _ => {
                if self.visible && self.gl.on_window_event(event) {
                    self.gl.window().request_redraw();
                }
                None
            }
        }
    }

    fn redraw(&mut self, now: f64) -> Option<ToastOutcome> {
        let mut outcome = None;
        let state = &mut self.state;
        if !self
            .gl
            .frame(|ui| outcome = toast_ui(ui, state, now).0, true)
        {
            return None;
        }
        if outcome.is_some() || self.state.finished(now) {
            self.hide();
        }
        outcome
    }
}
