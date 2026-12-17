//! Editors for the custom color and width: a color picker (saturation and
//! brightness square, hue bar, hex field) and a width slider. Shared by the
//! overlay, which shows them inside its color and width popovers, and the
//! settings screen, which floats them under its own buttons. Independent of
//! windows and GPU so it can be tested headless.

use crate::annotation::{MAX_WIDTH, MIN_WIDTH, RECENT_COLORS, clamp_width};
use egui::epaint::Mesh;
use egui::{Align2, Color32, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

const GAP: f32 = 12.0;
const SQUARE_HEIGHT: f32 = 132.0;
const HUE_HEIGHT: f32 = 14.0;
const FIELD_HEIGHT: f32 = 30.0;
const RECENT_HEIGHT: f32 = 20.0;
const PREVIEW_HEIGHT: f32 = 34.0;
const TRACK_HEIGHT: f32 = 20.0;
/// The color picker's height, in points.
pub const COLOR_HEIGHT: f32 =
    SQUARE_HEIGHT + GAP + HUE_HEIGHT + GAP + FIELD_HEIGHT + GAP + RECENT_HEIGHT;
/// The width slider's height, in points.
pub const WIDTH_HEIGHT: f32 = PREVIEW_HEIGHT + 8.0 + TRACK_HEIGHT;

/// A floating editor's padding and width, and how far it stays from what it
/// was opened on and from the screen's edges.
const PADDING: f32 = 12.0;
const FLOATING_WIDTH: f32 = 224.0;
const OFFSET: f32 = 8.0;
const MARGIN: f32 = 8.0;

const FIELD: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 90);
const TRACK: Color32 = Color32::from_rgba_premultiplied(60, 60, 60, 60);
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const TEXT: Color32 = Color32::from_rgb(237, 234, 242);
const TEXT_MUTED: Color32 = Color32::from_rgb(170, 164, 182);

/// A color as hue, saturation and value, each 0..=1. Kept while editing so
/// the hue survives dragging to grey or black.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Hsv {
    pub fn from_color(color: Color32) -> Self {
        let [r, g, b] = [color.r(), color.g(), color.b()].map(|c| f32::from(c) / 255.0);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let h = if delta == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / delta).rem_euclid(6.0) / 6.0
        } else if max == g {
            ((b - r) / delta + 2.0) / 6.0
        } else {
            ((r - g) / delta + 4.0) / 6.0
        };
        let s = if max == 0.0 { 0.0 } else { delta / max };
        Self { h, s, v: max }
    }

    pub fn to_color(self) -> Color32 {
        let h = self.h.rem_euclid(1.0) * 6.0;
        let c = self.v * self.s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = self.v - c;
        let channel = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Color32::from_rgb(channel(r), channel(g), channel(b))
    }
}

/// `rrggbb` (any case, optionally after `#`) as a color.
pub fn parse_hex(text: &str) -> Option<Color32> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color32::from_rgb(channel(0)?, channel(2)?, channel(4)?))
}

