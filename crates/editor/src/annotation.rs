//! Shapes drawn over the selection: rectangles, lines, arrows and pen
//! strokes, with undo/redo. Points are global desktop pixels, so drawings
//! work on selections that span monitors.

use egui::{Color32, Pos2, Vec2};

/// The colors offered out of the box: purple, red, orange, yellow, green,
/// blue, white, black. The user can change them (see `Palette`).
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

/// The most colors a palette can hold.
pub const MAX_COLORS: usize = 24;
/// Past this many colors the color popover gets wide enough to crowd the
/// screen next to small selections; the settings warn about it.
pub const MANY_COLORS: usize = 12;

/// The colors offered while drawing, as the user arranged them: at least
/// one, at most `MAX_COLORS`.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette(Vec<Color32>);

impl Default for Palette {
    fn default() -> Self {
        Self(PALETTE.to_vec())
    }
}

impl Palette {
    /// A palette of `colors` (RGB, e.g. from the config file), if it has an
    /// allowed number of them.
    pub fn from_rgb(colors: &[[u8; 3]]) -> Option<Self> {
        (1..=MAX_COLORS).contains(&colors.len()).then(|| {
            Self(
                colors
                    .iter()
                    .map(|[r, g, b]| Color32::from_rgb(*r, *g, *b))
                    .collect(),
            )
        })
    }

    pub fn to_rgb(&self) -> Vec<[u8; 3]> {
        self.0.iter().map(|c| [c.r(), c.g(), c.b()]).collect()
    }

    pub fn colors(&self) -> &[Color32] {
        &self.0
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, color: Color32) -> bool {
        self.0.contains(&color)
    }

    /// Whether another color fits.
    pub fn can_add(&self) -> bool {
        self.0.len() < MAX_COLORS
    }

    /// Whether a color can go (the last one stays).
    pub fn can_remove(&self) -> bool {
        self.0.len() > 1
    }

    /// Whether there are enough colors to crowd the color popover.
    pub fn is_crowded(&self) -> bool {
        self.0.len() > MANY_COLORS
    }

    pub fn set(&mut self, index: usize, color: Color32) {
        if let Some(c) = self.0.get_mut(index) {
            *c = color.to_opaque();
        }
    }

    /// Adds `color` at the end, if it fits; returns whether it did.
    pub fn add(&mut self, color: Color32) -> bool {
        let fits = self.can_add();
        if fits {
            self.0.push(color.to_opaque());
        }
        fits
    }

    /// Removes color `index`, unless it is the last one left.
    pub fn remove(&mut self, index: usize) {
        if self.can_remove() && index < self.0.len() {
            self.0.remove(index);
        }
    }
}

/// Stroke widths offered (thin, medium, thick), in physical pixels.
pub const WIDTHS: [f32; 3] = [3.0, 6.0, 10.0];

/// The thinnest and thickest stroke the custom width can be set to, in
/// physical pixels.
pub const MIN_WIDTH: f32 = 1.0;
pub const MAX_WIDTH: f32 = 40.0;

/// How many recently made colors the color picker keeps.
pub const RECENT_COLORS: usize = 8;

/// The user's own color and width, offered after the palette and `WIDTHS`
/// and made with the color picker and the width slider (`None`
/// until then); and the colors last made with the picker, newest first.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Custom {
    pub color: Option<Color32>,
    pub width: Option<f32>,
    pub recent: [Option<Color32>; RECENT_COLORS],
}

impl Custom {
    pub fn set_color(&mut self, color: Color32) {
        self.color = Some(color.to_opaque());
    }

    /// Sets the custom width, in whole pixels within `MIN_WIDTH..=MAX_WIDTH`.
    pub fn set_width(&mut self, width: f32) {
        self.width = Some(clamp_width(width));
    }

    /// Whether `color` is the custom color rather than one of `palette`.
    pub fn is_color(&self, color: Color32, palette: &Palette) -> bool {
        self.color == Some(color) && !palette.contains(color)
    }

    /// Whether `width` is the custom width rather than a built-in one.
    pub fn is_width(&self, width: f32) -> bool {
        self.width == Some(width) && !WIDTHS.contains(&width)
    }

    /// The custom color as RGB (e.g. for the config file).
    pub fn color_rgb(&self) -> Option<[u8; 3]> {
        self.color.map(|c| [c.r(), c.g(), c.b()])
    }

    pub fn set_color_rgb(&mut self, [r, g, b]: [u8; 3]) {
        self.color = Some(Color32::from_rgb(r, g, b));
    }

    /// Puts `color` first among the recent colors, once; the oldest drops
    /// off when they are full.
    pub fn remember(&mut self, color: Color32) {
        let color = Some(color.to_opaque());
        let end = self
            .recent
            .iter()
            .position(|c| *c == color)
            .unwrap_or(RECENT_COLORS - 1);
        self.recent.copy_within(0..end, 1);
        self.recent[0] = color;
    }

    /// The recent colors as RGB, newest first (e.g. for the config file).
    pub fn recent_parts(&self) -> Vec<[u8; 3]> {
        self.recent_colors()
            .map(|c| [c.r(), c.g(), c.b()])
            .collect()
    }

    /// Replaces the recent colors with `parts` (RGB, newest first); extra
    /// ones are dropped.
    pub fn set_recent_parts(&mut self, parts: &[[u8; 3]]) {
        self.recent = [None; RECENT_COLORS];
        for (slot, [r, g, b]) in self.recent.iter_mut().zip(parts) {
            *slot = Some(Color32::from_rgb(*r, *g, *b));
        }
    }

    /// The recent colors, newest first.
    pub fn recent_colors(&self) -> impl Iterator<Item = Color32> + '_ {
        self.recent.iter().flatten().copied()
    }
}

