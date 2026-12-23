//! Draws egui's output on the CPU, into a 32-bit premultiplied BGRA buffer
//! (what a Windows DIB holds), instead of with OpenGL: no graphics driver in
//! the process, so nothing it keeps for good, and it works without a GPU.
//!
//! The screen is cut into tiles, and a tile is drawn again only when what
//! covers it changed. What changed is judged per tile: a rectangle that
//! covers a whole tile counts only by its color and texture mapping, not
//! by its corners, so moving the edge of a big dimmed band leaves the
//! tiles deep inside it alone. Axis-aligned rectangles (most of egui's
//! output: panels, images, glyphs) are filled row by row; the rest goes
//! through a triangle rasterizer that samples at pixel centers, which is
//! all egui needs since it feathers its own edges.

use egui::epaint::{ClippedPrimitive, Primitive, Vertex};
use egui::{ImageData, TextureFilter, TextureId, TexturesDelta};
use std::collections::HashMap;

/// Tile side, in pixels.
pub const TILE: u32 = 64;

/// A frame's pixels: `width * height` premultiplied BGRA values (blue in the
/// lowest byte), kept between frames. `fresh`: its old contents mean
/// nothing (new or resized), so every tile is drawn.
pub struct Target<'a> {
    pub pixels: &'a mut [u32],
    pub width: u32,
    pub height: u32,
    pub fresh: bool,
}

/// A rectangle of pixels, `[x0, y0, x1, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dirty {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

struct Texture {
    width: usize,
    height: usize,
    /// Premultiplied BGRA, like the target.
    pixels: Vec<u32>,
    smooth: bool,
    /// Every pixel fully opaque: drawn untinted it is a plain copy.
    opaque: bool,
    /// Bumped on every change, so tiles showing it are drawn again.
    generation: u64,
}

/// Turns egui's output into pixels, remembering what each tile showed.
#[derive(Default)]
pub struct SoftRenderer {
    textures: HashMap<TextureId, Texture>,
    /// What each tile showed last time, and the frame size it was for.
    tiles: Vec<u64>,
    size: (u32, u32),
    generations: u64,
    /// The last id handed out by `set_image`.
    images: u64,
}

impl SoftRenderer {
    /// Takes in new and changed textures; call before `paint`.
    pub fn set_textures(&mut self, delta: &TexturesDelta) {
        for (id, changes) in &delta.set {
            for change in changes {
                self.set_texture(*id, change);
            }
        }
    }

    fn set_texture(&mut self, id: TextureId, change: &egui::epaint::ImageDelta) {
        let ImageData::Color(image) = &change.image;
        let [w, h] = image.resolution();
        let pixels: Vec<u32> = image.pixels().iter().map(|c| pack(c.to_array())).collect();
        let smooth = change.options.magnification == TextureFilter::Linear
            || change.options.minification == TextureFilter::Linear;
        self.generations += 1;
        let generation = self.generations;
        match change.pos {
            None => {
                let opaque = pixels.iter().all(|p| p >> 24 == 0xFF);
                self.textures.insert(
                    id,
                    Texture {
                        width: w,
                        height: h,
                        pixels,
                        smooth,
                        opaque,
                        generation,
                    },
                );
            }
            Some([x0, y0]) => {
                let Some(texture) = self.textures.get_mut(&id) else {
                    return;
                };
                for y in 0..h.min(texture.height.saturating_sub(y0)) {
                    let row = (y0 + y) * texture.width + x0;
                    let n = w.min(texture.width.saturating_sub(x0));
                    texture.pixels[row..row + n].copy_from_slice(&pixels[y * w..y * w + n]);
                }
                texture.opaque = texture.opaque && pixels.iter().all(|p| p >> 24 == 0xFF);
                texture.generation = generation;
            }
        }
    }

    /// Takes `image` (opaque or not, straight RGBA) as a texture egui can
    /// draw by the returned id, with no copy in egui's format on the way.
    /// `smooth`: filtered when scaled. Let it go with `free_image`.
    pub fn set_image(&mut self, image: &image::RgbaImage, smooth: bool) -> TextureId {
        let pixels: Vec<u32> = image
            .pixels()
            .map(|p| {
                let [r, g, b, a] = p.0;
                let a32 = u32::from(a);
                pack([
                    mul255(u32::from(r), a32) as u8,
                    mul255(u32::from(g), a32) as u8,
                    mul255(u32::from(b), a32) as u8,
                    a,
                ])
            })
            .collect();
        self.images += 1;
        self.generations += 1;
        let id = TextureId::User(self.images);
        let opaque = pixels.iter().all(|p| p >> 24 == 0xFF);
        self.textures.insert(
            id,
            Texture {
                width: image.width() as usize,
                height: image.height() as usize,
                pixels,
                smooth,
                opaque,
                generation: self.generations,
            },
        );
        id
    }

