//! The settings window: borderless (the screen draws its own title bar),
//! fixed size, centered on the primary monitor. Created when opened from the
//! tray and dropped when closed, so it costs nothing the rest of the time.

use crate::settings_ui::{SettingsAction, SettingsModel, SettingsState, WINDOW_SIZE, settings_ui};
use crate::soft_window::{MakeSurface, SoftWindow};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowId};

pub struct SettingsWindow {
    gl: SoftWindow,
    state: SettingsState,
}

impl SettingsWindow {
    /// Creates the window, hidden until `show`; `font` is the UI font file,
    /// if any.
    pub fn new(
        event_loop: &ActiveEventLoop,
        font: Option<&[u8]>,
        make: MakeSurface,
    ) -> Result<Self, String> {
        let size = LogicalSize::new(f64::from(WINDOW_SIZE[0]), f64::from(WINDOW_SIZE[1]));
        let mut attributes = Window::default_attributes()
            .with_title("printaí Settings")
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(size)
            .with_visible(false);
        if let Some(monitor) = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next())
        {
            let physical = size.to_physical::<i32>(monitor.scale_factor());
            let (p, s) = (monitor.position(), monitor.size());
            attributes = attributes.with_position(PhysicalPosition::new(
                p.x + (s.width as i32 - physical.width) / 2,
                p.y + (s.height as i32 - physical.height) / 2,
            ));
        }
        let gl = SoftWindow::new(event_loop, attributes, font, false, make)?;
        Ok(Self {
            gl,
            state: SettingsState::default(),
        })
    }

    /// Paints the first frame, then makes the window visible, so it never
    /// flashes empty. The frame is painted directly: Windows doesn't send
    /// paint requests to a hidden window, so waiting for one would wait
    /// forever.
    pub fn show(&mut self, model: &SettingsModel, now: f64) -> Vec<SettingsAction> {
        let actions = self.redraw(model, now);
        self.gl.set_visible(true);
        actions
    }

    /// A frame egui wanted later: asked for if due, else when it will be
    /// (see `SoftWindow::poll_repaint`).
    pub fn poll_repaint(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.gl.poll_repaint(now)
    }

    pub fn id(&self) -> WindowId {
        self.gl.window().id()
    }

    pub fn window(&self) -> &Window {
        self.gl.window()
    }

    /// Brings the window back to the front (opened again from the tray).
    pub fn raise(&self) {
        let window = self.gl.window();
        window.set_minimized(false);
        window.focus_window();
    }

    /// Asks for a frame, e.g. because the model changed.
    pub fn request_redraw(&self) {
        self.gl.window().request_redraw();
    }

    /// Handles a window event; returns what the user did.
    pub fn on_window_event(
        &mut self,
        event: &WindowEvent,
        model: &SettingsModel,
        now: f64,
    ) -> Vec<SettingsAction> {
        match event {
            WindowEvent::CloseRequested => vec![SettingsAction::Close],
            WindowEvent::Resized(size) => {
                self.gl.resize(*size);
                Vec::new()
            }
            WindowEvent::RedrawRequested => self.redraw(model, now),
            _ => {
                if self.gl.on_window_event(event) {
                    self.gl.window().request_redraw();
                }
                Vec::new()
            }
        }
    }

    fn redraw(&mut self, model: &SettingsModel, now: f64) -> Vec<SettingsAction> {
        let mut actions = Vec::new();
        let state = &mut self.state;
        if !self
            .gl
            .frame(|ui| actions = settings_ui(ui, state, model, now), true)
        {
            return actions;
        }
        actions
    }
}
