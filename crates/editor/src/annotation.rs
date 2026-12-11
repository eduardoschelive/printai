//! Shapes drawn over the selection: rectangles, lines, arrows and pen
//! strokes, with undo/redo. Points are global desktop pixels, so drawings
//! work on selections that span monitors.

use egui::{Color32, Pos2, Vec2};

/// The colors offered: purple, red, orange, yellow, green, blue, white, black.
pub const PALETTE: [Color32; 8] = [
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(239, 68, 68),
    Color32::from_rgb(249, 115, 22),
    Color32::from_rgb(250, 204, 21),
    Color32::from_rgb(34, 197, 94),
    Color32::from_rgb(59, 130, 246),
    Color32::from_rgb(255, 255, 255),
    Color32::from_rgb(17, 17, 17),
];

/// Stroke widths offered (thin, medium, thick), in physical pixels.
pub const WIDTHS: [f32; 3] = [3.0, 6.0, 10.0];

/// A shape shorter than this (in pixels) is an accidental click.
const MIN_SIZE: f32 = 2.0;
/// Pen points closer than this to the previous one are dropped.
const PEN_STEP: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Move the selection (no drawing).
    #[default]
    Move,
    Rect,
    Ellipse,
    Line,
    Arrow,
    Pen,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub color: Color32,
    /// Stroke width in physical pixels.
    pub width: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: PALETTE[0],
            width: WIDTHS[1],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect(Pos2, Pos2),
    /// The ellipse inscribed in the rectangle between the two corners.
    Ellipse(Pos2, Pos2),
    Line(Pos2, Pos2),
    /// From the tail to the tip.
    Arrow(Pos2, Pos2),
    Pen(Vec<Pos2>),
    /// Text whose first line's top-left is at `pos`; `size` is the font size
    /// in pixels.
    Text {
        pos: Pos2,
        text: String,
        size: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub shape: Shape,
    pub style: Style,
}

impl Annotation {
    fn translate(&mut self, d: Vec2) {
        match &mut self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                *a += d;
                *b += d;
            }
            Shape::Pen(points) => points.iter_mut().for_each(|p| *p += d),
            Shape::Text { pos, .. } => *pos += d,
        }
    }

    /// Big enough to be intentional.
    fn is_meaningful(&self) -> bool {
        match &self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                a.distance(*b) >= MIN_SIZE
            }
            Shape::Pen(points) => points.len() >= 2,
            Shape::Text { text, .. } => !text.trim().is_empty(),
        }
    }
}

/// The drawings over a selection, with the one being drawn and undo/redo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Annotations {
    done: Vec<Annotation>,
    undone: Vec<Annotation>,
    drawing: Option<Annotation>,
}

impl Annotations {
    /// Starts a shape at `p` (nothing for the move tool; a text box for the
    /// text tool).
    pub fn begin(&mut self, tool: Tool, p: Pos2, style: Style) {
        let shape = match tool {
            Tool::Move => return,
            Tool::Text => return self.begin_text(p, style),
            Tool::Rect => Shape::Rect(p, p),
            Tool::Ellipse => Shape::Ellipse(p, p),
            Tool::Line => Shape::Line(p, p),
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Pen => Shape::Pen(vec![p]),
        };
        self.drawing = Some(Annotation { shape, style });
    }

    /// Starts typing text at `p`, keeping any text already being typed.
    pub fn begin_text(&mut self, p: Pos2, style: Style) {
        self.finish();
        let shape = Shape::Text {
            pos: p,
            text: String::new(),
            size: text_size(style.width),
        };
        self.drawing = Some(Annotation { shape, style });
    }

    /// The text being typed, if any.
    pub fn editing_text_mut(&mut self) -> Option<&mut String> {
        match self.drawing.as_mut().map(|a| &mut a.shape) {
            Some(Shape::Text { text, .. }) => Some(text),
            _ => None,
        }
    }

    pub fn is_editing_text(&self) -> bool {
        matches!(
            self.drawing.as_ref().map(|a| &a.shape),
            Some(Shape::Text { .. })
        )
    }

    /// Continues the shape being drawn to `p`.
    pub fn extend(&mut self, p: Pos2) {
        self.extend_constrained(p, false);
    }