    /// Lets go of an image from `set_image`.
    pub fn free_image(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    /// Lets go of textures egui is done with; call after `paint`.
    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    /// Forgets the tiles, so the next frame is drawn whole.
    pub fn invalidate(&mut self) {
        self.tiles.clear();
    }

    /// Draws `primitives` (from egui's tessellator, at `ppp` pixels per
    /// point) into `target`, cleared to transparent, redrawing only tiles
    /// whose content changed. Returns the part of the frame that changed.
    pub fn paint(
        &mut self,
        target: Target<'_>,
        primitives: &[ClippedPrimitive],
        ppp: f32,
    ) -> Option<Dirty> {
        let (width, height) = (target.width, target.height);
        if width == 0 || height == 0 || target.pixels.len() < (width * height) as usize {
            return None;
        }
        let items = items(primitives, ppp, width, height);
        let tiles_x = width.div_ceil(TILE);
        let tiles_y = height.div_ceil(TILE);
        let count = (tiles_x * tiles_y) as usize;
        let mut bins: Vec<Vec<u32>> = vec![Vec::new(); count];
        for (i, item) in items.iter().enumerate() {
            let b = item.bounds;
            for ty in b.y0 / TILE as i32..(b.y1 - 1) / TILE as i32 + 1 {
                for tx in b.x0 / TILE as i32..(b.x1 - 1) / TILE as i32 + 1 {
                    bins[(ty as u32 * tiles_x + tx as u32) as usize].push(i as u32);
                }
            }
        }
        let fresh = target.fresh || self.size != (width, height) || self.tiles.len() != count;
        if fresh {
            self.tiles = vec![0; count];
            self.size = (width, height);
        }
        let mut dirty_tiles = vec![false; count];
        let mut dirty: Option<Dirty> = None;
        for t in 0..count {
            let (tx, ty) = (t as u32 % tiles_x, t as u32 / tiles_x);
            let tile = tile_rect(tx, ty, width, height);
            let signature = bins[t].iter().fold(0x9E37_79B9_7F4A_7C15_u64, |h, &i| {
                mix(h, items[i as usize].signature_in(tile, &self.textures))
            });
            if fresh || self.tiles[t] != signature {
                self.tiles[t] = signature;
                dirty_tiles[t] = true;
                let d = Dirty {
                    x0: tile.x0 as u32,
                    y0: tile.y0 as u32,
                    x1: tile.x1 as u32,
                    y1: tile.y1 as u32,
                };
                dirty = Some(match dirty {
                    None => d,
                    Some(o) => Dirty {
                        x0: o.x0.min(d.x0),
                        y0: o.y0.min(d.y0),
                        x1: o.x1.max(d.x1),
                        y1: o.y1.max(d.y1),
                    },
                });
            }
        }
        let dirty_count = dirty_tiles.iter().filter(|d| **d).count();
        if dirty_count == 0 {
            return None;
        }

        // Rows of tiles go to threads when there is enough to share.
        let row_len = (width * TILE) as usize;
        let textures = &self.textures;
        let draw_row = |ty: u32, rows: &mut [u32]| {
            for tx in 0..tiles_x {
                let t = (ty * tiles_x + tx) as usize;
                if !dirty_tiles[t] {
                    continue;
                }
                let tile = tile_rect(tx, ty, width, height);
                let mut canvas = Canvas {
                    pixels: rows,
                    width: width as usize,
                    top: ty as i32 * TILE as i32,
                };
                canvas.clear(tile);
                for &i in &bins[t] {
                    items[i as usize].draw(&mut canvas, tile, textures);
                }
            }
        };
        let pixels = &mut target.pixels[..(width * height) as usize];
        let workers = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(tiles_y as usize);
        if dirty_count * (TILE * TILE) as usize >= 512 * 1024 && workers > 1 {
            let mut rows: Vec<(u32, &mut [u32])> = pixels
                .chunks_mut(row_len)
                .enumerate()
                .map(|(i, r)| (i as u32, r))
                .collect();
            let per = rows.len().div_ceil(workers);
            std::thread::scope(|scope| {
                while !rows.is_empty() {
                    let take = per.min(rows.len());
                    let mine: Vec<(u32, &mut [u32])> = rows.drain(..take).collect();
                    let draw_row = &draw_row;
                    scope.spawn(move || {
                        for (ty, r) in mine {
                            draw_row(ty, r);
                        }
                    });
                }
            });
        } else {
            for (ty, r) in pixels.chunks_mut(row_len).enumerate() {
                draw_row(ty as u32, r);
            }
        }
        dirty
    }
}

/// Packs premultiplied RGBA into BGRA (blue lowest).
fn pack([r, g, b, a]: [u8; 4]) -> u32 {
    u32::from_le_bytes([b, g, r, a])
}

fn unpack(p: u32) -> [u32; 4] {
    let [b, g, r, a] = p.to_le_bytes();
    [u32::from(r), u32::from(g), u32::from(b), u32::from(a)]
}

/// `x * y / 255`, rounded, for bytes.
fn mul255(x: u32, y: u32) -> u32 {
    let t = x * y + 128;
    (t + (t >> 8)) >> 8
}

/// Premultiplied `src` over `dst`.
fn over(src: u32, dst: u32) -> u32 {
    let sa = src >> 24;
    if sa == 0xFF {
        return src;
    }
    if src == 0 {
        return dst;
    }
    let inv = 255 - sa;
    let rb = (dst & 0x00FF_00FF) * inv + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF;
    let ag = ((dst >> 8) & 0x00FF_00FF) * inv + 0x0080_0080;
    let ag = (ag + ((ag >> 8) & 0x00FF_00FF)) & 0xFF00_FF00;
    let d = rb | ag;
    // Per channel, src + dst * (1 - sa); premultiplied, so it never overflows.
    let sum_rb = (src & 0x00FF_00FF) + (d & 0x00FF_00FF);
    let sum_ag = ((src >> 8) & 0x00FF_00FF) + ((d >> 8) & 0x00FF_00FF);
    (sum_rb.min(0x00FF_00FF) & 0x00FF_00FF) | ((sum_ag.min(0x00FF_00FF) & 0x00FF_00FF) << 8)
}

/// `color` (premultiplied RGBA) times `texel`.
fn tint(color: [u32; 4], texel: u32) -> u32 {
    let [r, g, b, a] = unpack(texel);
    pack([
        mul255(color[0], r) as u8,
        mul255(color[1], g) as u8,
        mul255(color[2], b) as u8,
        mul255(color[3], a) as u8,
    ])
}

fn mix(h: u64, v: u64) -> u64 {
    let x = (h ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^ (x >> 29)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IRect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl IRect {
    fn intersect(self, o: IRect) -> IRect {
        IRect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        }
    }

    fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    fn contains(self, o: IRect) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }
}

fn tile_rect(tx: u32, ty: u32, width: u32, height: u32) -> IRect {
    IRect {
        x0: (tx * TILE) as i32,
        y0: (ty * TILE) as i32,
        x1: ((tx + 1) * TILE).min(width) as i32,
        y1: ((ty + 1) * TILE).min(height) as i32,
    }
}

/// A texture mapped onto an axis-aligned rectangle: texel coordinates at
/// the center of the rectangle's first pixel, and per pixel.
#[derive(Debug, Clone, Copy)]
struct Mapping {
    id: TextureId,
    u0: f32,
    du: f32,
    v0: f32,
    dv: f32,
}

#[derive(Debug, Clone)]
enum Shape {
    /// Pixels `area` (whose centers lie in the rectangle), one color,
    /// maybe a texture.
    Rect {
        area: IRect,
        color: [u32; 4],
        texture: Option<Mapping>,
    },
    /// In pixel coordinates.
    Triangle {
        v: [Vertex; 3],
        texture: Option<TextureId>,
    },
}

#[derive(Debug, Clone)]
struct Item {
    shape: Shape,
    /// Where it can draw: its shape's box within the clip and the frame.
    bounds: IRect,
    /// Its whole geometry, colors and texture, hashed.
    hash: u64,
}

impl Item {
    /// What this item puts on `tile`, as a number: covering the tile whole,
    /// a rectangle is only its color and mapping there.
    fn signature_in(&self, tile: IRect, textures: &HashMap<TextureId, Texture>) -> u64 {
        let generation = |id: &TextureId| textures.get(id).map_or(0, |t| t.generation);
        match &self.shape {
            Shape::Rect {
                area,
                color,
                texture,
            } if self.bounds.contains(tile) => {
                let mut h = mix(
                    1,
                    u64::from(color[0] | color[1] << 8 | color[2] << 16 | color[3] << 24),
                );
                if let Some(m) = texture {
                    let u = m.u0 + (tile.x0 - area.x0) as f32 * m.du;
                    let v = m.v0 + (tile.y0 - area.y0) as f32 * m.dv;
                    h = mix(h, texture_key(m.id));
                    h = mix(h, generation(&m.id));
                    for f in [u, m.du, v, m.dv] {
                        h = mix(h, u64::from(f.to_bits()));
                    }
                }
                h
            }
            Shape::Rect {
                texture: Some(m), ..
            } => mix(self.hash, generation(&m.id)),
            Shape::Triangle {
                texture: Some(id), ..
            } => mix(self.hash, generation(id)),
            _ => self.hash,
        }
    }

