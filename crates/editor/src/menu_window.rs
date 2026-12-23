//! The tray menu's window: borderless, always on top, created hidden at
//! startup so it opens the moment the tray icon is right-clicked. It hides
//! when an entry is chosen, on Esc, and when it loses focus (a click
//! anywhere else).

use crate::menu_ui::{
    MenuItem, MenuOutcome, MenuState, items, menu_layout, menu_position, menu_ui,
};
use crate::soft_window::{MakeSurface, SoftWindow};
use egui::{pos2, vec2};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowId, WindowLevel};

pub struct MenuWindow {
    gl: SoftWindow,
    state: MenuState,
    items: Vec<MenuItem>,
    visible: bool,
}

impl MenuWindow {
    /// Creates the window, hidden; `font` is the UI font file, if any.
    pub fn new(
        event_loop: &ActiveEventLoop,
        font: Option<&[u8]>,
        make: MakeSurface,
    ) -> Result<Self, String> {
        let items = items(false);
        let size = menu_layout(&items).size;
        let attributes = Window::default_attributes()
            .with_title("printaí")
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(f64::from(size.x), f64::from(size.y)))
            .with_visible(false);
        let gl = SoftWindow::new(event_loop, attributes, font, false, make)?;
        Ok(Self {
            gl,
            state: MenuState::default(),
            items,
            visible: false,
        })
    }

    pub fn id(&self) -> WindowId {
        self.gl.window().id()
    }

    pub fn window(&self) -> &Window {
        self.gl.window()
    }

    /// A frame egui wanted later: asked for if due, else when it will be
    /// (see `SoftWindow::poll_repaint`).
    pub fn poll_repaint(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.gl.poll_repaint(now)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The menu's size in physical pixels at `scale` (pixels per point), with
    /// or without the PrintScreen-conflict entry.
    pub fn size_at(show_fix: bool, scale: f64) -> PhysicalSize<u32> {
        let size = menu_layout(&items(show_fix)).size;
        PhysicalSize::new(
            (f64::from(size.x) * scale).round() as u32,
            (f64::from(size.y) * scale).round() as u32,
        )
    }

    /// Opens the menu by the tray icon on `monitor`: `cursor` is where the
    /// icon was right-clicked and `icon` its rectangle (left, top, right,
    /// bottom), in physical desktop pixels. `show_fix` adds the
    /// PrintScreen-conflict entry.
    pub fn open(
        &mut self,
        cursor: (f64, f64),
        icon: [f64; 4],
        monitor: &MonitorHandle,
        show_fix: bool,
    ) {
        let scale = monitor.scale_factor();
        let size = Self::size_at(show_fix, scale);
        let (p, s) = (monitor.position(), monitor.size());
        let at = menu_position(
            pos2(cursor.0 as f32, cursor.1 as f32),
            egui::Rect::from_min_max(
                pos2(icon[0] as f32, icon[1] as f32),
                pos2(icon[2] as f32, icon[3] as f32),
            ),
            vec2(size.width as f32, size.height as f32),
            egui::Rect::from_min_size(
                pos2(p.x as f32, p.y as f32),
                vec2(s.width as f32, s.height as f32),
            ),
        );
        let position = PhysicalPosition::new(at.x.round() as i32, at.y.round() as i32);
        self.show(position, show_fix, scale);
    }

    /// Shows the menu with its top left at `position` (physical pixels). The
    /// first frame is painted before the window appears, so it never flashes
    /// empty. Taking focus is left to the platform layer.
    fn show(&mut self, position: PhysicalPosition<i32>, show_fix: bool, scale: f64) {
        self.items = items(show_fix);
        self.state.reset();
        let window = self.gl.window();
        window.set_outer_position(position);
        let size = Self::size_at(show_fix, scale);
        if let Some(applied) = window.request_inner_size(size) {
            self.gl.resize(applied);
        }
        self.visible = true;
        self.redraw();
        self.gl.set_visible(true);
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.gl.set_visible(false);
            self.visible = false;
        }
    }

    /// Handles a window event; returns what the user chose. Losing focus
    /// closes the menu.
    pub fn on_window_event(&mut self, event: &WindowEvent) -> Option<MenuOutcome> {
        match event {
            WindowEvent::Focused(false) | WindowEvent::CloseRequested => {
                self.hide();
                None
            }
            WindowEvent::Resized(size) => {
                self.gl.resize(*size);
                None
            }
            WindowEvent::ScaleFactorChanged {
                scale_factor,
                inner_size_writer,
            } => {
                // Moved to a monitor with another scale: keep the size in
                // points rather than Windows' guess in pixels.
                let size =
                    Self::size_at(self.items.contains(&MenuItem::FixConflict), *scale_factor);
                let mut writer = inner_size_writer.clone();
                if let Err(e) = writer.request_inner_size(size) {
                    log::warn!("sizing the tray menu on DPI change: {e}");
                }
                self.gl.on_window_event(event);
                None
            }
            WindowEvent::RedrawRequested if self.visible => self.redraw(),
            _ => {
                if self.visible && self.gl.on_window_event(event) {
                    self.gl.window().request_redraw();
                }
                None
            }
        }
    }

    fn redraw(&mut self) -> Option<MenuOutcome> {
        let mut outcome = None;
        let (state, items) = (&mut self.state, &self.items);
        if !self
            .gl
            .frame(|ui| outcome = menu_ui(ui, state, items), true)
        {
            return None;
        }
        outcome
    }
}