/// `width` in whole pixels within `MIN_WIDTH..=MAX_WIDTH`.
pub fn clamp_width(width: f32) -> f32 {
    if width.is_finite() {
        width.round().clamp(MIN_WIDTH, MAX_WIDTH)
    } else {
        WIDTHS[1]
    }
}

/// A shape shorter than this (in pixels) is an accidental click.
const MIN_SIZE: f32 = 2.0;
/// Pen points closer than this to the previous one are dropped.
const PEN_STEP: f32 = 1.5;
/// How far outside a stroke (in pixels) a click still grabs the shape.
const HIT_SLOP: f32 = 6.0;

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
    /// Numbered steps: each click places the next number and an
    /// explanation beside it.
    Step,
}

impl Tool {
    /// Every tool, in the bar's default order.
    pub const ALL: [Tool; 8] = [
        Self::Move,
        Self::Rect,
        Self::Ellipse,
        Self::Line,
        Self::Arrow,
        Self::Pen,
        Self::Text,
        Self::Step,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Rect => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Pen => "Pen",
            Self::Text => "Text",
            Self::Step => "Step",
        }
    }

    /// Its key in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Rect => "rect",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
            Self::Arrow => "arrow",
            Self::Pen => "pen",
            Self::Text => "text",
            Self::Step => "step",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The key that picks it while capturing.
    pub fn shortcut(self) -> egui::Key {
        use egui::Key;
        match self {
            Self::Move => Key::V,
            Self::Rect => Key::R,
            Self::Ellipse => Key::E,
            Self::Line => Key::L,
            Self::Arrow => Key::A,
            Self::Pen => Key::P,
            Self::Text => Key::T,
            Self::Step => Key::S,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub color: Color32,
    /// Stroke width in physical pixels.
    pub width: f32,
}

impl Style {
    /// A style from plain values (e.g. from the config file); a width that
    /// isn't a sensible stroke falls back to medium.
    pub fn from_parts(rgb: [u8; 3], width: f32) -> Self {
        let width = if width.is_finite() && (0.5..=100.0).contains(&width) {
            width
        } else {
            WIDTHS[1]
        };
        Self {
            color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            width,
        }
    }

    pub fn rgb(&self) -> [u8; 3] {
        [self.color.r(), self.color.g(), self.color.b()]
    }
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
    /// A numbered badge centered on `center`; its explanation is the label.
    Step {
        center: Pos2,
        number: u32,
    },
}

/// The radius of a step's badge, in pixels, following the stroke width.
pub fn step_radius(width: f32) -> f32 {
    9.0 + width * 1.6
}

/// The color of a step's number on a badge of `color`: white, or near
/// black on light colors.
pub fn step_ink(color: Color32) -> Color32 {
    let luma =
        0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b());
    if luma > 170.0 {
        Color32::from_rgb(17, 17, 17)
    } else {
        Color32::WHITE
    }
}

/// The font size of a step's number.
pub fn step_number_size(width: f32) -> f32 {
    step_radius(width) * 1.1
}

#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    pub shape: Shape,
    pub style: Style,
    /// Lines and arrows: the control point that curves them (a quadratic
    /// Bézier), in desktop pixels.
    pub bend: Option<Pos2>,
    /// Arrows: text shown in a pill at the arrow's middle.
    pub label: String,
}

/// Curve samples used to draw, hit and measure bent lines and arrows.
const CURVE_STEPS: usize = 32;

impl Annotation {
    pub fn new(shape: Shape, style: Style) -> Self {
        Self {
            shape,
            style,
            bend: None,
            label: String::new(),
        }
    }

    /// The ends of a line or arrow.
    pub fn ends(&self) -> Option<(Pos2, Pos2)> {
        match self.shape {
            Shape::Line(a, b) | Shape::Arrow(a, b) => Some((a, b)),
            _ => None,
        }
    }

    /// The middle of a line or arrow, on the curve when it's bent.
    pub fn mid(&self) -> Option<Pos2> {
        let (a, b) = self.ends()?;
        Some(match self.bend {
            Some(c) => curve_point(a, c, b, 0.5),
            None => a.lerp(b, 0.5),
        })
    }

    /// A line or arrow as a polyline: two points when straight, the sampled
    /// curve when bent.
    pub fn path(&self) -> Vec<Pos2> {
        let Some((a, b)) = self.ends() else {
            return Vec::new();
        };
        match self.bend {
            Some(c) => (0..=CURVE_STEPS)
                .map(|i| curve_point(a, c, b, i as f32 / CURVE_STEPS as f32))
                .collect(),
            None => vec![a, b],
        }
    }

    /// Where an arrow's head points from: the point on the curve one head
    /// length back from the tip, so the head lines up with the stroke that
    /// runs into it (the tangent at the tip alone turns it off the stroke
    /// on a tight bend). The tail when the arrow is straight or shorter.
    fn head_from(&self) -> Option<(Pos2, Pos2)> {
        let Shape::Arrow(a, tip) = self.shape else {
            return None;
        };
        let length = head_length(self.style.width);
        let path = self.path();
        let from = path
            .windows(2)
            .rev()
            .find(|w| w[0].distance(tip) >= length)
            .map_or(a, |w| {
                // Along the segment that crosses the head's length.
                let (near, far) = (w[1].distance(tip), w[0].distance(tip));
                let t = if far > near {
                    ((length - near) / (far - near)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                w[1].lerp(w[0], t)
            });
        Some((from, tip))
    }

    /// An arrow's head, lined up with the stroke entering it.
    pub fn head(&self) -> Option<[Pos2; 3]> {
        let (from, tip) = self.head_from()?;
        arrow_head(from, tip, self.style.width)
    }

    /// An arrow's shaft: its path, stopped short of the tip so the stroke's
    /// round cap stays inside the head. Lines are their whole path.
    pub fn shaft(&self) -> Vec<Pos2> {
        let mut path = self.path();
        let Some((from, tip)) = self.head_from() else {
            return path;
        };
        let back = head_length(self.style.width) * 0.6;
        // Drop curve samples that fall inside the head...
        while path.len() > 2 && path[path.len() - 2].distance(tip) <= back {
            path.pop();
        }
        // ...then end `back` before the tip, on the head's axis.
        if let [.., before, last] = path.as_mut_slice() {
            let dir = (tip - from).normalized();
            *last = if before.distance(tip) > back && dir.is_finite() {
                tip - dir * back
            } else {
                *before
            };
        }
        path
    }

    fn translate(&mut self, d: Vec2) {
        if let Some(c) = self.bend.as_mut() {
            *c += d;
        }
        match &mut self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                *a += d;
                *b += d;
            }
            Shape::Pen(points) => points.iter_mut().for_each(|p| *p += d),
            Shape::Text { pos, .. } => *pos += d,
            Shape::Step { center, .. } => *center += d,
        }
    }