    /// Continues the shape being drawn to `p`; with `constrain` (Shift),
    /// rectangles and ellipses become squares and circles, and lines and
    /// arrows snap to 45° steps.
    pub fn extend_constrained(&mut self, p: Pos2, constrain: bool) {
        let Some(drawing) = self.drawing.as_mut() else {
            return;
        };
        match &mut drawing.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) => {
                *b = if constrain { square_corner(*a, p) } else { p };
            }
            Shape::Line(a, b) | Shape::Arrow(a, b) => {
                *b = if constrain { snap_45(*a, p) } else { p };
            }
            Shape::Pen(points) => {
                if points
                    .last()
                    .is_none_or(|last| last.distance(p) >= PEN_STEP)
                {
                    points.push(p);
                }
            }
            Shape::Text { .. } => {}
        }
    }

    /// Keeps the shape being drawn, unless it was just a click.
    pub fn finish(&mut self) {
        if let Some(drawing) = self.drawing.take()
            && drawing.is_meaningful()
        {
            self.done.push(drawing);
            self.undone.clear();
        }
    }

    /// A shape is being dragged out (typing text doesn't count).
    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some() && !self.is_editing_text()
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.drawing = None;
        match self.done.pop() {
            Some(a) => {
                self.undone.push(a);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.undone.pop() {
            Some(a) => {
                self.done.push(a);
                true
            }
            None => false,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.done.is_empty() && self.drawing.is_none()
    }

    /// Moves every shape (the selection was moved).
    pub fn translate(&mut self, d: Vec2) {
        self.done
            .iter_mut()
            .chain(self.undone.iter_mut())
            .chain(self.drawing.iter_mut())
            .for_each(|a| a.translate(d));
    }

    /// Every visible shape, oldest first, including the one being drawn.
    pub fn iter(&self) -> impl Iterator<Item = &Annotation> {
        self.done.iter().chain(self.drawing.iter())
    }
}

fn head_length(width: f32) -> f32 {
    (width * 5.0).max(18.0)
}

/// The far corner of a square from `a` towards `p`.
fn square_corner(a: Pos2, p: Pos2) -> Pos2 {
    let d = p - a;
    let side = d.x.abs().max(d.y.abs());
    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    a + Vec2::new(sign(d.x) * side, sign(d.y) * side)
}

/// `p` moved onto the nearest 45° direction from `a`, keeping the length.
fn snap_45(a: Pos2, p: Pos2) -> Pos2 {
    let d = p - a;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    a + Vec2::new(angle.cos(), angle.sin()) * d.length()
}

/// A rounder version of a pen stroke (two passes of Chaikin's corner
/// cutting), keeping its first and last points.
pub fn smooth_points(points: &[Pos2]) -> Vec<Pos2> {
    let mut out = points.to_vec();
    for _ in 0..2 {
        if out.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(out.len() * 2);
        next.push(out[0]);
        for pair in out.windows(2) {
            next.push(pair[0].lerp(pair[1], 0.25));
            next.push(pair[0].lerp(pair[1], 0.75));
        }
        if let Some(last) = out.last() {
            next.push(*last);
        }
        out = next;
    }
    out
}

/// Font size (pixels) for text, following the width choice: small, medium,
/// large.
pub fn text_size(width: f32) -> f32 {
    match WIDTHS.iter().position(|w| *w == width) {
        Some(i) => [20.0, 30.0, 44.0][i],
        None => width * 5.0,
    }
}

/// How wide the head is on each side of the shaft, relative to its length
/// (about a 20° half-angle at the tip).
const HEAD_SPREAD: f32 = 0.36;
/// Where the swept-back notch sits, from the tip, relative to the length.
const HEAD_NOTCH: f32 = 0.78;

/// The arrow head at the tip `b` of an arrow from `a`: tip, left wing,
/// notch (on the shaft), right wing. A slim, swept-back shape. `None` when
/// the arrow has no length.
pub fn arrow_head(a: Pos2, b: Pos2, width: f32) -> Option<[Pos2; 4]> {
    let dir = (b - a).normalized();
    if !dir.is_finite() || a.distance(b) < f32::EPSILON {
        return None;
    }
    let length = head_length(width);
    let base = b - dir * length;
    let side = dir.rot90() * length * HEAD_SPREAD;
    let notch = b - dir * length * HEAD_NOTCH;
    Some([b, base + side, notch, base - side])
}

/// Where an arrow's shaft ends (at the head's notch) so its stroke doesn't
/// poke past the slim tip.
pub fn arrow_shaft_end(a: Pos2, b: Pos2, width: f32) -> Pos2 {
    let dir = (b - a).normalized();
    if !dir.is_finite() {
        return b;
    }
    let back = (head_length(width) * HEAD_NOTCH).min(a.distance(b));
    b - dir * back
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn style() -> Style {
        Style::default()
    }

    fn draw(a: &mut Annotations, tool: Tool, points: &[(f32, f32)]) {
        a.begin(tool, pos2(points[0].0, points[0].1), style());
        for &(x, y) in &points[1..] {
            a.extend(pos2(x, y));
        }
        a.finish();
    }

    #[test]
    fn default_style_is_medium_purple() {
        assert_eq!(Style::default().color, PALETTE[0]);
        assert_eq!(Style::default().width, WIDTHS[1]);
    }

    #[test]
    fn a_drag_makes_a_shape_from_start_to_end() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Rect, &[(10., 10.), (50., 20.), (80., 40.)]);
        assert_eq!(a.iter().count(), 1);
        assert_eq!(
            a.iter().next().unwrap().shape,
            Shape::Rect(pos2(10., 10.), pos2(80., 40.))
        );
    }

    #[test]
    fn the_shape_in_progress_is_visible_before_it_is_finished() {
        let mut a = Annotations::default();
        a.begin(Tool::Arrow, pos2(0., 0.), style());
        a.extend(pos2(30., 0.));
        assert_eq!(a.iter().count(), 1);
        assert!(a.is_drawing());
    }

    #[test]
    fn a_click_without_dragging_draws_nothing() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Line, &[(10., 10.), (10.5, 10.5)]);
        draw(&mut a, Tool::Pen, &[(10., 10.)]);
        assert_eq!(a.iter().count(), 0);
        assert!(!a.can_undo());
    }

    #[test]
    fn the_move_tool_draws_nothing() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Move, &[(0., 0.), (50., 50.)]);
        assert_eq!(a.iter().count(), 0);
    }

    #[test]
    fn pen_strokes_skip_points_that_barely_move() {
        let mut a = Annotations::default();
        draw(
            &mut a,
            Tool::Pen,
            &[(0., 0.), (0.5, 0.), (1.0, 0.), (5., 0.), (10., 0.)],
        );
        let Shape::Pen(points) = &a.iter().next().unwrap().shape else {
            panic!("expected a pen stroke");
        };
        assert_eq!(points, &vec![pos2(0., 0.), pos2(5., 0.), pos2(10., 0.)]);
    }

    #[test]
    fn undo_and_redo_walk_the_history() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Rect, &[(0., 0.), (10., 10.)]);
        draw(&mut a, Tool::Line, &[(0., 0.), (10., 10.)]);
        assert!(a.undo());
        assert_eq!(a.iter().count(), 1);
        assert!(a.can_redo());
        assert!(a.redo());
        assert_eq!(a.iter().count(), 2);
        assert!(!a.redo());
    }

    #[test]
    fn a_new_shape_clears_the_redo_history() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Rect, &[(0., 0.), (10., 10.)]);
        a.undo();
        draw(&mut a, Tool::Line, &[(0., 0.), (10., 10.)]);
        assert!(!a.can_redo());
    }

    #[test]
    fn translating_moves_every_shape() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Arrow, &[(0., 0.), (10., 0.)]);
        draw(&mut a, Tool::Pen, &[(0., 0.), (5., 5.)]);
        a.translate(vec2(100., -50.));
        let shapes: Vec<_> = a.iter().map(|x| x.shape.clone()).collect();
        assert_eq!(shapes[0], Shape::Arrow(pos2(100., -50.), pos2(110., -50.)));
        assert_eq!(
            shapes[1],
            Shape::Pen(vec![pos2(100., -50.), pos2(105., -45.)])
        );
    }

    #[test]
    fn arrow_heads_point_at_the_end_and_scale_with_width() {
        let [tip, left, notch, right] = arrow_head(pos2(0., 0.), pos2(100., 0.), 6.0).unwrap();
        assert_eq!(tip, pos2(100., 0.));
        assert!(left.x < 100. && right.x < 100.);
        assert!((left.y + right.y).abs() < 1e-4); // symmetric around the shaft
        assert!(notch.y.abs() < 1e-4 && notch.x > left.x && notch.x < tip.x);
        let thin = arrow_head(pos2(0., 0.), pos2(100., 0.), 2.0).unwrap();
        let thick = arrow_head(pos2(0., 0.), pos2(100., 0.), 12.0).unwrap();
        assert!(thick[1].distance(thick[3]) > thin[1].distance(thin[3]));
        assert!(arrow_head(pos2(5., 5.), pos2(5., 5.), 6.0).is_none());
    }

    #[test]
    fn arrow_heads_are_pointy() {
        let [tip, left, _, _] = arrow_head(pos2(0., 0.), pos2(100., 0.), 6.0).unwrap();
        let half_angle = (left.y.abs() / (tip.x - left.x)).atan().to_degrees();
        assert!(half_angle < 22.0, "half angle {half_angle}");
    }

    #[test]
    fn arrow_heads_are_at_least_18_px_and_five_times_the_width() {
        let [tip, left, _, _] = arrow_head(pos2(0., 0.), pos2(100., 0.), 2.0).unwrap();
        assert!((tip.x - left.x - 18.0).abs() < 1e-3);
        let [tip, left, _, _] = arrow_head(pos2(0., 0.), pos2(200., 0.), 10.0).unwrap();
        assert!((tip.x - left.x - 50.0).abs() < 1e-3);
    }

    fn drag_with_shift(tool: Tool, to: (f32, f32)) -> Shape {
        let mut a = Annotations::default();
        a.begin(tool, pos2(0., 0.), style());
        a.extend_constrained(pos2(to.0, to.1), true);
        a.finish();
        a.iter().next().unwrap().shape.clone()
    }

    #[test]
    fn shift_makes_squares_and_circles() {
        assert_eq!(
            drag_with_shift(Tool::Rect, (100., 40.)),
            Shape::Rect(pos2(0., 0.), pos2(100., 100.))
        );
        assert_eq!(
            drag_with_shift(Tool::Rect, (-30., 80.)),
            Shape::Rect(pos2(0., 0.), pos2(-80., 80.))
        );
        assert_eq!(
            drag_with_shift(Tool::Ellipse, (60., -20.)),
            Shape::Ellipse(pos2(0., 0.), pos2(60., -60.))
        );
    }

    #[test]
    fn shift_snaps_lines_and_arrows_to_45_degrees() {
        let Shape::Line(_, end) = drag_with_shift(Tool::Line, (100., 10.)) else {
            panic!()
        };
        assert!(end.y.abs() < 1e-3 && end.x > 99.0);
        let Shape::Arrow(_, end) = drag_with_shift(Tool::Arrow, (100., 90.)) else {
            panic!()
        };
        assert!((end.x - end.y).abs() < 1e-3);
        let Shape::Line(_, end) = drag_with_shift(Tool::Line, (5., -100.)) else {
            panic!()
        };
        assert!(end.x.abs() < 1e-3 && end.y < -99.0);
    }

    #[test]
    fn ellipses_are_drawn_like_rectangles() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Ellipse, &[(10., 10.), (80., 40.)]);
        assert_eq!(
            a.iter().next().unwrap().shape,
            Shape::Ellipse(pos2(10., 10.), pos2(80., 40.))
        );
    }

    #[test]
    fn pen_strokes_are_smoothed_but_keep_their_ends() {
        let corner = [pos2(0., 0.), pos2(10., 0.), pos2(10., 10.)];
        let smooth = smooth_points(&corner);
        assert_eq!(smooth.first(), Some(&pos2(0., 0.)));
        assert_eq!(smooth.last(), Some(&pos2(10., 10.)));
        assert!(smooth.len() > corner.len());
        assert!(
            !smooth.contains(&pos2(10., 0.)),
            "the corner is rounded off"
        );
        assert_eq!(smooth_points(&corner[..2]), corner[..2].to_vec());
    }

    #[test]
    fn text_is_typed_then_kept_unless_empty() {
        let mut a = Annotations::default();
        a.begin_text(pos2(5., 5.), style());
        assert!(a.is_editing_text());
        a.editing_text_mut().unwrap().push_str("Olá\nmundo");
        a.finish();
        assert!(!a.is_editing_text());
        let Shape::Text { pos, text, size } = &a.iter().next().unwrap().shape else {
            panic!()
        };
        assert_eq!(
            (*pos, text.as_str(), *size),
            (pos2(5., 5.), "Olá\nmundo", text_size(WIDTHS[1]))
        );

        a.begin_text(pos2(50., 50.), style());
        a.editing_text_mut().unwrap().push_str("   ");
        a.finish();
        assert_eq!(a.iter().count(), 1);
    }

    #[test]
    fn text_size_follows_the_width_choice() {
        assert_eq!(WIDTHS.map(text_size), [20.0, 30.0, 44.0]);
    }

    #[test]
    fn arrow_shafts_stop_at_the_head() {
        let end = arrow_shaft_end(pos2(0., 0.), pos2(100., 0.), 6.0);
        assert!(end.x < 100. && end.x > 50.);
        assert_eq!(end.y, 0.);
    }
}