    fn draw(&self, canvas: &mut Canvas<'_>, tile: IRect, textures: &HashMap<TextureId, Texture>) {
        let area = self.bounds.intersect(tile);
        if area.is_empty() {
            return;
        }
        match &self.shape {
            Shape::Rect {
                area: full,
                color,
                texture,
            } => match texture.and_then(|m| textures.get(&m.id).map(|t| (m, t))) {
                None => canvas.fill(area, pack_color(*color)),
                Some((m, t)) => canvas.blit(area, *full, *color, m, t),
            },
            Shape::Triangle { v, texture } => {
                let texture = texture.and_then(|id| textures.get(&id));
                canvas.triangle(v, area, texture);
            }
        }
    }
}

fn pack_color(c: [u32; 4]) -> u32 {
    pack([c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8])
}

fn texture_key(id: TextureId) -> u64 {
    match id {
        TextureId::Managed(n) => n << 1,
        TextureId::User(n) => n << 1 | 1,
    }
}

fn color_of(v: &Vertex) -> [u32; 4] {
    let [r, g, b, a] = v.color.to_array();
    [u32::from(r), u32::from(g), u32::from(b), u32::from(a)]
}

/// egui's output as rectangles and triangles, in pixels.
fn items(primitives: &[ClippedPrimitive], ppp: f32, width: u32, height: u32) -> Vec<Item> {
    let frame = IRect {
        x0: 0,
        y0: 0,
        x1: width as i32,
        y1: height as i32,
    };
    let mut out = Vec::new();
    for ClippedPrimitive {
        clip_rect,
        primitive,
    } in primitives
    {
        let Primitive::Mesh(mesh) = primitive else {
            continue;
        };
        let clip = IRect {
            x0: (clip_rect.min.x * ppp).round() as i32,
            y0: (clip_rect.min.y * ppp).round() as i32,
            x1: (clip_rect.max.x * ppp).round() as i32,
            y1: (clip_rect.max.y * ppp).round() as i32,
        }
        .intersect(frame);
        if clip.is_empty() {
            continue;
        }
        let px = |v: &Vertex| Vertex {
            pos: egui::pos2(v.pos.x * ppp, v.pos.y * ppp),
            ..*v
        };
        // The white texel egui samples for untextured shapes.
        let plain =
            |v: &Vertex| mesh.texture_id == TextureId::default() && v.uv == egui::epaint::WHITE_UV;
        let triangles = mesh.indices.as_chunks::<3>().0;
        let mut i = 0;
        while i < triangles.len() {
            let a = triangles[i].map(|k| px(&mesh.vertices[k as usize]));
            if let Some(b) = triangles
                .get(i + 1)
                .map(|t| t.map(|k| px(&mesh.vertices[k as usize])))
                && let Some(rect) = as_rect(&a, &b)
            {
                let corners = [a[0], a[1], a[2], b[0], b[1], b[2]];
                let untextured = corners.iter().all(plain);
                push_rect(&mut out, rect, &a[0], untextured, mesh.texture_id, clip);
                i += 2;
                continue;
            }
            let untextured = a.iter().all(plain);
            push_triangle(&mut out, a, (!untextured).then_some(mesh.texture_id), clip);
            i += 1;
        }
    }
    out
}

/// The axis-aligned rectangle two triangles make together, with one
/// color all over and a texture mapping that follows the axes; `None` when
/// they don't.
fn as_rect(a: &[Vertex; 3], b: &[Vertex; 3]) -> Option<([Vertex; 4], f32, f32, f32, f32)> {
    let all = [a[0], a[1], a[2], b[0], b[1], b[2]];
    let color = all[0].color;
    if all.iter().any(|v| v.color != color) {
        return None;
    }
    let mut corners: Vec<Vertex> = Vec::with_capacity(4);
    for v in all {
        if !corners.iter().any(|c| c.pos == v.pos) {
            corners.push(v);
        }
    }
    if corners.len() != 4 {
        return None;
    }
    let (mut xs, mut ys) = (Vec::with_capacity(2), Vec::with_capacity(2));
    for c in &corners {
        if !xs.contains(&c.pos.x) {
            xs.push(c.pos.x);
        }
        if !ys.contains(&c.pos.y) {
            ys.push(c.pos.y);
        }
    }
    if xs.len() != 2 || ys.len() != 2 {
        return None;
    }
    // The shared edge must be a diagonal, so the two halves don't overlap.
    let shared: Vec<_> = a
        .iter()
        .filter(|v| b.iter().any(|w| w.pos == v.pos))
        .collect();
    if shared.len() != 2 || shared[0].pos.x == shared[1].pos.x || shared[0].pos.y == shared[1].pos.y
    {
        return None;
    }
    let (x0, x1) = (xs[0].min(xs[1]), xs[0].max(xs[1]));
    let (y0, y1) = (ys[0].min(ys[1]), ys[0].max(ys[1]));
    // u follows x alone and v follows y alone.
    let uv_at = |x: f32, y: f32| {
        corners
            .iter()
            .find(|c| c.pos.x == x && c.pos.y == y)
            .map(|c| c.uv)
    };
    let (tl, tr, bl, br) = (
        uv_at(x0, y0)?,
        uv_at(x1, y0)?,
        uv_at(x0, y1)?,
        uv_at(x1, y1)?,
    );
    if tl.x != bl.x || tr.x != br.x || tl.y != tr.y || bl.y != br.y {
        return None;
    }
    let mut first = corners[0];
    first.uv = tl;
    first.pos = egui::pos2(x0, y0);
    let mut last = corners[0];
    last.uv = br;
    last.pos = egui::pos2(x1, y1);
    Some(([first, last, first, last], x0, y0, x1, y1))
}

fn push_rect(
    out: &mut Vec<Item>,
    (corners, x0, y0, x1, y1): ([Vertex; 4], f32, f32, f32, f32),
    sample: &Vertex,
    untextured: bool,
    texture: TextureId,
    clip: IRect,
) {
    // The pixels whose centers lie inside.
    let area = IRect {
        x0: (x0 - 0.5).ceil() as i32,
        y0: (y0 - 0.5).ceil() as i32,
        x1: (x1 - 0.5).ceil() as i32,
        y1: (y1 - 0.5).ceil() as i32,
    };
    let bounds = area.intersect(clip);
    if bounds.is_empty() {
        return;
    }
    let color = color_of(sample);
    if color[3] == 0 && color[0] == 0 && color[1] == 0 && color[2] == 0 {
        return;
    }
    let (tl, br) = (corners[0].uv, corners[1].uv);
    let mapping = (!untextured).then(|| Mapping {
        id: texture,
        // Texture coordinates (0..1) at the first pixel's center and per
        // pixel; turned into texels when drawn.
        u0: tl.x + (area.x0 as f32 + 0.5 - x0) / (x1 - x0) * (br.x - tl.x),
        du: (br.x - tl.x) / (x1 - x0),
        v0: tl.y + (area.y0 as f32 + 0.5 - y0) / (y1 - y0) * (br.y - tl.y),
        dv: (br.y - tl.y) / (y1 - y0),
    });
    let mut hash = mix(
        2,
        u64::from(color[0] | color[1] << 8 | color[2] << 16 | color[3] << 24),
    );
    for v in [
        area.x0, area.y0, area.x1, area.y1, clip.x0, clip.y0, clip.x1, clip.y1,
    ] {
        hash = mix(hash, v as u32 as u64);
    }
    if let Some(m) = &mapping {
        hash = mix(hash, texture_key(m.id));
        for f in [m.u0, m.du, m.v0, m.dv] {
            hash = mix(hash, u64::from(f.to_bits()));
        }
    }
    out.push(Item {
        shape: Shape::Rect {
            area,
            color,
            texture: mapping,
        },
        bounds,
        hash,
    });
}

fn push_triangle(out: &mut Vec<Item>, v: [Vertex; 3], texture: Option<TextureId>, clip: IRect) {
    if v.iter()
        .all(|v| v.color.a() == 0 && v.color.r() == 0 && v.color.g() == 0 && v.color.b() == 0)
    {
        return;
    }
    let min_x = v.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
    let max_x = v.iter().map(|v| v.pos.x).fold(f32::NEG_INFINITY, f32::max);
    let min_y = v.iter().map(|v| v.pos.y).fold(f32::INFINITY, f32::min);
    let max_y = v.iter().map(|v| v.pos.y).fold(f32::NEG_INFINITY, f32::max);
    if !(min_x.is_finite() && max_x.is_finite() && min_y.is_finite() && max_y.is_finite()) {
        return;
    }
    let bounds = IRect {
        x0: (min_x - 0.5).ceil() as i32,
        y0: (min_y - 0.5).ceil() as i32,
        x1: (max_x - 0.5).ceil() as i32 + 1,
        y1: (max_y - 0.5).ceil() as i32 + 1,
    }
    .intersect(clip);
    if bounds.is_empty() {
        return;
    }
    let mut hash = mix(3, texture.map_or(0, texture_key));
    for p in &v {
        for f in [p.pos.x, p.pos.y, p.uv.x, p.uv.y] {
            hash = mix(hash, u64::from(f.to_bits()));
        }
        hash = mix(hash, u64::from(u32::from_le_bytes(p.color.to_array())));
    }
    for c in [clip.x0, clip.y0, clip.x1, clip.y1] {
        hash = mix(hash, c as u32 as u64);
    }
    out.push(Item {
        shape: Shape::Triangle { v, texture },
        bounds,
        hash,
    });
}

/// One row of tiles of the frame.
struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: usize,
    /// The frame's y of the first row here.
    top: i32,
}