    /// Near this shape's stroke (or inside its box, for text).
    fn hit(&self, p: Pos2) -> bool {
        let reach = self.style.width / 2.0 + HIT_SLOP;
        match &self.shape {
            Shape::Rect(a, b) => {
                let r = egui::Rect::from_two_pos(*a, *b);
                let corners = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ];
                (0..4).any(|i| segment_distance(p, corners[i], corners[(i + 1) % 4]) <= reach)
                    || self.label_hit(p)
            }
            Shape::Ellipse(a, b) => {
                let r = egui::Rect::from_two_pos(*a, *b);
                let (rx, ry) = (r.width() / 2.0, r.height() / 2.0);
                if rx < 1.0 || ry < 1.0 {
                    return segment_distance(p, *a, *b) <= reach;
                }
                let d = p - r.center();
                let norm = ((d.x / rx).powi(2) + (d.y / ry).powi(2)).sqrt();
                (norm - 1.0).abs() * rx.min(ry) <= reach || self.label_hit(p)
            }
            Shape::Line(..) | Shape::Arrow(..) => {
                self.path()
                    .windows(2)
                    .any(|w| segment_distance(p, w[0], w[1]) <= reach)
                    || self.label_hit(p)
            }
            Shape::Pen(points) => points
                .windows(2)
                .any(|w| segment_distance(p, w[0], w[1]) <= reach),
            Shape::Text { .. } => self.bounds().expand(4.0).contains(p),
            Shape::Step { center, .. } => {
                center.distance(p) <= step_radius(self.style.width) + HIT_SLOP || self.label_hit(p)
            }
        }
    }

    /// The box around the shape, in desktop pixels.
    fn bounds(&self) -> egui::Rect {
        let half = self.style.width / 2.0;
        match &self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) => {
                egui::Rect::from_two_pos(*a, *b).expand(half)
            }
            Shape::Line(..) | Shape::Arrow(..) => {
                let curve = egui::Rect::from_points(&self.path()).expand(half);
                match self.label_box() {
                    Some(pill) => curve.union(pill),
                    None => curve,
                }
            }
            Shape::Pen(points) => egui::Rect::from_points(points).expand(half),
            Shape::Text { pos, text, size } => crate::render::text_bounds(*pos, text, *size),
            Shape::Step { center, .. } => {
                let r = step_radius(self.style.width);
                let badge = egui::Rect::from_center_size(*center, Vec2::splat(2.0 * r));
                match self.label_box() {
                    Some(label) => badge.union(label),
                    None => badge,
                }
            }
        }
    }

    /// Where a label goes: the middle of a rectangle, ellipse, line or
    /// arrow (on the curve when bent). Pen strokes and text have none.
    pub fn label_anchor(&self) -> Option<Pos2> {
        match self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) => Some(a.lerp(b, 0.5)),
            Shape::Line(..) | Shape::Arrow(..) => self.mid(),
            Shape::Pen(_) | Shape::Text { .. } => None,
            // Left-aligned just past the badge (see `label_box`, which adds
            // the text's own margin).
            Shape::Step { center, .. } => {
                let gap = label_size(self.style.width) * 0.15;
                Some(center + Vec2::new(step_radius(self.style.width) + gap, 0.0))
            }
        }
    }

    /// The box a label takes, centered on its anchor, with a little room
    /// around the text; lines and arrows break around it.
    pub fn label_box(&self) -> Option<egui::Rect> {
        if self.label.is_empty() {
            return None;
        }
        let size = label_size(self.style.width);
        let text = crate::render::text_bounds(Pos2::ZERO, &self.label, size);
        let room = text.size() + Vec2::new(size * 0.5, size * 0.2);
        let anchor = self.label_anchor()?;
        Some(match self.shape {
            // A step's explanation starts at its anchor and reads rightwards.
            Shape::Step { .. } => {
                egui::Rect::from_min_size(anchor - Vec2::new(0.0, room.y / 2.0), room)
            }
            _ => egui::Rect::from_center_size(anchor, room),
        })
    }

    /// What to stroke: a line's or arrow's shaft, broken around its label
    /// (one piece when there is none). The break leaves room for the
    /// stroke's round caps, so they stop at the label's box.
    pub fn stroke_pieces(&self) -> Vec<Vec<Pos2>> {
        let shaft = self.shaft();
        match self.label_box() {
            Some(hole) => cut_out(&shaft, hole.expand(self.style.width / 2.0)),
            None => vec![shaft],
        }
    }

    fn label_hit(&self, p: Pos2) -> bool {
        self.label_box().is_some_and(|r| r.contains(p))
    }

    /// Big enough to be intentional.
    fn is_meaningful(&self) -> bool {
        match &self.shape {
            Shape::Rect(a, b) | Shape::Ellipse(a, b) | Shape::Line(a, b) | Shape::Arrow(a, b) => {
                a.distance(*b) >= MIN_SIZE
            }
            Shape::Pen(points) => points.len() >= 2,
            Shape::Text { text, .. } => !text.trim().is_empty(),
            Shape::Step { .. } => true,
        }
    }
}

