//! A small CPU stand-in for egui's OpenGL painter: runs egui frames and
//! fills the triangles it tessellates, with its textures, into an image.
//! egui feathers its own edges, so plain coverage at pixel centers looks
//! like the real thing.

use egui::epaint::{ClippedPrimitive, Primitive};
use egui::{Color32, ImageData, RawInput, TextureId, TextureOptions, TexturesDelta};
use std::collections::HashMap;

/// One texture as egui last set it.
struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
    options: TextureOptions,
}

/// An egui context that renders into images.
pub struct Renderer {
    pub ctx: egui::Context,
    textures: HashMap<TextureId, Texture>,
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
            textures: HashMap::new(),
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
        let output = self.ctx.run_ui(input, |egui_ui| ui(egui_ui));
        self.apply(&output.textures_delta);
        output
    }

    fn apply(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for change in changes {
                let ImageData::Color(image) = &change.image;
                let size = image.resolution();
                match change.pos {
                    None => {
                        self.textures.insert(
                            *id,
                            Texture {
                                size,
                                pixels: image.pixels().to_vec(),
                                options: change.options,
                            },
                        );
                    }
                    Some([x0, y0]) => {
                        let Some(texture) = self.textures.get_mut(id) else {
                            continue;
                        };
                        for y in 0..size[1] {
                            for x in 0..size[0] {
                                let at = (y0 + y) * texture.size[0] + x0 + x;
                                if let Some(p) = texture.pixels.get_mut(at) {
                                    *p = image.pixels()[y * size[0] + x];
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Paints `output` into a new image of the screen, in physical pixels.
    pub fn paint(&self, output: egui::FullOutput) -> Canvas {
        let ppp = self.pixels_per_point;
        let size = self.screen.size() * ppp;
        let mut canvas = Canvas::new(size.x.round() as usize, size.y.round() as usize);
        let primitives = self.ctx.tessellate(output.shapes, ppp);
        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            let Primitive::Mesh(mesh) = primitive else {
                continue;
            };
            let texture = self.textures.get(&mesh.texture_id);
            let clip = [
                (clip_rect.min.x * ppp).floor().max(0.0) as usize,
                (clip_rect.min.y * ppp).floor().max(0.0) as usize,
                ((clip_rect.max.x * ppp).ceil().max(0.0) as usize).min(canvas.width),
                ((clip_rect.max.y * ppp).ceil().max(0.0) as usize).min(canvas.height),
            ];
            for tri in mesh.indices.as_chunks::<3>().0 {
                let v = tri.map(|i| mesh.vertices[i as usize]);
                canvas.triangle(&v, ppp, clip, texture);
            }
        }
        canvas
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

    fn triangle(
        &mut self,
        v: &[egui::epaint::Vertex; 3],
        ppp: f32,
        [x0, y0, x1, y1]: [usize; 4],
        texture: Option<&Texture>,
    ) {
        let p = v.map(|v| (v.pos.x * ppp, v.pos.y * ppp));
        let area = edge(p[0], p[1], p[2]);
        if area.abs() < f32::EPSILON {
            return;
        }
        // Wind every triangle the same way, so the top-left rule holds.
        let (p, v) = if area < 0.0 {
            ([p[0], p[2], p[1]], [v[0], v[2], v[1]])
        } else {
            (p, *v)
        };
        let area = area.abs();
        let min_x = p
            .iter()
            .map(|q| q.0)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let min_y = p
            .iter()
            .map(|q| q.1)
            .fold(f32::MAX, f32::min)
            .floor()
            .max(0.0) as usize;
        let max_x =
            (p.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as usize).min(self.width);
        let max_y =
            (p.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as usize).min(self.height);
        let edges = [(1, 2), (2, 0), (0, 1)];
        for y in min_y.max(y0)..max_y.min(y1) {
            for x in min_x.max(x0)..max_x.min(x1) {
                let c = (x as f32 + 0.5, y as f32 + 0.5);
                let mut w = [0.0; 3];
                let mut inside = true;
                for (i, (a, b)) in edges.iter().enumerate() {
                    let e = edge(p[*a], p[*b], c);
                    // Pixels exactly on an edge belong to one triangle only.
                    if e < 0.0 || (e == 0.0 && !top_left(p[*a], p[*b])) {
                        inside = false;
                        break;
                    }
                    w[i] = e / area;
                }
                if !inside {
                    continue;
                }
                let mut src = [0.0f32; 4];
                for (k, vert) in v.iter().enumerate() {
                    let rgba = vert.color.to_array();
                    for ch in 0..4 {
                        src[ch] += w[k] * f32::from(rgba[ch]) / 255.0;
                    }
                }
                if let Some(texture) = texture {
                    let u = w[0] * v[0].uv.x + w[1] * v[1].uv.x + w[2] * v[2].uv.x;
                    let t = w[0] * v[0].uv.y + w[1] * v[1].uv.y + w[2] * v[2].uv.y;
                    let texel = texture.sample(u, t);
                    for ch in 0..4 {
                        src[ch] *= texel[ch];
                    }
                }
                let dst = &mut self.pixels[y * self.width + x];
                let keep = 1.0 - src[3];
                for ch in 0..4 {
                    dst[ch] = src[ch] + dst[ch] * keep;
                }
            }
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

fn edge(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// The top-left fill rule, for counter-clockwise triangles in y-down space.
fn top_left(a: (f32, f32), b: (f32, f32)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    (dy == 0.0 && dx < 0.0) || dy > 0.0
}

impl Texture {
    /// The texel at normalized `(u, v)`: nearest or bilinear, as the
    /// texture asks for when magnified.
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let [w, h] = self.size;
        let at = |x: usize, y: usize| {
            let c = self.pixels[y.min(h - 1) * w + x.min(w - 1)].to_array();
            c.map(|ch| f32::from(ch) / 255.0)
        };
        let (fx, fy) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        if self.options.magnification == egui::TextureFilter::Nearest {
            return at(
                (fx + 0.5).floor().max(0.0) as usize,
                (fy + 0.5).floor().max(0.0) as usize,
            );
        }
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let clampi = |i: f32, n: usize| i.clamp(0.0, (n - 1) as f32) as usize;
        let (xa, xb) = (clampi(x0, w), clampi(x0 + 1.0, w));
        let (ya, yb) = (clampi(y0, h), clampi(y0 + 1.0, h));
        let (a, b, c, d) = (at(xa, ya), at(xb, ya), at(xa, yb), at(xb, yb));
        let mut out = [0.0; 4];
        for ch in 0..4 {
            let top = a[ch] + (b[ch] - a[ch]) * tx;
            let bottom = c[ch] + (d[ch] - c[ch]) * tx;
            out[ch] = top + (bottom - top) * ty;
        }
        out
    }
}