impl Canvas<'_> {
    fn row(&mut self, y: i32) -> &mut [u32] {
        let start = (y - self.top) as usize * self.width;
        &mut self.pixels[start..start + self.width]
    }

    fn clear(&mut self, area: IRect) {
        for y in area.y0..area.y1 {
            self.row(y)[area.x0 as usize..area.x1 as usize].fill(0);
        }
    }

    fn fill(&mut self, area: IRect, color: u32) {
        let opaque = color >> 24 == 0xFF;
        for y in area.y0..area.y1 {
            let row = &mut self.row(y)[area.x0 as usize..area.x1 as usize];
            if opaque {
                row.fill(color);
            } else {
                for p in row {
                    *p = over(color, *p);
                }
            }
        }
    }

    fn blit(&mut self, area: IRect, full: IRect, color: [u32; 4], m: Mapping, t: &Texture) {
        let (tw, th) = (t.width as f32, t.height as f32);
        let (du, dv) = (m.du * tw, m.dv * th);
        let u_at = |x: i32| (m.u0 + (x - full.x0) as f32 * m.du) * tw;
        let v_at = |y: i32| (m.v0 + (y - full.y0) as f32 * m.dv) * th;
        let white = color == [255, 255, 255, 255];
        let one_to_one = (du - 1.0).abs() < 1e-3 && (dv - 1.0).abs() < 1e-3;
        if one_to_one || !t.smooth {
            // Nearest texel: whole texels at 1:1, so rows copy straight over.
            let first_u = u_at(area.x0).floor() as i64;
            for y in area.y0..area.y1 {
                let ty = (v_at(y).floor() as i64).clamp(0, t.height as i64 - 1) as usize;
                let src_row = &t.pixels[ty * t.width..(ty + 1) * t.width];
                let row = &mut self.row(y)[area.x0 as usize..area.x1 as usize];
                if one_to_one
                    && white
                    && t.opaque
                    && first_u >= 0
                    && first_u as usize + row.len() <= t.width
                {
                    let start = first_u as usize;
                    row.copy_from_slice(&src_row[start..start + row.len()]);
                    continue;
                }
                for (i, p) in row.iter_mut().enumerate() {
                    let tx = if one_to_one {
                        (first_u + i as i64).clamp(0, t.width as i64 - 1) as usize
                    } else {
                        (u_at(area.x0 + i as i32).floor() as i64).clamp(0, t.width as i64 - 1)
                            as usize
                    };
                    let texel = src_row[tx];
                    let src = if white { texel } else { tint(color, texel) };
                    *p = over(src, *p);
                }
            }
        } else {
            for y in area.y0..area.y1 {
                let v = v_at(y);
                let row = &mut self.row(y)[area.x0 as usize..area.x1 as usize];
                for (i, p) in row.iter_mut().enumerate() {
                    let texel = bilinear(t, u_at(area.x0 + i as i32), v);
                    let src = if white { texel } else { tint(color, texel) };
                    *p = over(src, *p);
                }
            }
        }
    }

    /// Fills the pixels of `area` whose centers fall inside the triangle
    /// (top-left rule on shared edges, so neighbors never double up).
    fn triangle(&mut self, v: &[Vertex; 3], area: IRect, texture: Option<&Texture>) {
        let (mut a, mut b, c) = (v[0], v[1], v[2]);
        let edge = |p: &Vertex, q: &Vertex, x: f32, y: f32| {
            (q.pos.x - p.pos.x) * (y - p.pos.y) - (q.pos.y - p.pos.y) * (x - p.pos.x)
        };
        let mut area2 = edge(&a, &b, c.pos.x, c.pos.y);
        if area2 == 0.0 {
            return;
        }
        if area2 < 0.0 {
            std::mem::swap(&mut a, &mut b);
            area2 = -area2;
        }
        // An edge is top-left when it runs up, or along the top leftwards.
        let top_left = |p: &Vertex, q: &Vertex| {
            let (dx, dy) = (q.pos.x - p.pos.x, q.pos.y - p.pos.y);
            dy < 0.0 || (dy == 0.0 && dx > 0.0)
        };
        let edges = [(b, c, a), (c, a, b), (a, b, c)];
        let rules = edges.map(|(p, q, _)| top_left(&p, &q));
        let colors = [color_of(&a), color_of(&b), color_of(&c)];
        for y in area.y0..area.y1 {
            let cy = y as f32 + 0.5;
            let row = &mut self.row(y)[area.x0 as usize..area.x1 as usize];
            for (i, p) in row.iter_mut().enumerate() {
                let cx = (area.x0 + i as i32) as f32 + 0.5;
                let mut w = [0.0f32; 3];
                let mut inside = true;
                for (k, (p0, q0, _)) in edges.iter().enumerate() {
                    let e = edge(p0, q0, cx, cy);
                    if e < 0.0 || (e == 0.0 && !rules[k]) {
                        inside = false;
                        break;
                    }
                    w[k] = e / area2;
                }
                if !inside {
                    continue;
                }
                // w[0] belongs to a, w[1] to b, w[2] to c.
                let ch = |k: usize| {
                    (w[0] * colors[0][k] as f32
                        + w[1] * colors[1][k] as f32
                        + w[2] * colors[2][k] as f32
                        + 0.5) as u32
                };
                let col = [
                    ch(0).min(255),
                    ch(1).min(255),
                    ch(2).min(255),
                    ch(3).min(255),
                ];
                let src = match texture {
                    None => pack_color(col),
                    Some(t) => {
                        let u = (w[0] * a.uv.x + w[1] * b.uv.x + w[2] * c.uv.x) * t.width as f32;
                        let v = (w[0] * a.uv.y + w[1] * b.uv.y + w[2] * c.uv.y) * t.height as f32;
                        let texel = if t.smooth {
                            bilinear(t, u, v)
                        } else {
                            let tx = (u.floor() as i64).clamp(0, t.width as i64 - 1) as usize;
                            let ty = (v.floor() as i64).clamp(0, t.height as i64 - 1) as usize;
                            t.pixels[ty * t.width + tx]
                        };
                        tint(col, texel)
                    }
                };
                *p = over(src, *p);
            }
        }
    }
}