/// The drawings over a selection, with the one being drawn and undo/redo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Annotations {
    done: Vec<Annotation>,
    /// Earlier and later states of `done`, for undo and redo.
    undo_stack: Vec<Vec<Annotation>>,
    redo_stack: Vec<Vec<Annotation>>,
    drawing: Option<Annotation>,
    /// `drawing` is finished text reopened for editing (its undo step was
    /// already taken).
    reopened: bool,
}

impl Annotations {
    /// Starts a shape at `p` (nothing for the move tool; a text box for the
    /// text tool).
    pub fn begin(&mut self, tool: Tool, p: Pos2, style: Style) {
        let shape = match tool {
            Tool::Move | Tool::Step => return,
            Tool::Text => return self.begin_text(p, style),
            Tool::Rect => Shape::Rect(p, p),
            Tool::Ellipse => Shape::Ellipse(p, p),
            Tool::Line => Shape::Line(p, p),
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Pen => Shape::Pen(vec![p]),
        };
        self.drawing = Some(Annotation::new(shape, style));
    }

    /// Starts typing text at `p`, keeping any text already being typed.
    pub fn begin_text(&mut self, p: Pos2, style: Style) {
        self.finish();
        let shape = Shape::Text {
            pos: p,
            text: String::new(),
            size: text_size(style.width),
        };
        self.drawing = Some(Annotation::new(shape, style));
    }

