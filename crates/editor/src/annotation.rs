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
    Line,
    Arrow,
    Pen,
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
            color: PALETTE[1],
            width: WIDTHS[1],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Rect(Pos2, Pos2),
    Line(Pos2, Pos2),
    /// From the tail to the tip.
    Arrow(Pos2, Pos2),
    Pen(Vec<Pos2>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub shape: Shape,
    pub style: Style,
}

impl Annotation {
    fn translate(&mut self, d: Vec2) {
        match &mut self.shape {
            Shape::Rect(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                *a += d;
                *b += d;
            }
            Shape::Pen(points) => points.iter_mut().for_each(|p| *p += d),
        }
    }

    /// Big enough to be intentional.
    fn is_meaningful(&self) -> bool {
        match &self.shape {
            Shape::Rect(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                a.distance(*b) >= MIN_SIZE
            }
            Shape::Pen(points) => points.len() >= 2,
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
    /// Starts a shape at `p` (nothing for the move tool).
    pub fn begin(&mut self, tool: Tool, p: Pos2, style: Style) {
        let shape = match tool {
            Tool::Move => return,
            Tool::Rect => Shape::Rect(p, p),
            Tool::Line => Shape::Line(p, p),
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Pen => Shape::Pen(vec![p]),
        };
        self.drawing = Some(Annotation { shape, style });
    }

    /// Continues the shape being drawn to `p`.
    pub fn extend(&mut self, p: Pos2) {
        let Some(drawing) = self.drawing.as_mut() else {
            return;
        };
        match &mut drawing.shape {
            Shape::Rect(_, b) | Shape::Line(_, b) | Shape::Arrow(_, b) => *b = p,
            Shape::Pen(points) => {
                if points
                    .last()
                    .is_none_or(|last| last.distance(p) >= PEN_STEP)
                {
                    points.push(p);
                }
            }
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

    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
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
    (width * 4.0).max(12.0)
}

/// The filled triangle at the tip `b` of an arrow from `a`: tip, left, right.
/// `None` when the arrow has no length.
pub fn arrow_head(a: Pos2, b: Pos2, width: f32) -> Option<[Pos2; 3]> {
    let dir = (b - a).normalized();
    if !dir.is_finite() || a.distance(b) < f32::EPSILON {
        return None;
    }
    let length = head_length(width);
    let base = b - dir * length;
    let side = dir.rot90() * length * 0.5;
    Some([b, base + side, base - side])
}

/// Where an arrow's shaft ends so its stroke doesn't poke past the tip.
pub fn arrow_shaft_end(a: Pos2, b: Pos2, width: f32) -> Pos2 {
    let dir = (b - a).normalized();
    if !dir.is_finite() {
        return b;
    }
    let back = (head_length(width) * 0.6).min(a.distance(b));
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
    fn default_style_is_medium_red() {
        assert_eq!(Style::default().color, PALETTE[1]);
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
        let [tip, left, right] = arrow_head(pos2(0., 0.), pos2(100., 0.), 6.0).unwrap();
        assert_eq!(tip, pos2(100., 0.));
        assert!(left.x < 100. && right.x < 100.);
        assert!((left.y + right.y).abs() < 1e-4); // symmetric around the shaft
        let thin = arrow_head(pos2(0., 0.), pos2(100., 0.), 2.0).unwrap();
        let thick = arrow_head(pos2(0., 0.), pos2(100., 0.), 12.0).unwrap();
        assert!(thick[1].distance(thick[2]) > thin[1].distance(thin[2]));
        assert!(arrow_head(pos2(5., 5.), pos2(5., 5.), 6.0).is_none());
    }

    #[test]
    fn arrow_shafts_stop_at_the_head() {
        let end = arrow_shaft_end(pos2(0., 0.), pos2(100., 0.), 6.0);
        assert!(end.x < 100. && end.x > 50.);
        assert_eq!(end.y, 0.);
    }
}