/// The texture at texel coordinates `(u, v)`, blended from its four
/// nearest texels, edges clamped.
fn bilinear(t: &Texture, u: f32, v: f32) -> u32 {
    let (x, y) = (u - 0.5, v - 0.5);
    let (fx, fy) = (x.floor(), y.floor());
    let (ax, ay) = (((x - fx) * 256.0) as u32, ((y - fy) * 256.0) as u32);
    let clampx = |i: i64| i.clamp(0, t.width as i64 - 1) as usize;
    let clampy = |i: i64| i.clamp(0, t.height as i64 - 1) as usize;
    let (x0, x1) = (clampx(fx as i64), clampx(fx as i64 + 1));
    let (y0, y1) = (clampy(fy as i64), clampy(fy as i64 + 1));
    let at = |x: usize, y: usize| unpack(t.pixels[y * t.width + x]);
    let (p00, p10, p01, p11) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    let mut out = [0u8; 4];
    for k in 0..4 {
        let top = p00[k] * (256 - ax) + p10[k] * ax;
        let bottom = p01[k] * (256 - ax) + p11[k] * ax;
        out[k] = ((top * (256 - ay) + bottom * ay + (1 << 15)) >> 16) as u8;
    }
    pack(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::{Mesh, Shape as EShape, TessellationOptions, Tessellator};
    use egui::{Color32, Pos2, Rect, pos2, vec2};

    const W: u32 = 200;
    const H: u32 = 150;

    fn frame(
        renderer: &mut SoftRenderer,
        pixels: &mut [u32],
        fresh: bool,
        meshes: Vec<Mesh>,
    ) -> Option<Dirty> {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(W as f32, H as f32));
        let primitives: Vec<ClippedPrimitive> = meshes
            .into_iter()
            .map(|m| ClippedPrimitive {
                clip_rect: screen,
                primitive: Primitive::Mesh(m),
            })
            .collect();
        renderer.paint(
            Target {
                pixels,
                width: W,
                height: H,
                fresh,
            },
            &primitives,
            1.0,
        )
    }

    fn rect(r: Rect, color: Color32) -> Mesh {
        let mut m = Mesh::default();
        m.add_colored_rect(r, color);
        m
    }

    fn at(pixels: &[u32], x: u32, y: u32) -> [u8; 4] {
        let [b, g, r, a] = pixels[(y * W + x) as usize].to_le_bytes();
        [r, g, b, a]
    }

    #[test]
    fn a_rectangle_fills_the_pixels_whose_centers_it_holds() {
        let mut r = SoftRenderer::default();
        let mut px = vec![0u32; (W * H) as usize];
        let red = Color32::from_rgb(200, 10, 20);
        frame(
            &mut r,
            &mut px,
            true,
            vec![rect(
                Rect::from_min_max(pos2(10.0, 20.0), pos2(30.0, 25.0)),
                red,
            )],
        );
        assert_eq!(at(&px, 10, 20), [200, 10, 20, 255]);
        assert_eq!(at(&px, 29, 24), [200, 10, 20, 255]);
        assert_eq!(at(&px, 30, 24), [0, 0, 0, 0]);
        assert_eq!(at(&px, 9, 20), [0, 0, 0, 0]);
    }

    #[test]
    fn translucent_colors_blend_over_what_is_below() {
        let mut r = SoftRenderer::default();
        let mut px = vec![0u32; (W * H) as usize];
        let under = Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 50.0));
        frame(
            &mut r,
            &mut px,
            true,
            vec![
                rect(under, Color32::from_rgb(0, 0, 200)),
                // Half black, premultiplied.
                rect(under, Color32::from_black_alpha(128)),
            ],
        );
        let [_, _, b, a] = at(&px, 5, 5);
        assert_eq!(a, 255);
        assert!((99..=101).contains(&b), "{b}");
    }

    #[test]
    fn a_triangle_covers_its_inside_and_neighbors_share_edges_once() {
        let mut r = SoftRenderer::default();
        let mut px = vec![0u32; (W * H) as usize];
        // Two halves of a square split along a diagonal, half transparent:
        // a pixel on the diagonal blended twice would come out darker.
        let mut m = Mesh::default();
        let c = Color32::from_black_alpha(100);
        for p in [
            pos2(10.5, 10.5),
            pos2(60.5, 10.5),
            pos2(10.5, 60.5),
            pos2(60.5, 60.5),
        ] {
            m.colored_vertex(p, c);
        }
        // Not a rectangle by itself: the second triangle comes in another mesh.
        m.add_triangle(0, 1, 2);
        let mut n = Mesh::default();
        for p in [pos2(60.5, 10.5), pos2(10.5, 60.5), pos2(60.5, 60.5)] {
            n.colored_vertex(p, c);
        }
        n.add_triangle(0, 1, 2);
        frame(&mut r, &mut px, true, vec![m, n]);
        let alphas: Vec<u8> = (11..60).map(|i| at(&px, i, 70 - i)[3]).collect();
        assert!(alphas.iter().all(|a| *a == 100), "{alphas:?}");
        assert_eq!(at(&px, 15, 15)[3], 100);
        assert_eq!(at(&px, 5, 5)[3], 0);
    }

    #[test]
    fn an_image_at_one_to_one_is_copied_texel_for_pixel() {
        let mut r = SoftRenderer::default();
        let pixels: Vec<Color32> = (0..16 * 8)
            .map(|i| Color32::from_rgb(i as u8, 3, 4))
            .collect();
        let image = egui::ColorImage::new([16, 8], pixels);
        let mut delta = TexturesDelta::default();
        let id = TextureId::Managed(7);
        delta.set.insert(
            id,
            [egui::epaint::ImageDelta::full(
                image,
                egui::TextureOptions::NEAREST,
            )]
            .into_iter()
            .collect(),
        );
        r.set_textures(&delta);
        delta.clear();
        let mut m = Mesh::with_texture(id);
        m.add_rect_with_uv(
            Rect::from_min_size(pos2(40.0, 30.0), vec2(16.0, 8.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let mut px = vec![0u32; (W * H) as usize];
        frame(&mut r, &mut px, true, vec![m]);
        assert_eq!(at(&px, 40, 30), [0, 3, 4, 255]);
        assert_eq!(at(&px, 45, 31), [16 + 5, 3, 4, 255]);
        assert_eq!(at(&px, 55, 37), [7 * 16 + 15, 3, 4, 255]);
    }

    #[test]
    fn only_tiles_whose_content_changed_are_drawn_again() {
        let mut r = SoftRenderer::default();
        let mut px = vec![0u32; (W * H) as usize];
        let big = |right: f32| {
            rect(
                Rect::from_min_max(pos2(0.0, 0.0), pos2(right, H as f32)),
                Color32::from_black_alpha(130),
            )
        };
        let first = frame(&mut r, &mut px, true, vec![big(150.0)]);
        assert_eq!(
            first,
            Some(Dirty {
                x0: 0,
                y0: 0,
                x1: W,
                y1: H
            })
        );
        assert_eq!(
            frame(&mut r, &mut px, false, vec![big(150.0)]),
            None,
            "nothing changed"
        );
        // The band's edge moves within the third column of tiles: the
        // tiles it covers whole stay as they were.
        let moved = frame(&mut r, &mut px, false, vec![big(170.0)]).unwrap();
        assert_eq!((moved.x0, moved.x1), (128, 192));
    }

    #[test]
    fn tessellated_shapes_draw_like_egui_feathers_them() {
        // A feathered circle from egui's own tessellator: solid in the
        // middle, partly covered along its edge, nothing past it.
        let mut tess = Tessellator::new(1.0, TessellationOptions::default(), [1, 1], vec![]);
        let mut mesh = Mesh::default();
        tess.tessellate_shape(
            EShape::circle_filled(pos2(50.0, 40.0), 15.3, Color32::WHITE),
            &mut mesh,
        );
        let mut r = SoftRenderer::default();
        let mut px = vec![0u32; (W * H) as usize];
        frame(&mut r, &mut px, true, vec![mesh]);
        assert_eq!(at(&px, 50, 40), [255, 255, 255, 255]);
        let edge = at(&px, 50, 24)[3];
        assert!(edge > 0 && edge < 255, "{edge}");
        assert_eq!(at(&px, 50, 23)[3], 0);
    }

    #[test]
    fn a_hole_opened_in_a_full_screen_dim_shows_the_image_under_it() {
        // The overlay's own case, at a big monitor's size (and so on
        // several threads): an image, dimmed all over, then dimmed around a
        // selection.
        let (w, h) = (3440u32, 1440u32);
        let mut r = SoftRenderer::default();
        let image = egui::ColorImage::new(
            [w as usize, h as usize],
            vec![Color32::from_rgb(200, 100, 50); (w * h) as usize],
        );
        let mut delta = TexturesDelta::default();
        let id = TextureId::Managed(9);
        delta.set.insert(
            id,
            [egui::epaint::ImageDelta::full(
                image,
                egui::TextureOptions::NEAREST,
            )]
            .into_iter()
            .collect(),
        );
        r.set_textures(&delta);
        delta.clear();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        let picture = || {
            let mut m = Mesh::with_texture(id);
            m.add_rect_with_uv(
                screen,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            m
        };
        let dim = Color32::from_black_alpha(128);
        let draw = |r: &mut SoftRenderer, px: &mut [u32], fresh: bool, meshes: Vec<Mesh>| {
            let primitives: Vec<ClippedPrimitive> = meshes
                .into_iter()
                .map(|m| ClippedPrimitive {
                    clip_rect: screen,
                    primitive: Primitive::Mesh(m),
                })
                .collect();
            r.paint(
                Target {
                    pixels: px,
                    width: w,
                    height: h,
                    fresh,
                },
                &primitives,
                1.0,
            )
        };
        let mut px = vec![0u32; (w * h) as usize];
        draw(&mut r, &mut px, true, vec![picture(), rect(screen, dim)]);
        // Around a hole from (1200, 400) to (2000, 800).
        let bands = [
            Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, 400.0)),
            Rect::from_min_max(pos2(0.0, 800.0), pos2(w as f32, h as f32)),
            Rect::from_min_max(pos2(0.0, 400.0), pos2(1200.0, 800.0)),
            Rect::from_min_max(pos2(2000.0, 400.0), pos2(w as f32, 800.0)),
        ];
        let mut meshes = vec![picture()];
        meshes.extend(bands.iter().map(|b| rect(*b, dim)));
        draw(&mut r, &mut px, false, meshes);
        let pixel = |x: u32, y: u32| {
            let [b, g, rr, a] = px[(y * w + x) as usize].to_le_bytes();
            [rr, g, b, a]
        };
        assert_eq!(pixel(1600, 600), [200, 100, 50, 255], "inside the hole");
        assert_eq!(pixel(1200, 400), [200, 100, 50, 255], "the hole's corner");
        for (x, y) in [
            (10, 10),
            (3000, 1300),
            (100, 600),
            (3000, 600),
            (1600, 1000),
        ] {
            let [rr, _, _, a] = pixel(x, y);
            assert!(
                (99..=101).contains(&rr) && a == 255,
                "dimmed at {x},{y}: {:?}",
                pixel(x, y)
            );
        }
    }

    #[test]
    fn an_image_given_directly_is_drawn_like_any_texture() {
        // No egui copy on the way: straight from the RGBA image.
        let mut r = SoftRenderer::default();
        let image =
            image::RgbaImage::from_fn(4, 2, |x, y| image::Rgba([x as u8 * 10, y as u8, 7, 255]));
        let id = r.set_image(&image, false);
        assert!(matches!(id, TextureId::User(_)));
        let mut m = Mesh::with_texture(id);
        m.add_rect_with_uv(
            Rect::from_min_size(pos2(10.0, 10.0), vec2(4.0, 2.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let mut px = vec![0u32; (W * H) as usize];
        frame(&mut r, &mut px, true, vec![m.clone()]);
        assert_eq!(at(&px, 13, 11), [30, 1, 7, 255]);
        // Gone: the same rectangle draws nothing textured any more.
        r.free_image(id);
        let mut px = vec![0u32; (W * H) as usize];
        frame(&mut r, &mut px, true, vec![m]);
        assert_ne!(at(&px, 13, 11), [30, 1, 7, 255]);
    }
}