    /// Places the next step (numbered one past the highest so far) at `p`;
    /// returns its index.
    pub fn add_step(&mut self, p: Pos2, style: Style) -> usize {
        self.finish();
        let number = self
            .done
            .iter()
            .filter_map(|a| match a.shape {
                Shape::Step { number, .. } => Some(number),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1;
        self.checkpoint();
        self.done
            .push(Annotation::new(Shape::Step { center: p, number }, style));
        self.done.len() - 1
    }

    /// Opens finished text `index` for editing again (undo brings back the
    /// version before the edit). False if it isn't text.
    pub fn reopen_text(&mut self, index: usize) -> bool {
        if !matches!(
            self.done.get(index).map(|a| &a.shape),
            Some(Shape::Text { .. })
        ) {
            return false;
        }
        self.finish();
        self.checkpoint();
        self.drawing = Some(self.done.remove(index));
        self.reopened = true;
        true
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
            Shape::Text { .. } | Shape::Step { .. } => {}
        }
    }

    /// Keeps the shape being drawn, unless it was just a click.
    pub fn finish(&mut self) {
        let reopened = std::mem::take(&mut self.reopened);
        if let Some(drawing) = self.drawing.take()
            && drawing.is_meaningful()
        {
            if !reopened {
                self.checkpoint();
            }
            self.done.push(drawing);
        }
    }

    /// Remembers the current state for undo; a new change drops redo.
    fn checkpoint(&mut self) {
        self.undo_stack.push(self.done.clone());
        self.redo_stack.clear();
    }

    /// A shape is being dragged out (typing text doesn't count).
    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some() && !self.is_editing_text()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.drawing = None;
        match self.undo_stack.pop() {
            Some(previous) => {
                self.redo_stack
                    .push(std::mem::replace(&mut self.done, previous));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo_stack.pop() {
            Some(next) => {
                self.undo_stack
                    .push(std::mem::replace(&mut self.done, next));
                true
            }
            None => false,
        }
    }

    /// The topmost finished shape under `p`: near its stroke (rectangles,
    /// ellipses, lines, arrows, pen) or inside its box (text).
    pub fn hit(&self, p: Pos2) -> Option<usize> {
        self.done.iter().rposition(|a| a.hit(p))
    }

    /// Takes shape `index` away, as one undo step.
    pub fn remove(&mut self, index: usize) {
        if index < self.done.len() {
            self.finish();
            self.checkpoint();
            self.done.remove(index);
        }
    }

    /// Starts moving shape `index`; the move is one undo step.
    pub fn begin_move(&mut self, index: usize) {
        if index < self.done.len() {
            self.checkpoint();
        }
    }

    /// Ends a move started with `begin_move`; one that went nowhere leaves
    /// no undo step behind.
    pub fn end_move(&mut self, moved: bool) {
        if !moved && let Some(before) = self.undo_stack.pop() {
            debug_assert_eq!(before, self.done);
        }
    }

    /// Bends (or straightens, with `None`) line or arrow `index`.
    pub fn set_bend(&mut self, index: usize, bend: Option<Pos2>) {
        if let Some(a) = self.done.get_mut(index) {
            a.bend = bend;
        }
    }

    /// Changes the ends of line or arrow `index`.
    pub fn set_ends(&mut self, index: usize, from: Pos2, to: Pos2) {
        if let Some(a) = self.done.get_mut(index)
            && let Shape::Line(a0, b0) | Shape::Arrow(a0, b0) = &mut a.shape
        {
            *a0 = from;
            *b0 = to;
        }
    }

    /// Finished shape `index`.
    pub fn get(&self, index: usize) -> Option<&Annotation> {
        self.done.get(index)
    }

    /// The label of shape `index` (a rectangle, ellipse, line or arrow),
    /// for typing into.
    pub fn label_mut(&mut self, index: usize) -> Option<&mut String> {
        self.done
            .get_mut(index)
            .filter(|a| a.label_anchor().is_some())
            .map(|a| &mut a.label)
    }

    /// Gives shape `index` a new style (while its label is being typed).
    pub fn restyle(&mut self, index: usize, style: Style) {
        if let Some(a) = self.done.get_mut(index) {
            a.style = style;
        }
    }

    /// Gives the text being typed a new color and size.
    pub fn restyle_drawing(&mut self, style: Style) {
        if let Some(a) = self.drawing.as_mut()
            && let Shape::Text { size, .. } = &mut a.shape
        {
            *size = text_size(style.width);
            a.style = style;
        }
    }

    /// Takes an undo step now (before an edit made through `label_mut`,
    /// `set_ends` or `set_bend`).
    pub fn begin_edit(&mut self) {
        self.checkpoint();
    }

    pub fn move_by(&mut self, index: usize, d: Vec2) {
        if let Some(a) = self.done.get_mut(index) {
            a.translate(d);
        }
    }

    /// The bounds of shape `index` (for highlighting it), in desktop pixels.
    pub fn bounds(&self, index: usize) -> Option<egui::Rect> {
        self.done.get(index).map(Annotation::bounds)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.done.is_empty() && self.drawing.is_none()
    }

    /// Moves every shape (the selection was moved), history included.
    pub fn translate(&mut self, d: Vec2) {
        self.done
            .iter_mut()
            .chain(self.undo_stack.iter_mut().flatten())
            .chain(self.redo_stack.iter_mut().flatten())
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

/// The point at `t` on the quadratic Bézier from `a` through control `c` to
/// `b`.
pub fn curve_point(a: Pos2, c: Pos2, b: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    (a.to_vec2() * (u * u) + c.to_vec2() * (2.0 * u * t) + b.to_vec2() * (t * t)).to_pos2()
}

/// The control point that makes the curve from `a` to `b` pass through `m`
/// at its middle.
pub fn bend_through(a: Pos2, b: Pos2, m: Pos2) -> Pos2 {
    (m.to_vec2() * 2.0 - (a.to_vec2() + b.to_vec2()) * 0.5).to_pos2()
}

/// Font size of an arrow's label, a bit smaller than free text.
pub fn label_size(width: f32) -> f32 {
    text_size(width) * 0.7
}

/// `path` without the parts inside `hole`, as the pieces that remain.
pub fn cut_out(path: &[Pos2], hole: egui::Rect) -> Vec<Vec<Pos2>> {
    let mut pieces = Vec::new();
    let mut current: Vec<Pos2> = Vec::new();
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        if current.is_empty() {
            current.push(a);
        }
        match inside_span(a, b, hole) {
            None => current.push(b),
            Some((t0, t1)) => {
                if t0 > 0.0 {
                    current.push(a.lerp(b, t0));
                }
                if current.len() >= 2 {
                    pieces.push(std::mem::take(&mut current));
                }
                current.clear();
                if t1 < 1.0 {
                    current = vec![a.lerp(b, t1), b];
                }
            }
        }
    }
    if current.len() >= 2 {
        pieces.push(current);
    }
    pieces
}

/// The part of segment `a`-`b` inside `r`, as parameters `t0 < t1` along it
/// (Liang–Barsky); `None` when it misses `r`.
fn inside_span(a: Pos2, b: Pos2, r: egui::Rect) -> Option<(f32, f32)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, q) in [
        (-d.x, a.x - r.min.x),
        (d.x, r.max.x - a.x),
        (-d.y, a.y - r.min.y),
        (d.y, r.max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 < t1).then_some((t0, t1))
}

/// The far corner of a square from `a` towards `p`.
fn square_corner(a: Pos2, p: Pos2) -> Pos2 {
    let d = p - a;
    let side = d.x.abs().max(d.y.abs());
    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    a + Vec2::new(sign(d.x) * side, sign(d.y) * side)
}

/// `p` moved onto the nearest 45° direction from `a`, keeping the length.
pub(crate) fn snap_45(a: Pos2, p: Pos2) -> Pos2 {
    let d = p - a;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    a + Vec2::new(angle.cos(), angle.sin()) * d.length()
}

/// The distance from `p` to the segment `a`-`b`.
fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 {
        ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

/// A smooth version of a pen stroke, keeping its first and last points:
/// two moving-average passes take out hand shake, then three passes of
/// Chaikin's corner cutting round off what's left.
pub fn smooth_points(points: &[Pos2]) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = points.to_vec();
    for _ in 0..2 {
        out = moving_average(&out, 2);
    }
    for _ in 0..3 {
        let mut next = Vec::with_capacity(out.len() * 2);
        next.push(out[0]);
        for pair in out.windows(2) {
            next.push(pair[0].lerp(pair[1], 0.25));
            next.push(pair[0].lerp(pair[1], 0.75));
        }
        next.push(out[out.len() - 1]);
        out = next;
    }
    out
}

/// Each inner point averaged with up to `radius` neighbours on each side;
/// the ends stay put.
fn moving_average(points: &[Pos2], radius: usize) -> Vec<Pos2> {
    let last = points.len() - 1;
    (0..points.len())
        .map(|i| {
            if i == 0 || i == last {
                return points[i];
            }
            let r = radius.min(i).min(last - i);
            let window = &points[i - r..=i + r];
            let sum = window.iter().fold(Vec2::ZERO, |acc, p| acc + p.to_vec2());
            (sum / window.len() as f32).to_pos2()
        })
        .collect()
}

/// Font size (pixels) for text, following the stroke width: 20, 30 and 44
/// for the built-in thin, medium and thick widths, and on the lines through
/// them for any other width.
pub fn text_size(width: f32) -> f32 {
    const POINTS: [(f32, f32); 3] = [(3.0, 20.0), (6.0, 30.0), (10.0, 44.0)];
    let [(w0, s0), (w1, s1), (w2, s2)] = POINTS;
    let size = if width <= w1 {
        s0 + (width - w0) * (s1 - s0) / (w1 - w0)
    } else {
        s1 + (width - w1) * (s2 - s1) / (w2 - w1)
    };
    size.max(8.0)
}

/// How wide the head is on each side of the shaft, relative to its length
/// (about a 20° half-angle at the tip).
const HEAD_SPREAD: f32 = 0.36;

/// The arrow head at the tip `b` of an arrow from `a`: a slim, solid
/// triangle (tip, left, right). `None` when the arrow has no length.
pub fn arrow_head(a: Pos2, b: Pos2, width: f32) -> Option<[Pos2; 3]> {
    let dir = (b - a).normalized();
    if !dir.is_finite() || a.distance(b) < f32::EPSILON {
        return None;
    }
    let length = head_length(width);
    let base = b - dir * length;
    let side = dir.rot90() * length * HEAD_SPREAD;
    Some([b, base + side, base - side])
}

/// Where an arrow's shaft ends (inside the head) so its round cap never
/// pokes past the slim tip.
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
    fn default_style_is_medium_purple() {
        assert_eq!(Style::default().color, PALETTE[0]);
        assert_eq!(Style::default().width, WIDTHS[1]);
    }

    #[test]
    fn styles_round_trip_through_plain_values() {
        let style = Style::from_parts([34, 197, 94], WIDTHS[2]);
        assert_eq!(style.color, PALETTE[4]);
        assert_eq!((style.rgb(), style.width), ([34, 197, 94], WIDTHS[2]));
    }

    #[test]
    fn unusable_widths_fall_back_to_medium() {
        assert_eq!(Style::from_parts([1, 2, 3], 0.0).width, WIDTHS[1]);
        assert_eq!(Style::from_parts([1, 2, 3], f32::NAN).width, WIDTHS[1]);
        assert_eq!(Style::from_parts([1, 2, 3], 500.0).width, WIDTHS[1]);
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
    fn arrow_heads_are_solid_triangles_with_a_straight_base() {
        let [_, left, right] = arrow_head(pos2(0., 0.), pos2(100., 0.), 6.0).unwrap();
        assert!((left.x - right.x).abs() < 1e-4);
    }

    #[test]
    fn arrow_heads_are_pointy() {
        let [tip, left, _] = arrow_head(pos2(0., 0.), pos2(100., 0.), 6.0).unwrap();
        let half_angle = (left.y.abs() / (tip.x - left.x)).atan().to_degrees();
        assert!(half_angle < 22.0, "half angle {half_angle}");
    }

    #[test]
    fn arrow_heads_are_at_least_18_px_and_five_times_the_width() {
        let [tip, left, _] = arrow_head(pos2(0., 0.), pos2(100., 0.), 2.0).unwrap();
        assert!((tip.x - left.x - 18.0).abs() < 1e-3);
        let [tip, left, _] = arrow_head(pos2(0., 0.), pos2(200., 0.), 10.0).unwrap();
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
    fn placed_text_can_be_reopened_for_editing() {
        let mut a = Annotations::default();
        a.begin_text(pos2(10., 10.), style());
        a.editing_text_mut().unwrap().push_str("Oi");
        a.finish();
        draw(&mut a, Tool::Arrow, &[(0., 100.), (50., 100.)]);
        assert!(!a.reopen_text(1), "an arrow is not text");
        assert!(a.reopen_text(0));
        assert!(a.is_editing_text());
        a.editing_text_mut().unwrap().push('!');
        a.finish();
        let texts: Vec<_> = a
            .iter()
            .filter_map(|x| match &x.shape {
                Shape::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["Oi!".to_string()]);
        assert!(a.undo());
        let Shape::Text { text, .. } = &a.iter().next().unwrap().shape else {
            panic!()
        };
        assert_eq!(text, "Oi");
    }

    #[test]
    fn text_size_follows_the_width_choice() {
        assert_eq!(WIDTHS.map(text_size), [20.0, 30.0, 44.0]);
    }

    #[test]
    fn text_size_follows_any_width_smoothly() {
        assert_eq!(text_size(4.5), 25.0);
        assert_eq!(text_size(8.0), 37.0);
        // Thinner and thicker than the built-in widths keep the nearest slope.
        assert!((text_size(1.0) - 40.0 / 3.0).abs() < 1e-4);
        assert_eq!(text_size(20.0), 79.0);
    }

    #[test]
    fn the_custom_style_is_told_apart_from_the_built_in_one() {
        let mut custom = Custom::default();
        let teal = Color32::from_rgb(20, 184, 166);
        let palette = Palette::default();
        assert!(!custom.is_color(teal, &palette));
        custom.set_color(teal);
        assert!(custom.is_color(teal, &palette));
        custom.set_color(PALETTE[2]);
        assert!(
            !custom.is_color(PALETTE[2], &palette),
            "a built-in color stays built-in"
        );
        custom.set_width(13.4);
        assert_eq!(custom.width, Some(13.0));
        assert!(custom.is_width(13.0));
        custom.set_width(WIDTHS[0]);
        assert!(!custom.is_width(WIDTHS[0]));
    }

    #[test]
    fn recent_colors_keep_the_newest_first_once_each() {
        let mut custom = Custom::default();
        assert_eq!(custom.recent_colors().count(), 0);
        let grey = |v| Color32::from_rgb(v, v, v);
        for v in 1..=3 {
            custom.remember(grey(v));
        }
        custom.remember(grey(1));
        let recent: Vec<_> = custom.recent_colors().collect();
        assert_eq!(recent, [grey(1), grey(3), grey(2)]);
        for v in 10..20 {
            custom.remember(grey(v));
        }
        let recent: Vec<_> = custom.recent_colors().collect();
        assert_eq!(recent, (12..20).rev().map(grey).collect::<Vec<_>>());
    }

    #[test]
    fn a_palette_keeps_between_one_and_the_most_colors() {
        let mut palette = Palette::default();
        assert_eq!(palette.colors(), PALETTE);
        let teal = Color32::from_rgb(20, 184, 166);
        palette.set(1, teal);
        assert_eq!(palette.colors()[1], teal);
        assert!(!palette.is_crowded());
        while palette.add(teal) {}
        assert_eq!(palette.len(), MAX_COLORS);
        assert!(palette.is_crowded() && !palette.can_add());
        for _ in 0..MAX_COLORS + 3 {
            palette.remove(0);
        }
        assert_eq!(palette.len(), 1, "the last color stays");
        palette.remove(7);
        assert_eq!(palette.len(), 1);
    }

    #[test]
    fn a_palette_comes_from_a_usable_number_of_colors() {
        assert_eq!(
            Palette::from_rgb(&[[1, 2, 3]]).map(|p| p.to_rgb()),
            Some(vec![[1, 2, 3]])
        );
        assert_eq!(Palette::from_rgb(&[]), None);
        assert_eq!(Palette::from_rgb(&[[0, 0, 0]; MAX_COLORS + 1]), None);
        assert_eq!(Palette::default().to_rgb().len(), PALETTE.len());
    }

    #[test]
    fn the_custom_width_is_kept_in_a_usable_range() {
        let mut custom = Custom::default();
        custom.set_width(0.2);
        assert_eq!(custom.width, Some(MIN_WIDTH));
        custom.set_width(300.0);
        assert_eq!(custom.width, Some(MAX_WIDTH));
    }

    #[test]
    fn pen_jitter_is_smoothed_out() {
        // A straight stroke drawn with a shaky hand: ±2 px zigzag.
        let shaky: Vec<_> = (0..40)
            .map(|i| pos2(i as f32 * 4.0, if i % 2 == 0 { 2.0 } else { -2.0 }))
            .collect();
        let smooth = smooth_points(&shaky);
        assert_eq!(smooth.first(), shaky.first());
        assert_eq!(smooth.last(), shaky.last());
        let middle = &smooth[smooth.len() / 10..smooth.len() * 9 / 10];
        let worst = middle.iter().map(|p| p.y.abs()).fold(0.0, f32::max);
        assert!(worst < 0.5, "still {worst} px of wobble");
    }

    fn arrow_at_y(y: f32) -> Annotations {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Arrow, &[(0., y), (100., y)]);
        a
    }

    #[test]
    fn hits_find_the_shape_under_the_pointer() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Arrow, &[(0., 0.), (100., 0.)]);
        draw(&mut a, Tool::Rect, &[(200., 0.), (300., 100.)]);
        draw(&mut a, Tool::Ellipse, &[(400., 0.), (500., 100.)]);
        draw(&mut a, Tool::Pen, &[(600., 0.), (650., 50.), (700., 0.)]);
        assert_eq!(a.hit(pos2(50., 4.)), Some(0));
        assert_eq!(a.hit(pos2(50., 30.)), None);
        assert_eq!(a.hit(pos2(200., 50.)), Some(1)); // on the rectangle's edge
        assert_eq!(a.hit(pos2(250., 50.)), None); // inside it: not the stroke
        assert_eq!(a.hit(pos2(450., 1.)), Some(2)); // top of the ellipse
        assert_eq!(a.hit(pos2(450., 50.)), None);
        assert_eq!(a.hit(pos2(625., 25.)), Some(3));
    }

    #[test]
    fn hits_prefer_the_shape_on_top() {
        let mut a = arrow_at_y(0.);
        draw(&mut a, Tool::Line, &[(0., 0.), (100., 0.)]);
        assert_eq!(a.hit(pos2(50., 0.)), Some(1));
    }

    #[test]
    fn text_is_hit_anywhere_in_its_box() {
        let mut a = Annotations::default();
        a.begin_text(pos2(10., 10.), style());
        a.editing_text_mut().unwrap().push_str("Hello");
        a.finish();
        assert_eq!(a.hit(pos2(30., 25.)), Some(0));
        assert_eq!(a.hit(pos2(400., 25.)), None);
    }

    #[test]
    fn a_moved_shape_can_be_moved_back_with_undo() {
        let mut a = arrow_at_y(0.);
        a.begin_move(0);
        a.move_by(0, vec2(10., 20.));
        a.move_by(0, vec2(5., 0.));
        assert_eq!(
            a.iter().next().unwrap().shape,
            Shape::Arrow(pos2(15., 20.), pos2(115., 20.))
        );
        assert!(a.undo());
        assert_eq!(
            a.iter().next().unwrap().shape,
            Shape::Arrow(pos2(0., 0.), pos2(100., 0.))
        );
        assert!(a.redo());
        assert_eq!(
            a.iter().next().unwrap().shape,
            Shape::Arrow(pos2(15., 20.), pos2(115., 20.))
        );
        // Undo once more removes the arrow itself.
        assert!(a.undo());
        assert!(a.undo());
        assert!(a.is_empty());
    }

    #[test]
    fn bending_makes_the_curve_pass_through_the_dragged_point() {
        let (a, b, m) = (pos2(0., 0.), pos2(100., 0.), pos2(50., 40.));
        let c = bend_through(a, b, m);
        assert!(curve_point(a, c, b, 0.5).distance(m) < 1e-3);
        let mut arrow = Annotation::new(Shape::Arrow(a, b), style());
        assert_eq!(arrow.mid(), Some(pos2(50., 0.)));
        arrow.bend = Some(c);
        assert!(arrow.mid().unwrap().distance(m) < 1e-3);
    }

    #[test]
    fn curved_arrows_are_hit_along_the_curve() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Arrow, &[(0., 0.), (100., 0.)]);
        a.set_bend(
            0,
            Some(bend_through(pos2(0., 0.), pos2(100., 0.), pos2(50., 40.))),
        );
        assert_eq!(a.hit(pos2(50., 40.)), Some(0));
        assert_eq!(
            a.hit(pos2(50., 0.)),
            None,
            "the straight line is no longer there"
        );
    }

    #[test]
    fn arrow_shafts_end_inside_the_head_straight_or_curved() {
        let mut arrow = Annotation::new(Shape::Arrow(pos2(0., 0.), pos2(100., 0.)), style());
        let back = head_length(style().width) * 0.6;
        let shaft = arrow.shaft();
        assert_eq!(shaft.len(), 2);
        assert!((shaft[1].distance(pos2(100., 0.)) - back).abs() < 1e-3);
        arrow.bend = Some(pos2(50., 80.));
        let shaft = arrow.shaft();
        assert!(shaft.len() > 2);
        assert!((shaft.last().unwrap().distance(pos2(100., 0.)) - back).abs() < 1e-3);
        assert_eq!(shaft[0], pos2(0., 0.));
    }

    #[test]
    fn curved_arrow_heads_follow_the_curve() {
        let mut arrow = Annotation::new(Shape::Arrow(pos2(0., 0.), pos2(100., 0.)), style());
        arrow.bend = Some(pos2(100., 100.));
        let [tip, left, right] = arrow.head().unwrap();
        assert_eq!(tip, pos2(100., 0.));
        // Coming from straight below: the head's base sits below the tip.
        assert!(left.y > 0.0 && right.y > 0.0);
    }

    #[test]
    fn a_curved_arrow_head_lines_up_with_the_stroke_entering_it() {
        // A tight bend near the tip: the tangent at the tip alone points
        // the head well off the stroke that runs into it.
        let mut arrow = Annotation::new(Shape::Arrow(pos2(300., 200.), pos2(0., 0.)), style());
        arrow.bend = Some(pos2(40., 160.));
        let [tip, left, right] = arrow.head().unwrap();
        let base = left.lerp(right, 0.5);
        let axis = (tip - base).normalized();
        // Where the curve is one head length from the tip.
        let length = tip.distance(base);
        let path = arrow.path();
        let entry = path
            .iter()
            .rev()
            .find(|p| p.distance(tip) >= length)
            .copied()
            .unwrap();
        let chord = (tip - entry).normalized();
        assert!(axis.dot(chord) > 0.995, "{axis:?} vs {chord:?}");
        // The shaft ends on that axis, inside the head.
        let end = *arrow.shaft().last().unwrap();
        let along = (tip - end).normalized();
        assert!(along.dot(axis) > 0.999, "{along:?} vs {axis:?}");
    }

    #[test]
    fn moving_carries_the_bend_and_the_label() {
        let mut a = Annotations::default();
        draw(&mut a, Tool::Arrow, &[(0., 0.), (100., 0.)]);
        a.set_bend(0, Some(pos2(50., 80.)));
        a.translate(vec2(10., 10.));
        assert_eq!(a.iter().next().unwrap().bend, Some(pos2(60., 90.)));
    }

    fn labeled(shape: Shape, label: &str) -> Annotation {
        let mut a = Annotation::new(shape, style());
        a.label = label.into();
        a
    }

    #[test]
    fn labels_sit_in_the_middle_of_any_outline_shape() {
        let rect = labeled(Shape::Rect(pos2(0., 0.), pos2(200., 100.)), "Oi");
        assert_eq!(rect.label_box().unwrap().center(), pos2(100., 50.));
        let ellipse = labeled(Shape::Ellipse(pos2(0., 0.), pos2(200., 100.)), "Oi");
        assert_eq!(ellipse.label_box().unwrap().center(), pos2(100., 50.));
        let line = labeled(Shape::Line(pos2(0., 0.), pos2(200., 0.)), "Oi");
        assert_eq!(line.label_box().unwrap().center(), pos2(100., 0.));
        assert!(
            labeled(Shape::Pen(vec![pos2(0., 0.), pos2(9., 9.)]), "Oi")
                .label_box()
                .is_none()
        );
    }

    #[test]
    fn cutting_a_hole_splits_a_path_around_it() {
        let hole = egui::Rect::from_min_max(pos2(40., -10.), pos2(60., 10.));
        let pieces = cut_out(&[pos2(0., 0.), pos2(100., 0.)], hole);
        let close = |got: &[Pos2], want: &[Pos2]| {
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| g.distance(*w) < 1e-3)
        };
        assert_eq!(pieces.len(), 2);
        assert!(
            close(&pieces[0], &[pos2(0., 0.), pos2(40., 0.)]),
            "{pieces:?}"
        );
        assert!(
            close(&pieces[1], &[pos2(60., 0.), pos2(100., 0.)]),
            "{pieces:?}"
        );
        let away = cut_out(&[pos2(0., 50.), pos2(100., 50.)], hole);
        assert_eq!(away, vec![vec![pos2(0., 50.), pos2(100., 50.)]]);
    }

    #[test]
    fn a_labeled_arrow_breaks_around_its_text() {
        let arrow = labeled(Shape::Arrow(pos2(0., 0.), pos2(400., 0.)), "texto");
        let pieces = arrow.stroke_pieces();
        assert_eq!(pieces.len(), 2);
        let hole = arrow.label_box().unwrap();
        for piece in &pieces {
            for w in piece.windows(2) {
                assert!(!hole.shrink(0.01).contains(w[0].lerp(w[1], 0.5)));
            }
        }
        assert_eq!(
            labeled(Shape::Arrow(pos2(0., 0.), pos2(400., 0.)), "")
                .stroke_pieces()
                .len(),
            1
        );
    }

    #[test]
    fn arrow_shafts_stop_at_the_head() {
        let end = arrow_shaft_end(pos2(0., 0.), pos2(100., 0.), 6.0);
        assert!(end.x < 100. && end.x > 50.);
        assert_eq!(end.y, 0.);
    }
}
