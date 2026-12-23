//! Runs egui frames headless and paints them with the app's own CPU
//! renderer (`printai_editor::soft`), so the pictures are the app's pixels.

use egui::RawInput;
use printai_editor::soft::{SoftRenderer, Target};

/// An egui context that renders into images.
pub struct Renderer {
    pub ctx: egui::Context,
    soft: SoftRenderer,
    pixels_per_point: f32,
    /// The screen, in points.
    pub screen: egui::Rect,
    pub time: f64,
}

impl Renderer {
    pub fn new(size: egui::Vec2, pixels_per_point: f32, ui_font: Option<&[u8]>) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(printai_editor::fonts::font_definitions(ui_font));
        ctx.set_pixels_per_point(pixels_per_point);
        Self {
            ctx,
            soft: SoftRenderer::default(),
            pixels_per_point,
            screen: egui::Rect::from_min_size(egui::Pos2::ZERO, size),
            time: 1.0,
        }
    }

    /// Runs one frame `dt` seconds after the last; returns its output with
    /// the texture changes already applied.
    pub fn frame(
        &mut self,
        dt: f64,
        events: Vec<egui::Event>,
        mut ui: impl FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        self.time += dt;
        let mut input = RawInput {
            screen_rect: Some(self.screen),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.pixels_per_point);
        let mut output = self.ctx.run_ui(input, |egui_ui| ui(egui_ui));
        self.soft.set_textures(&output.textures_delta);
        self.soft.free_textures(&output.textures_delta);
        output.textures_delta.clear();
        output
    }

    /// Paints `output` into a new image of the screen, in physical pixels.
    pub fn paint(&mut self, output: egui::FullOutput) -> Canvas {
        let ppp = self.pixels_per_point;
        let size = self.screen.size() * ppp;
        let (w, h) = (size.x.round() as u32, size.y.round() as u32);
        let mut pixels = vec![0u32; (w * h) as usize];
        let primitives = self.ctx.tessellate(output.shapes, ppp);
        self.soft.paint(
            Target {
                pixels: &mut pixels,
                width: w,
                height: h,
                fresh: true,
            },
            &primitives,
            ppp,
        );
        Canvas::from_bgra(w as usize, h as usize, &pixels)
    }
}

/// Premultiplied RGBA, 0..=1, in the same (gamma) space egui blends in.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.0; 4]; width * height],
        }
    }

    /// From premultiplied BGRA pixels, as the renderer draws them.
    fn from_bgra(width: usize, height: usize, pixels: &[u32]) -> Self {
        let pixels = pixels
            .iter()
            .map(|p| {
                let [b, g, r, a] = p.to_le_bytes();
                [r, g, b, a].map(|c| f32::from(c) / 255.0)
            })
            .collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Fills everything outside a rectangle with corners rounded by
    /// `radius` pixels with transparency, like a Windows 11 window.
    pub fn round_corners(&mut self, radius: f32) {
        for y in 0..self.height {
            for x in 0..self.width {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let cx = px.clamp(radius, self.width as f32 - radius);
                let cy = py.clamp(radius, self.height as f32 - radius);
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                let cover = (radius - d + 0.5).clamp(0.0, 1.0);
                if cover < 1.0 {
                    for ch in &mut self.pixels[y * self.width + x] {
                        *ch *= cover;
                    }
                }
            }
        }
    }

    /// The pixels in `[x, y, w, h]`, as a new canvas.
    pub fn crop(&self, [x, y, w, h]: [usize; 4]) -> Canvas {
        let mut out = Canvas::new(w, h);
        for row in 0..h {
            for col in 0..w {
                if let Some(p) = self.pixels.get((y + row) * self.width + x + col) {
                    out.pixels[row * w + col] = *p;
                }
            }
        }
        out
    }

    /// Straight-alpha RGBA bytes, row by row.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for p in &self.pixels {
            let a = p[3].clamp(0.0, 1.0);
            for channel in &p[..3] {
                let straight = if a > 0.0 { channel / a } else { 0.0 };
                out.push((straight.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            out.push((a * 255.0).round() as u8);
        }
        out
    }

    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        image::RgbaImage::from_raw(self.width as u32, self.height as u32, self.to_rgba())
            .ok_or("bad image size")?
            .save(path)
            .map_err(|e| format!("writing {}: {e}", path.display()))
    }
}