/// A color as `RRGGBB`.
pub fn hex(color: Color32) -> String {
    format!("{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// A floating editor's panel, centered under `anchor` (or above it when
/// there is no room below) and kept inside `screen`, and the area inside it
/// for an editor `height` points tall.
pub fn floating(anchor: Rect, height: f32, screen: Rect) -> (Rect, Rect) {
    let size = vec2(FLOATING_WIDTH, height + 2.0 * PADDING);
    let screen = screen.shrink(MARGIN);
    let left = (anchor.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    let top = if anchor.max.y + OFFSET + size.y <= screen.max.y {
        anchor.max.y + OFFSET
    } else {
        (anchor.min.y - OFFSET - size.y).max(screen.min.y)
    };
    let panel = Rect::from_min_size(pos2(left, top), size);
    (panel, panel.shrink(PADDING))
}

/// Where the color picker's parts are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorLayout {
    /// Saturation left to right, brightness bottom to top.
    pub square: Rect,
    pub hue: Rect,
    /// The color being made.
    pub swatch: Rect,
    /// The hex text field.
    pub field: Rect,
    /// The colors last made, newest first: one circle per cell.
    pub recent: [Rect; RECENT_COLORS],
}

impl ColorLayout {
    /// Everything the picker covers.
    pub fn rect(&self) -> Rect {
        self.square.union(self.recent[RECENT_COLORS - 1])
    }

    /// The recent color cell at `p`, if any.
    pub fn recent_at(&self, p: Pos2) -> Option<usize> {
        self.recent.iter().position(|r| r.contains(p))
    }
}

/// The color picker laid out from the top of `area` (`COLOR_HEIGHT` tall).
pub fn color_layout(area: Rect) -> ColorLayout {
    let square = Rect::from_min_size(area.min, vec2(area.width(), SQUARE_HEIGHT));
    let hue = Rect::from_min_size(
        pos2(square.left(), square.bottom() + GAP),
        vec2(area.width(), HUE_HEIGHT),
    );
    let swatch = Rect::from_min_size(
        pos2(square.left(), hue.bottom() + GAP),
        vec2(FIELD_HEIGHT, FIELD_HEIGHT),
    );
    let field = Rect::from_min_max(
        pos2(swatch.right() + 8.0, swatch.top()),
        pos2(square.right(), swatch.bottom()),
    );
    let cell = area.width() / RECENT_COLORS as f32;
    let recent = std::array::from_fn(|i| {
        Rect::from_min_size(
            pos2(area.left() + i as f32 * cell, swatch.bottom() + GAP),
            vec2(cell, RECENT_HEIGHT),
        )
    });
    ColorLayout {
        square,
        hue,
        swatch,
        field,
        recent,
    }
}

/// Saturation and value at `p` in the square (clamped to it).
pub fn sv_at(square: Rect, p: Pos2) -> (f32, f32) {
    let s = ((p.x - square.left()) / square.width()).clamp(0.0, 1.0);
    let v = 1.0 - ((p.y - square.top()) / square.height()).clamp(0.0, 1.0);
    (s, v)
}

/// The hue at `p` along the bar (clamped to it).
pub fn hue_at(bar: Rect, p: Pos2) -> f32 {
    ((p.x - bar.left()) / bar.width()).clamp(0.0, 1.0)
}

/// Where the width editor's parts are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidthLayout {
    /// A sample stroke and the width in pixels.
    pub preview: Rect,
    /// The slider; its ends are `MIN_WIDTH` and `MAX_WIDTH`.
    pub track: Rect,
}

impl WidthLayout {
    pub fn rect(&self) -> Rect {
        self.preview.union(self.track)
    }
}

/// The width slider laid out from the top of `area` (`WIDTH_HEIGHT` tall).
pub fn width_layout(area: Rect) -> WidthLayout {
    let preview = Rect::from_min_size(area.min, vec2(area.width(), PREVIEW_HEIGHT));
    let track = Rect::from_min_size(
        pos2(preview.left(), preview.bottom() + 8.0),
        vec2(area.width(), TRACK_HEIGHT),
    );
    WidthLayout { preview, track }
}

/// The width at `p` along the slider, in whole pixels.
pub fn width_at(track: Rect, p: Pos2) -> f32 {
    let t = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
    clamp_width(MIN_WIDTH + t * (MAX_WIDTH - MIN_WIDTH))
}

/// Where the slider's knob sits for `width`.
pub fn width_x(track: Rect, width: f32) -> f32 {
    let t = ((width - MIN_WIDTH) / (MAX_WIDTH - MIN_WIDTH)).clamp(0.0, 1.0);
    track.left() + t * track.width()
}

/// The color picker's recent colors as drawn: the colors (newest first,
/// `None` for an empty cell) and the cell under the pointer.
#[derive(Debug, Clone, Copy)]
pub struct RecentView {
    pub colors: [Option<Color32>; RECENT_COLORS],
    pub hovered: Option<usize>,
}

/// Draws the square, the hue bar, the swatch and the recent colors of the
/// color picker (the hex field is a widget, see `hex_field`).
pub fn paint_color(
    painter: &Painter,
    layout: &ColorLayout,
    hsv: Hsv,
    recent: RecentView,
    alpha: f32,
) {
    // The square: a grid fine enough that its colors read as smooth.
    const STEPS: usize = 16;
    let mut mesh = Mesh::default();
    let square = layout.square;
    for row in 0..=STEPS {
        for col in 0..=STEPS {
            let (s, v) = (col as f32 / STEPS as f32, 1.0 - row as f32 / STEPS as f32);
            let p = pos2(
                square.left() + s * square.width(),
                square.top() + (1.0 - v) * square.height(),
            );
            let color = Hsv { h: hsv.h, s, v }.to_color().gamma_multiply(alpha);
            mesh.colored_vertex(p, color);
        }
    }
    grid_indices(&mut mesh, STEPS, STEPS);
    painter.add(Shape::mesh(mesh));

    // The hue bar: the six hue corners and the points between them.
    const HUES: usize = 24;
    let mut mesh = Mesh::default();
    let bar = layout.hue;
    for row in [bar.top(), bar.bottom()] {
        for i in 0..=HUES {
            let h = i as f32 / HUES as f32;
            let color = Hsv { h, s: 1.0, v: 1.0 }.to_color().gamma_multiply(alpha);
            mesh.colored_vertex(pos2(bar.left() + h * bar.width(), row), color);
        }
    }
    grid_indices(&mut mesh, HUES, 1);
    painter.add(Shape::mesh(mesh));

    // Markers.
    let marker = pos2(
        square.left() + hsv.s * square.width(),
        square.top() + (1.0 - hsv.v) * square.height(),
    );
    let white = Color32::WHITE.gamma_multiply(alpha);
    let shade = Color32::from_black_alpha(110).gamma_multiply(alpha);
    painter.circle_stroke(marker, 7.0, Stroke::new(1.0, shade));
    painter.circle_stroke(marker, 6.0, Stroke::new(2.0, white));
    let x = bar.left() + hsv.h.clamp(0.0, 1.0) * bar.width();
    let knob = Rect::from_center_size(pos2(x, bar.center().y), vec2(6.0, bar.height() + 6.0));
    painter.rect_stroke(
        knob,
        3.0,
        Stroke::new(1.0, shade),
        egui::StrokeKind::Outside,
    );
    painter.rect_stroke(knob, 3.0, Stroke::new(2.0, white), egui::StrokeKind::Inside);

    painter.rect_filled(layout.swatch, 6.0, hsv.to_color().gamma_multiply(alpha));
    painter.rect_stroke(
        layout.swatch,
        6.0,
        Stroke::new(1.0, Color32::from_white_alpha(40).gamma_multiply(alpha)),
        egui::StrokeKind::Inside,
    );

    // The colors last made; empty cells are faint rings until there are
    // enough of them.
    let current = hsv.to_color();
    let rim = Color32::from_white_alpha(50).gamma_multiply(alpha);
    for (i, (cell, color)) in layout.recent.iter().zip(recent.colors).enumerate() {
        let c = cell.center();
        let Some(color) = color else {
            painter.circle_stroke(
                c,
                7.0,
                Stroke::new(1.0, Color32::from_white_alpha(22).gamma_multiply(alpha)),
            );
            continue;
        };
        let r = if recent.hovered == Some(i) { 8.5 } else { 7.5 };
        if color == current {
            painter.circle_stroke(c, 10.5, Stroke::new(1.5, white));
        }
        painter.circle_filled(c, r, color.gamma_multiply(alpha));
        painter.circle_stroke(c, r, Stroke::new(1.0, rim));
    }
}

/// Triangles for a grid of `cols` x `rows` cells whose vertices were added
/// row by row.
fn grid_indices(mesh: &mut Mesh, cols: usize, rows: usize) {
    let stride = (cols + 1) as u32;
    for row in 0..rows as u32 {
        for col in 0..cols as u32 {
            let a = row * stride + col;
            let (b, c, d) = (a + 1, a + stride, a + stride + 1);
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
}

/// Draws the width editor: a sample stroke in `color` at `width` (physical
/// pixels, `ppp` per point), the value, and the slider.
pub fn paint_width(
    painter: &Painter,
    layout: &WidthLayout,
    width: f32,
    color: Color32,
    ppp: f32,
    alpha: f32,
) {
    let preview = layout.preview;
    let label = painter.text(
        preview.right_center(),
        Align2::RIGHT_CENTER,
        format!("{width:.0} px"),
        FontId::proportional(13.0),
        TEXT.gamma_multiply(alpha),
    );
    let thickness = (width / ppp).max(1.0);
    let (a, b) = (
        pos2(preview.left() + thickness / 2.0 + 2.0, preview.center().y),
        pos2(label.left() - 14.0 - thickness / 2.0, preview.center().y),
    );
    let ink = color.gamma_multiply(alpha);
    painter.line_segment([a, b], Stroke::new(thickness, ink));
    painter.circle_filled(a, thickness / 2.0, ink);
    painter.circle_filled(b, thickness / 2.0, ink);

    let track = layout.track;
    let x = width_x(track, width);
    let line = Rect::from_min_max(
        pos2(track.left(), track.center().y - 2.0),
        pos2(track.right(), track.center().y + 2.0),
    );
    painter.rect_filled(line, 2.0, TRACK.gamma_multiply(alpha));
    painter.rect_filled(
        Rect::from_min_max(line.min, pos2(x, line.max.y)),
        2.0,
        ACCENT.gamma_multiply(alpha),
    );
    painter.circle_filled(
        pos2(x, track.center().y),
        8.0,
        Color32::WHITE.gamma_multiply(alpha),
    );
}

/// The color picker's icon: a ring through every hue around the custom
/// color (a white dot until there is one).
pub fn paint_hue_ring(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    custom: Option<Color32>,
    alpha: f32,
) {
    const SEGMENTS: usize = 36;
    for i in 0..SEGMENTS {
        let (t0, t1) = (i as f32 / SEGMENTS as f32, (i + 1) as f32 / SEGMENTS as f32);
        let at = |t: f32| {
            let a = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            center + vec2(a.cos(), a.sin()) * radius
        };
        let color = Hsv {
            h: (t0 + t1) / 2.0,
            s: 0.85,
            v: 1.0,
        }
        .to_color()
        .gamma_multiply(alpha);
        painter.line_segment([at(t0), at(t1)], Stroke::new(3.0, color));
    }
    match custom {
        Some(color) => {
            painter.circle_filled(center, radius - 3.0, color.gamma_multiply(alpha));
        }
        None => {
            painter.circle_filled(center, 2.2, Color32::WHITE.gamma_multiply(alpha));
        }
    }
}

/// The width editor's icon: two slider tracks with their knobs, `scale`
/// times its usual 16 points.
pub fn paint_slider_icon(painter: &Painter, center: Pos2, scale: f32, ink: Color32) {
    for (dy, knob) in [(-4.0, -3.0), (4.0, 3.5)] {
        let y = center.y + dy * scale;
        painter.line_segment(
            [
                pos2(center.x - 8.0 * scale, y),
                pos2(center.x + 8.0 * scale, y),
            ],
            Stroke::new(1.6, ink),
        );
        painter.circle_filled(pos2(center.x + knob * scale, y), 2.8 * scale, ink);
    }
}

/// The hex field of the color picker: shows `color`, and returns a new color
/// as soon as the typed text is a valid one. Its text lives in egui's memory
/// under `id` while it has focus.
pub fn hex_field(
    ui: &mut egui::Ui,
    rect: Rect,
    id: Id,
    color: Color32,
    alpha: f32,
) -> Option<Color32> {
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 6.0, FIELD.gamma_multiply(alpha));
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        "#",
        FontId::proportional(13.5),
        TEXT_MUTED.gamma_multiply(alpha),
    );
    let edit_id = id.with("edit");
    let focused = ui.memory(|m| m.has_focus(edit_id));
    let mut text = if focused {
        ui.data_mut(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| hex(color))
    } else {
        hex(color)
    };
    let visuals = ui.visuals_mut();
    visuals.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    let edit = egui::TextEdit::singleline(&mut text)
        .id(edit_id)
        .font(FontId::proportional(13.5))
        .text_color(TEXT.gamma_multiply(alpha))
        .char_limit(7)
        .frame(egui::Frame::NONE)
        .desired_width(rect.width() - 30.0)
        .align(Align2::LEFT_CENTER);
    let area = Rect::from_min_max(pos2(rect.left() + 22.0, rect.top()), rect.max);
    let response = ui.put(area, edit);
    ui.data_mut(|d| d.insert_temp(id, text.clone()));
    (response.changed() || response.lost_focus())
        .then(|| parse_hex(&text))
        .flatten()
        .filter(|c| *c != color)
}

/// Whether the hex field under `id` is being typed in (shortcuts must not
/// fire then).
pub fn hex_field_focused(ctx: &egui::Context, id: Id) -> bool {
    ctx.memory(|m| m.has_focus(id.with("edit")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips_the_palette() {
        for color in crate::annotation::PALETTE {
            assert_eq!(Hsv::from_color(color).to_color(), color, "{color:?}");
        }
    }

    #[test]
    fn hsv_of_pure_colors() {
        let red = Hsv::from_color(Color32::from_rgb(255, 0, 0));
        assert_eq!((red.h, red.s, red.v), (0.0, 1.0, 1.0));
        let blue = Hsv::from_color(Color32::from_rgb(0, 0, 255));
        assert!((blue.h - 2.0 / 3.0).abs() < 1e-6);
        let grey = Hsv::from_color(Color32::from_rgb(128, 128, 128));
        assert_eq!(grey.s, 0.0);
    }

    #[test]
    fn hex_reads_and_writes_colors() {
        let purple = Color32::from_rgb(139, 92, 246);
        assert_eq!(hex(purple), "8B5CF6");
        assert_eq!(parse_hex("8b5cf6"), Some(purple));
        assert_eq!(parse_hex(" #8B5CF6 "), Some(purple));
        assert_eq!(parse_hex("8b5cf"), None);
        assert_eq!(parse_hex("zz5cf6"), None);
        assert_eq!(parse_hex("8b5cf6aa"), None);
    }

    fn area(height: f32) -> Rect {
        Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, height))
    }

    #[test]
    fn the_square_maps_saturation_across_and_brightness_up() {
        let l = color_layout(area(COLOR_HEIGHT));
        assert_eq!(sv_at(l.square, l.square.left_top()), (0.0, 1.0));
        assert_eq!(sv_at(l.square, l.square.right_bottom()), (1.0, 0.0));
        assert_eq!(
            sv_at(l.square, l.square.right_bottom() + vec2(50.0, 50.0)),
            (1.0, 0.0)
        );
        assert_eq!(hue_at(l.hue, l.hue.center()), 0.5);
        assert_eq!(l.rect(), area(COLOR_HEIGHT));
        assert_eq!(width_layout(area(WIDTH_HEIGHT)).rect(), area(WIDTH_HEIGHT));
    }

    #[test]
    fn floating_editors_open_below_their_anchor_or_above_near_the_bottom() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let low = Rect::from_min_size(pos2(400.0, 560.0), vec2(26.0, 26.0));
        let high = Rect::from_min_size(pos2(400.0, 40.0), vec2(26.0, 26.0));
        assert!(floating(high, COLOR_HEIGHT, screen).0.top() > high.bottom());
        assert!(floating(low, COLOR_HEIGHT, screen).0.bottom() < low.top());
        let edge = Rect::from_min_size(pos2(790.0, 40.0), vec2(10.0, 10.0));
        let (panel, inner) = floating(edge, WIDTH_HEIGHT, screen);
        assert!(screen.contains_rect(panel) && panel.contains_rect(inner));
        assert_eq!(inner.height(), WIDTH_HEIGHT);
    }

    #[test]
    fn the_slider_spans_every_width_in_whole_pixels() {
        let l = width_layout(area(WIDTH_HEIGHT));
        assert_eq!(width_at(l.track, l.track.left_center()), MIN_WIDTH);
        assert_eq!(width_at(l.track, l.track.right_center()), MAX_WIDTH);
        let six = pos2(width_x(l.track, 6.0), l.track.center().y);
        assert_eq!(width_at(l.track, six), 6.0);
    }
}
