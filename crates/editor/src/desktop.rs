//! The selection across the whole desktop. Monitors are rectangles in global
//! physical pixels (the virtual desktop); a selection can span several of
//! them. Every overlay window feeds its pointer input here and paints only
//! the part that falls on its monitor.

use crate::anim::Tween;
use crate::annotation::{
    Annotation, Annotations, Custom, Palette, Shape, Style, Tool, WIDTHS, bend_through, label_size,
    snap_45,
};
use crate::edit_bar::Toolbar;
use crate::keys::Keymap;
use crate::options::EnterAction;
pub use crate::overlay_ui::CaptureMode;
use crate::recording::compose::OutputFormat;
use egui::{Pos2, Rect, Vec2, pos2};

/// Drags narrower or shorter than this (in pixels) are accidental clicks.
pub const MIN_SELECTION_PX: f32 = 4.0;
/// How long a monitor takes to light up or dim down.
const LIT_TIME: f32 = 0.15;

/// How close (in pixels) the pointer must be to grab a line's handle.
const HANDLE_REACH: f32 = 12.0;

/// A control point of the picked line or arrow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Start,
    /// Dragging it bends the line through the pointer.
    Middle,
    End,
}

/// A recording in progress over the selection: on which monitor, whether
/// it is paused, how much has been recorded so far, and what Save and Copy
/// would make of it now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recording {
    pub monitor: usize,
    pub paused: bool,
    pub elapsed: std::time::Duration,
    pub format: OutputFormat,
}

/// How the drawing under the pointer can be edited, for the hint shown
/// over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditHint {
    /// Its text opens with one click (the text tool on text, the step tool
    /// on a step).
    Click,
    DoubleClick,
    /// A shape without text yet: a double click writes in it.
    AddText,
}

impl EditHint {
    pub fn text(self) -> &'static str {
        match self {
            Self::Click => "Click to edit",
            Self::DoubleClick => "Double-click to edit",
            Self::AddText => "Double-click to add text",
        }
    }
}

/// A rectangle on the desktop in whole physical pixels; may be negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeskRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl DeskRect {
    /// The smallest pixel rectangle covering `r` (rounded outward).
    pub fn covering(r: Rect) -> Self {
        // Converting points back to pixels at fractional scales (175%, 350%)
        // leaves noise like 20.0001; that is pixel 20, not 21.
        let snap = |v: f32| {
            if (v - v.round()).abs() < 1e-3 {
                v.round()
            } else {
                v
            }
        };
        let (x0, y0) = (snap(r.min.x).floor(), snap(r.min.y).floor());
        let (x1, y1) = (snap(r.max.x).ceil(), snap(r.max.y).ceil());
        Self {
            x: x0 as i32,
            y: y0 as i32,
            w: (x1 - x0).max(0.0) as u32,
            h: (y1 - y0).max(0.0) as u32,
        }
    }
}

/// The selection state shared by every overlay, in global physical pixels.
#[derive(Debug, Clone)]
pub struct Desktop {
    monitors: Vec<Rect>,
    bounds: Rect,
    mode: CaptureMode,
    /// Last pointer position and the monitor whose window reported it.
    pointer: Option<(usize, Pos2)>,
    /// Screen mode: the monitor last under the pointer (kept over gaps).
    hovered: Option<usize>,
    /// A rectangle being dragged: start and current corner.
    drag: Option<(Pos2, Pos2)>,
    /// Moving the selection: where it is held, from its top-left.
    moving: Option<Vec2>,
    selected: Option<Rect>,
    highlight: Option<Tween<Rect>>,
    /// The active drawing tool, the style of new drawings, and the drawings.
    tool: Tool,
    style: Style,
    /// The colors offered, as the user arranged them.
    palette: Palette,
    /// The editing bar's buttons, as the user arranged them.
    toolbar: Toolbar,
    /// What Enter does, for the hints.
    enter_action: EnterAction,
    /// The recording in progress, if any.
    recording: Option<Recording>,
    /// The shortcuts.
    keymap: Keymap,
    /// Show the magnifier while selecting.
    magnifier: bool,
    /// The user's own color and width, and the recent colors.
    custom: Custom,
    annotations: Annotations,
    /// Shift is held: squares, circles, 45° lines.
    constrain: bool,
    /// A drawing being dragged with the move tool: its index, where the
    /// pointer was last, and where the drag started.
    moving_shape: Option<(usize, Pos2, Pos2)>,
    /// The drawing last clicked with the move tool; lines and arrows show
    /// their handles.
    picked: Option<usize>,
    /// A handle being dragged: the drawing, which handle, where the drag
    /// started, and where the handle was then.
    dragging_handle: Option<(usize, Handle, Pos2, Pos2)>,
    /// An arrow whose label is being typed, and its label before.
    editing_label: Option<(usize, Annotation)>,
    /// Show the hint under the mode bar (a setting).
    show_hints: bool,
    /// The monitor showing the mode bar and hint: where PrintScreen was
    /// pressed (the cursor's monitor), else the first one.
    controls: usize,
    /// Per monitor: 1 when undimmed in Screen / All screens mode, 0 dimmed.
    lit: Vec<Tween<f32>>,
    revision: u64,
}

impl Desktop {
    /// `cursor` (global) picks the monitor Screen mode highlights at first.
    pub fn new(monitors: Vec<Rect>, mode: CaptureMode, cursor: Option<Pos2>) -> Self {
        let bounds = monitors
            .iter()
            .copied()
            .reduce(|a, b| a.union(b))
            .unwrap_or(Rect::NOTHING);
        let hovered = cursor.and_then(|c| monitors.iter().position(|m| m.contains(c)));
        let lit = vec![Tween::new(0.0); monitors.len()];
        Self {
            monitors,
            bounds,
            mode,
            pointer: None,
            hovered,
            drag: None,
            moving: None,
            selected: None,
            highlight: None,
            controls: hovered.unwrap_or(0),
            tool: Tool::default(),
            style: Style::default(),
            palette: Palette::default(),
            toolbar: Toolbar::default(),
            enter_action: EnterAction::default(),
            recording: None,
            keymap: Keymap::default(),
            magnifier: false,
            custom: Custom::default(),
            annotations: Annotations::default(),
            constrain: false,
            moving_shape: None,
            picked: None,
            dragging_handle: None,
            editing_label: None,
            show_hints: true,
            lit,
            revision: 0,
        }
    }

    /// Same as `new`, from `(x, y, width, height)` monitor rectangles and a
    /// cursor position in physical pixels.
    pub fn from_pixels(
        monitors: &[(i32, i32, u32, u32)],
        mode: CaptureMode,
        cursor: Option<(i32, i32)>,
    ) -> Self {
        let rects = monitors
            .iter()
            .map(|&(x, y, w, h)| {
                Rect::from_min_size(pos2(x as f32, y as f32), Vec2::new(w as f32, h as f32))
            })
            .collect();
        Self::new(rects, mode, cursor.map(|(x, y)| pos2(x as f32, y as f32)))
    }

    pub fn show_hints(&self) -> bool {
        self.show_hints
    }

    pub fn set_show_hints(&mut self, on: bool) {
        self.show_hints = on;
        self.changed();
    }

    pub fn controls_monitor(&self) -> usize {
        self.controls
    }

    pub fn monitors(&self) -> &[Rect] {
        &self.monitors
    }

    pub fn mode(&self) -> CaptureMode {
        self.mode
    }

    /// Bumped on every change, so every overlay knows to redraw.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn set_mode(&mut self, mode: CaptureMode) {
        self.mode = mode;
        self.clear();
    }

    /// Drops the selection and any drag or move.
    pub fn clear(&mut self) {
        self.drag = None;
        self.moving = None;
        self.selected = None;
        self.annotations.clear();
        self.forget_picked();
        self.changed();
    }

    /// Drops the picked drawing and anything in progress on it (its index
    /// may no longer be valid).
    fn forget_picked(&mut self) {
        self.picked = None;
        self.dragging_handle = None;
        self.editing_label = None;
    }

    /// The handles of the picked line or arrow: start, middle, end.
    pub fn handles(&self) -> Vec<(Handle, Pos2)> {
        let Some(a) = self.picked.and_then(|i| self.annotations.get(i)) else {
            return Vec::new();
        };
        match (a.ends(), a.mid()) {
            (Some((from, to)), Some(mid)) => vec![
                (Handle::Start, from),
                (Handle::Middle, mid),
                (Handle::End, to),
            ],
            _ => Vec::new(),
        }
    }

    /// The picked line's handle near `p`, if any.
    pub fn handle_at(&self, p: Pos2) -> Option<Handle> {
        self.handles()
            .into_iter()
            .map(|(h, at)| (h, at.distance(p)))
            .filter(|(_, d)| *d <= HANDLE_REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(h, _)| h)
    }

    /// Moves handle `handle` of line or arrow `index` to `p` (kept inside the
    /// selection, like the drawings).
    fn drag_handle_to(&mut self, index: usize, handle: Handle, p: Pos2) {
        let p = self.clamp_to_selection(p);
        let Some((from, to)) = self.annotations.get(index).and_then(|a| a.ends()) else {
            return;
        };
        match handle {
            Handle::Start => {
                let p = if self.constrain { snap_45(to, p) } else { p };
                self.annotations.set_ends(index, p, to);
            }
            Handle::End => {
                let p = if self.constrain { snap_45(from, p) } else { p };
                self.annotations.set_ends(index, from, p);
            }
            Handle::Middle => self
                .annotations
                .set_bend(index, Some(bend_through(from, to, p))),
        }
    }

    /// The arrow whose label is being typed.
    pub fn editing_label(&self) -> Option<usize> {
        self.editing_label.as_ref().map(|(i, _)| *i)
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        if tool != Tool::Move {
            self.picked = None;
        }
        self.tool = tool;
        self.changed();
    }

    /// Whether Shift is held (squares, circles, 45° lines); reshapes the
    /// drawing in progress right away.
    pub fn set_constrain(&mut self, on: bool) {
        if self.constrain == on {
            return;
        }
        self.constrain = on;
        if self.annotations.is_drawing()
            && let Some((_, p)) = self.pointer
        {
            let p = self.clamp_to_selection(p);
            self.annotations.extend_constrained(p, on);
        }
        self.changed();
    }

    pub fn is_editing_text(&self) -> bool {
        self.annotations.is_editing_text() || self.editing_label.is_some()
    }

    /// The text being typed (free text or an arrow's label), to edit in place.
    pub fn editing_text_mut(&mut self) -> Option<&mut String> {
        self.changed();
        match self.editing_label {
            Some((index, _)) => self.annotations.label_mut(index),
            None => self.annotations.editing_text_mut(),
        }
    }

    /// Where the text being typed starts (its top-left), its font size and
    /// its color. An arrow's label is centered on the arrow.
    pub fn editing_text(&self) -> Option<(Pos2, f32, egui::Color32)> {
        if let Some((index, _)) = &self.editing_label {
            let shape = self.annotations.get(*index)?;
            let size = label_size(shape.style.width);
            let text = crate::render::text_bounds(Pos2::ZERO, &shape.label, size);
            let anchor = shape.label_anchor()?;
            let top_left = match shape.shape {
                // A step's explanation starts at its anchor.
                Shape::Step { .. } => anchor - egui::vec2(-size * 0.25, text.height() / 2.0),
                _ => anchor - egui::vec2(text.width().max(size * 0.6), text.height()) / 2.0,
            };
            return Some((top_left, size, shape.style.color));
        }
        self.annotations.iter().last().and_then(|a| match &a.shape {
            Shape::Text { pos, size, .. } if self.annotations.is_editing_text() => {
                Some((*pos, *size, a.style.color))
            }
            _ => None,
        })
    }

    /// Keeps the text being typed (free text is dropped if empty).
    pub fn commit_text(&mut self) {
        if let Some((index, before)) = self.editing_label.take() {
            let unchanged = self.annotations.get(index) == Some(&before);
            self.annotations.end_move(!unchanged);
            self.changed();
        } else if self.annotations.is_editing_text() {
            self.annotations.finish();
            self.changed();
        }
    }

    pub fn style(&self) -> Style {
        self.style
    }

    /// Sets the style for new drawings (e.g. the one used last time).
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
        self.changed();
    }

    /// Draws in `color` from now on, and recolors what is being typed (a
    /// label, a step's explanation or text).
    pub fn set_color(&mut self, color: egui::Color32) {
        self.style.color = color;
        self.restyle_typing();
        self.changed();
    }

    /// Draws `width` thick from now on, and resizes what is being typed.
    pub fn set_width(&mut self, width: f32) {
        self.style.width = width;
        self.restyle_typing();
        self.changed();
    }

    /// Moves to the next thicker (`up`) or thinner width on offer: the
    /// preset ones and the custom one. False when there is none that way.
    pub fn step_width(&mut self, up: bool) -> bool {
        let now = self.style.width;
        let offered = WIDTHS.into_iter().chain(self.custom.width);
        let next = if up {
            offered.filter(|w| *w > now).min_by(f32::total_cmp)
        } else {
            offered.filter(|w| *w < now).max_by(f32::total_cmp)
        };
        match next {
            Some(width) => {
                self.set_width(width);
                true
            }
            None => false,
        }
    }

    fn restyle_typing(&mut self) {
        match &self.editing_label {
            Some((index, _)) => self.annotations.restyle(*index, self.style),
            None => self.annotations.restyle_drawing(self.style),
        }
    }

    pub fn recording(&self) -> Option<&Recording> {
        self.recording.as_ref()
    }

    pub fn set_recording(&mut self, recording: Option<Recording>) {
        if self.recording != recording {
            self.recording = recording;
            self.changed();
        }
    }

    /// The monitor the selection lies on, when it lies on just one (only
    /// such a selection can be recorded).
    pub fn recordable_monitor(&self) -> Option<usize> {
        let sel = self.selected?;
        self.monitors.iter().position(|m| m.contains_rect(sel))
    }

    pub fn enter_action(&self) -> EnterAction {
        self.enter_action
    }

    pub fn set_enter_action(&mut self, action: EnterAction) {
        self.enter_action = action;
        self.changed();
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
        self.changed();
    }

    pub fn magnifier(&self) -> bool {
        self.magnifier
    }

    pub fn set_magnifier(&mut self, on: bool) {
        self.magnifier = on;
        self.changed();
    }

    pub fn toolbar(&self) -> &Toolbar {
        &self.toolbar
    }

    /// Arranges the bar; a tool it no longer shows is put down.
    pub fn set_toolbar(&mut self, toolbar: Toolbar) {
        self.toolbar = toolbar;
        if !self
            .toolbar
            .shows(crate::edit_bar::BarButton::Tool(self.tool))
        {
            self.tool = Tool::Move;
        }
        self.changed();
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.changed();
    }

    pub fn custom(&self) -> Custom {
        self.custom
    }

    pub fn set_custom(&mut self, custom: Custom) {
        self.custom = custom;
        self.changed();
    }

    /// Changes the custom color and draws with it.
    pub fn set_custom_color(&mut self, color: egui::Color32) {
        self.custom.set_color(color);
        self.set_color(color.to_opaque());
    }

    /// Changes the custom width and draws with it.
    pub fn set_custom_width(&mut self, width: f32) {
        self.custom.set_width(width);
        if let Some(width) = self.custom.width {
            self.set_width(width);
        }
    }

    /// Adds `color` to the color picker's recent colors.
    pub fn remember_color(&mut self, color: egui::Color32) {
        self.custom.remember(color);
        self.changed();
    }

    pub fn annotations(&self) -> &Annotations {
        &self.annotations
    }

    pub fn undo(&mut self) {
        self.forget_picked();
        if self.annotations.undo() {
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        self.forget_picked();
        if self.annotations.redo() {
            self.changed();
        }
    }

    /// Dragging, moving, or drawing.
    pub fn is_busy(&self) -> bool {
        self.is_dragging()
            || self.annotations.is_drawing()
            || self.moving_shape.is_some()
            || self.dragging_handle.is_some()
    }

    /// The drawing the move tool would grab (or is dragging).
    pub fn shape_under_pointer(&self) -> Option<usize> {
        if let Some((index, _, _)) = self.moving_shape {
            return Some(index);
        }
        if self.tool != Tool::Move || self.is_dragging() {
            return None;
        }
        self.annotations.hit(self.pointer?.1)
    }

    /// `p` kept inside the selection (drawings never leave it).
    fn clamp_to_selection(&self, p: Pos2) -> Pos2 {
        match self.selected {
            Some(sel) => pos2(
                p.x.clamp(sel.min.x, sel.max.x),
                p.y.clamp(sel.min.y, sel.max.y),
            ),
            None => p,
        }
    }

    pub fn selection(&self) -> Option<Rect> {
        self.selected
    }

    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    /// Dragging a new rectangle or moving the selection.
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.moving.is_some()
    }

    pub fn is_moving(&self) -> bool {
        self.moving.is_some()
    }

    /// The pointer moved over (or, with `None`, left) `monitor`'s window.
    pub fn pointer_moved(&mut self, monitor: usize, p: Option<Pos2>) {
        let Some(p) = p else {
            if self.pointer.is_some_and(|(m, _)| m == monitor) {
                self.pointer = None;
                self.changed();
            }
            return;
        };
        if self.pointer == Some((monitor, p)) {
            return;
        }
        self.pointer = Some((monitor, p));
        if let Some(m) = self.monitor_at(p) {
            self.hovered = Some(m);
        }
        if let Some((start, _)) = self.drag {
            self.drag = Some((start, self.clamp_point(p)));
        }
        if let Some((index, last, start)) = self.moving_shape {
            self.annotations.move_by(index, p - last);
            self.moving_shape = Some((index, p, start));
        }
        if let Some((index, handle, start, origin)) = self.dragging_handle {
            // Follow the pointer's movement, so grabbing a handle slightly
            // off-center doesn't make it jump.
            self.drag_handle_to(index, handle, origin + (p - start));
        }
        if let (Some(grab), Some(sel)) = (self.moving, self.selected) {
            let moved = self.clamp_rect(Rect::from_min_size(p - grab, sel.size()));
            self.annotations.translate(moved.min - sel.min);
            self.selected = Some(moved);
        }
        if self.annotations.is_drawing() {
            let p = self.clamp_to_selection(p);
            self.annotations.extend_constrained(p, self.constrain);
        }
        self.changed();
    }

    /// The drawing under the pointer that can be edited: its index, the part
    /// to outline (its text, when it has some) and how to edit it. Nothing
    /// while a drag or a drawing is in progress.
    pub fn editable_under_pointer(&self) -> Option<(usize, Rect, EditHint)> {
        if self.selected.is_none() || self.is_dragging() || self.annotations.is_drawing() {
            return None;
        }
        if self.moving_shape.is_some() || self.dragging_handle.is_some() {
            return None;
        }
        let p = self.pointer?.1;
        let index = self.annotations.hit(p)?;
        if self.editing_label() == Some(index) {
            return None;
        }
        let a = self.annotations.get(index)?;
        let on_label = a.label_box().filter(|r| r.contains(p));
        match &a.shape {
            Shape::Text { .. } => {
                let hint = if self.tool == Tool::Text {
                    EditHint::Click
                } else {
                    EditHint::DoubleClick
                };
                Some((index, self.annotations.bounds(index)?, hint))
            }
            Shape::Step { .. } => {
                let hint = if self.tool == Tool::Step {
                    EditHint::Click
                } else {
                    EditHint::DoubleClick
                };
                Some((index, self.annotations.bounds(index)?, hint))
            }
            Shape::Pen(_) => None,
            _ => match on_label {
                Some(label) => Some((index, label, EditHint::DoubleClick)),
                // A bare shape's stroke: only the move tool offers to write
                // in it (with drawing tools, a press there draws).
                None if self.tool == Tool::Move => {
                    let hint = if a.label.is_empty() {
                        EditHint::AddText
                    } else {
                        EditHint::DoubleClick
                    };
                    Some((index, self.annotations.bounds(index)?, hint))
                }
                None => None,
            },
        }
    }

    /// Moves the picked drawing by `d`, or else the selection (with its
    /// drawings) in Area mode, kept on the desktop; one undo step for a
    /// drawing. A recorded selection stays put. False if nothing moved.
    pub fn nudge(&mut self, d: Vec2) -> bool {
        if self.is_editing_text() || self.is_dragging() || self.annotations.is_drawing() {
            return false;
        }
        if let Some(index) = self.picked {
            self.annotations.begin_move(index);
            self.annotations.move_by(index, d);
            self.annotations.end_move(true);
            self.changed();
            return true;
        }
        let Some(sel) = self.selected else {
            return false;
        };
        if self.mode != CaptureMode::Area || self.recording.is_some() {
            return false;
        }
        let moved = self.clamp_rect(sel.translate(d));
        if moved == sel {
            return false;
        }
        self.annotations.translate(moved.min - sel.min);
        self.selected = Some(moved);
        self.changed();
        true
    }

    /// The drawing the move tool picked (Delete takes it away).
    pub fn picked(&self) -> Option<usize> {
        self.picked
    }

    /// Takes the picked drawing away; false if none is picked.
    pub fn delete_picked(&mut self) -> bool {
        if self.is_editing_text() {
            return false;
        }
        let Some(index) = self.picked else {
            return false;
        };
        self.forget_picked();
        self.annotations.remove(index);
        self.changed();
        true
    }

    /// A double click at `p`, with any tool: on text, edits it; on another
    /// drawing, types its label (a step's explanation, an arrow's label,
    /// the text in a box).
    pub fn double_click(&mut self, p: Pos2) {
        if self.annotations.is_editing_text() || self.editing_label.is_some() {
            return;
        }
        let Some(index) = self.annotations.hit(p) else {
            return;
        };
        self.moving_shape = None;
        if self.annotations.reopen_text(index) {
            self.picked = None;
        } else if self.annotations.label_mut(index).is_some()
            && let Some(before) = self.annotations.get(index).cloned()
        {
            self.annotations.begin_edit();
            self.editing_label = Some((index, before));
            self.picked = Some(index);
        }
        self.changed();
    }

    /// Primary button down at `p` (not on a toolbar or mode button).
    pub fn press(&mut self, p: Pos2) {
        // A press outside the text box (the overlay keeps presses inside it)
        // finishes the text being typed.
        if self.annotations.is_editing_text() {
            self.commit_text();
            if self.tool == Tool::Text {
                return;
            }
        }
        if self.editing_label.is_some() {
            self.commit_text();
        }
        // With the step tool, a click on a step edits its explanation...
        if self.tool == Tool::Step
            && let Some(index) = self.annotations.hit(p)
            && matches!(
                self.annotations.get(index).map(|a| &a.shape),
                Some(Shape::Step { .. })
            )
            && let Some(before) = self.annotations.get(index).cloned()
        {
            self.annotations.begin_edit();
            self.editing_label = Some((index, before));
            self.picked = None;
            self.changed();
            return;
        }
        // ...and anywhere else places the next number and starts its
        // explanation.
        if self.tool == Tool::Step && self.selected.is_some() {
            let p = self.clamp_to_selection(p);
            let index = self.annotations.add_step(p, self.style);
            self.annotations.begin_edit();
            if let Some(before) = self.annotations.get(index).cloned() {
                self.editing_label = Some((index, before));
            }
            self.picked = None;
            self.changed();
            return;
        }
        if self.tool == Tool::Text
            && self.selected.is_some()
            && let Some(index) = self.annotations.hit(p)
            && self.annotations.reopen_text(index)
        {
            self.changed();
            return;
        }
        if self.tool == Tool::Move
            && let (Some(index), Some(handle)) = (self.picked, self.handle_at(p))
            && let Some(&(_, origin)) = self.handles().iter().find(|(h, _)| *h == handle)
        {
            self.annotations.begin_edit();
            self.dragging_handle = Some((index, handle, p, origin));
            self.changed();
            return;
        }
        if self.tool == Tool::Move
            && self.selected.is_some()
            && let Some(index) = self.annotations.hit(p)
        {
            self.annotations.begin_move(index);
            self.moving_shape = Some((index, p, p));
            self.picked = Some(index);
            self.changed();
            return;
        }
        self.picked = None;
        if self.tool != Tool::Move && self.selected.is_some() {
            let p = self.clamp_to_selection(p);
            self.annotations.begin(self.tool, p, self.style);
            self.changed();
            return;
        }
        // A recording keeps its area: the selection can't be moved or
        // replaced (drawings still can, above).
        if self.recording.is_some() {
            return;
        }
        let before = self.selected;
        match self.mode {
            CaptureMode::Area => match self.selected {
                Some(sel) if sel.contains(p) => self.moving = Some(p - sel.min),
                _ => self.drag = Some((self.clamp_point(p), self.clamp_point(p))),
            },
            CaptureMode::Screen => {
                if let Some(m) = self.monitor_at(p) {
                    self.hovered = Some(m);
                    self.selected = Some(self.monitors[m]);
                }
            }
            CaptureMode::AllScreens => self.selected = Some(self.bounds),
        }
        if self.selected != before && self.moving.is_none() && self.drag.is_none() {
            self.annotations.clear();
        }
        self.changed();
    }

    /// Primary button up at `p`.
    pub fn release(&mut self, p: Pos2) {
        if let Some((index, handle, start, origin)) = self.dragging_handle.take() {
            if p != start {
                self.drag_handle_to(index, handle, origin + (p - start));
            }
            self.annotations.end_move(p != start);
            self.changed();
            return;
        }
        if let Some((index, last, start)) = self.moving_shape.take() {
            self.annotations.move_by(index, p - last);
            self.annotations.end_move(p != start);
            self.changed();
            return;
        }
        if self.annotations.is_drawing() {
            let p = self.clamp_to_selection(p);
            self.annotations.extend_constrained(p, self.constrain);
            self.annotations.finish();
            self.changed();
            return;
        }
        self.moving = None;
        if let Some((start, _)) = self.drag.take() {
            let rect = Rect::from_two_pos(start, self.clamp_point(p));
            if rect.width() >= MIN_SELECTION_PX && rect.height() >= MIN_SELECTION_PX {
                self.selected = Some(rect);
                self.annotations.clear();
            }
        }
        self.changed();
    }

    /// Primary button up where the pointer last was (for releases that
    /// arrive without a position).
    pub fn release_at_pointer(&mut self) {
        let at = self
            .drag
            .map(|(_, now)| now)
            .or(self.pointer.map(|(_, p)| p));
        match at {
            Some(p) => self.release(p),
            None => {
                self.moving = None;
                if let Some((_, last, start)) = self.moving_shape.take() {
                    self.annotations.end_move(last != start);
                }
                if self.dragging_handle.take().is_some() {
                    self.annotations.end_move(true);
                }
                self.annotations.finish();
                self.changed();
            }
        }
    }

    /// The selection to copy, in whole pixels.
    pub fn confirm(&self) -> Option<DeskRect> {
        self.selected.map(DeskRect::covering)
    }

    /// The monitor whose overlay shows the ✓/✕ toolbar: the one holding the
    /// selection's bottom-right corner, else the one it covers most.
    pub fn toolbar_monitor(&self) -> Option<usize> {
        let sel = self.selected?;
        self.monitor_at(sel.max - Vec2::splat(0.5))
            .or_else(|| self.most_covered(sel))
    }

    /// The monitor whose overlay shows the size label: the one holding the
    /// top-left corner, else the one it covers most.
    pub fn label_monitor(&self) -> Option<usize> {
        let sel = self.current_rect()?;
        self.monitor_at(sel.min).or_else(|| self.most_covered(sel))
    }

    /// The rectangle being dragged, or else the selection.
    pub fn current_rect(&self) -> Option<Rect> {
        match self.drag {
            Some((a, b)) => Some(Rect::from_two_pos(a, b)),
            None => self.selected,
        }
    }

    /// What to keep undimmed now. In Screen and All screens mode the change
    /// between monitors animates as a cross-fade of each monitor's `lit`.
    pub fn highlight(&mut self, now: f64) -> Option<Rect> {
        let screen_target = self
            .selected
            .and_then(|r| self.monitors.iter().position(|m| *m == r))
            .or(self.hovered);
        for (i, lit) in self.lit.iter_mut().enumerate() {
            let on = match self.mode {
                CaptureMode::Area => false,
                CaptureMode::Screen => screen_target == Some(i),
                CaptureMode::AllScreens => true,
            };
            lit.set(if on { 1.0 } else { 0.0 }, now, LIT_TIME);
        }

        let target = match self.mode {
            CaptureMode::Area => self.current_rect(),
            CaptureMode::Screen => self.selected.or(screen_target.map(|m| self.monitors[m])),
            CaptureMode::AllScreens => Some(self.bounds),
        };
        let Some(target) = target else {
            self.highlight = None;
            return None;
        };
        match self.highlight.as_mut() {
            // The highlight never slides: Area follows the drag, and Screen /
            // All screens show it through each monitor's lit cross-fade.
            None => self.highlight = Some(Tween::new(target)),
            Some(tween) => tween.snap(target),
        }
        self.highlight.map(|t| t.value(now))
    }

    /// How lit monitor `i` is now: 1 undimmed, 0 dimmed (Screen / All screens).
    pub fn lit(&self, i: usize, now: f64) -> f32 {
        self.lit.get(i).map_or(0.0, |t| t.value(now))
    }

    pub fn is_animating(&self, now: f64) -> bool {
        self.highlight.is_some_and(|t| t.is_animating(now))
            || self.lit.iter().any(|t| t.is_animating(now))
    }

    fn monitor_at(&self, p: Pos2) -> Option<usize> {
        self.monitors.iter().position(|m| m.contains(p))
    }

    fn most_covered(&self, r: Rect) -> Option<usize> {
        self.monitors
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.intersect(r)))
            .filter(|(_, i)| i.is_positive())
            .max_by(|a, b| a.1.area().total_cmp(&b.1.area()))
            .map(|(i, _)| i)
    }

    fn clamp_point(&self, p: Pos2) -> Pos2 {
        pos2(
            p.x.clamp(self.bounds.min.x, self.bounds.max.x),
            p.y.clamp(self.bounds.min.y, self.bounds.max.y),
        )
    }

    fn clamp_rect(&self, r: Rect) -> Rect {
        let x = r.min.x.clamp(
            self.bounds.min.x,
            (self.bounds.max.x - r.width()).max(self.bounds.min.x),
        );
        let y = r.min.y.clamp(
            self.bounds.min.y,
            (self.bounds.max.y - r.height()).max(self.bounds.min.y),
        );
        Rect::from_min_size(pos2(x, y), r.size())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{PALETTE, Shape, Tool, WIDTHS};
    use crate::desktop::Handle;
    use egui::{Rect, pos2, vec2};

    /// The user's layout: 3440x1440 main at (0,0); 1920x1080 to its left,
    /// 357 px lower.
    fn monitors() -> Vec<Rect> {
        vec![
            Rect::from_min_size(pos2(0., 0.), vec2(3440., 1440.)),
            Rect::from_min_size(pos2(-1920., 357.), vec2(1920., 1080.)),
        ]
    }

    fn desk(mode: CaptureMode) -> Desktop {
        Desktop::new(monitors(), mode, None)
    }

    fn drag(d: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
        d.pointer_moved(0, Some(pos2(from.0, from.1)));
        d.press(pos2(from.0, from.1));
        d.pointer_moved(0, Some(pos2(to.0, to.1)));
        d.release(pos2(to.0, to.1));
    }

    #[test]
    fn covering_ignores_float_noise_from_fractional_scaling() {
        // At 175% a pixel edge comes back from points as 20.0001 or 9.9999.
        let r = Rect::from_min_max(pos2(9.9999, 10.0003), pos2(30.0002, 40.0));
        assert_eq!(
            DeskRect::covering(r),
            DeskRect {
                x: 10,
                y: 10,
                w: 20,
                h: 30
            }
        );
        // Real fractions still round outward.
        let r = Rect::from_min_max(pos2(9.5, 10.0), pos2(30.2, 40.0));
        assert_eq!(
            DeskRect::covering(r),
            DeskRect {
                x: 9,
                y: 10,
                w: 22,
                h: 30
            }
        );
    }

    #[test]
    fn an_area_can_span_monitors() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-500., 600.), (300., 900.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -500,
                y: 600,
                w: 800,
                h: 300
            })
        );
    }

    #[test]
    fn a_reverse_drag_is_normalized_and_rounded_outward() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (300.6, 900.2), (-500.4, 600.7));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -501,
                y: 600,
                w: 802,
                h: 301
            })
        );
    }

    #[test]
    fn a_tiny_drag_keeps_the_previous_selection() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (1000., 1000.), (1002., 1001.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 100,
                y: 100,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn dragging_inside_the_selection_moves_it() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (150., 150.), (-1000., 650.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1050,
                y: 600,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn moving_stays_inside_the_desktop() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        drag(&mut d, (150., 150.), (99999., -99999.));
        // Desktop spans x -1920..3440, y 0..1437.
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 3240,
                y: 0,
                w: 200,
                h: 100
            })
        );
    }

    #[test]
    fn screen_mode_selects_the_monitor_clicked() {
        let mut d = desk(CaptureMode::Screen);
        drag(&mut d, (-10., 500.), (-10., 500.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1920,
                y: 357,
                w: 1920,
                h: 1080
            })
        );
    }

    #[test]
    fn all_screens_selects_the_whole_desktop() {
        let mut d = desk(CaptureMode::AllScreens);
        drag(&mut d, (10., 10.), (10., 10.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: -1920,
                y: 0,
                w: 5360,
                h: 1440
            })
        );
    }

    #[test]
    fn changing_mode_drops_the_selection() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (100., 100.), (300., 200.));
        d.set_mode(CaptureMode::Screen);
        assert_eq!(d.mode(), CaptureMode::Screen);
        assert_eq!(d.confirm(), None);
    }

    #[test]
    fn nothing_to_confirm_without_a_selection() {
        assert_eq!(desk(CaptureMode::Area).confirm(), None);
    }

    #[test]
    fn toolbar_goes_where_the_bottom_right_corner_is() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-500., 600.), (300., 900.));
        assert_eq!(d.toolbar_monitor(), Some(0));
        assert_eq!(d.label_monitor(), Some(1));
    }

    #[test]
    fn toolbar_follows_the_corner_onto_the_left_monitor() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (-1500., 600.), (-200., 900.));
        assert_eq!(d.toolbar_monitor(), Some(1));
    }

    #[test]
    fn toolbar_in_a_gap_falls_back_to_the_most_covered_monitor() {
        let mut d = desk(CaptureMode::Area);
        // Bottom-right corner (-10, 1438) is below the left monitor: a gap.
        drag(&mut d, (-1500., 1000.), (-10., 1438.));
        assert_eq!(d.toolbar_monitor(), Some(1));
    }

    #[test]
    fn screen_highlight_appears_in_place_without_scaling() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        assert_eq!(d.highlight(0.0).unwrap(), monitors()[0]);
    }

    #[test]
    fn screen_mode_crossfades_which_monitor_is_lit() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        assert_eq!(d.lit(0, 0.0), 0.0);
        assert_eq!(d.lit(0, 10.0), 1.0);
        assert_eq!(d.lit(1, 10.0), 0.0);
        d.pointer_moved(1, Some(pos2(-100., 500.)));
        d.highlight(10.0);
        let (old, new) = (d.lit(0, 10.1), d.lit(1, 10.1));
        assert!(old > 0.0 && old < 1.0 && new > 0.0 && new < 1.0);
        assert_eq!((d.lit(0, 20.0), d.lit(1, 20.0)), (0.0, 1.0));
        assert!(d.is_animating(10.1));
    }

    #[test]
    fn all_screens_lights_every_monitor() {
        let mut d = desk(CaptureMode::AllScreens);
        d.highlight(0.0);
        assert_eq!((d.lit(0, 10.0), d.lit(1, 10.0)), (1.0, 1.0));
    }

    #[test]
    fn screen_highlight_moves_to_the_hovered_monitor_without_sliding() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        d.pointer_moved(1, Some(pos2(-100., 500.)));
        assert_eq!(d.highlight(10.0).unwrap(), monitors()[1]);
        assert_eq!(d.highlight(10.01).unwrap(), monitors()[1]);
    }

    #[test]
    fn screen_highlight_stays_when_the_pointer_is_between_monitors() {
        let mut d = Desktop::new(monitors(), CaptureMode::Screen, Some(pos2(100., 100.)));
        d.highlight(0.0);
        d.pointer_moved(0, None);
        assert_eq!(d.highlight(10.0).unwrap(), monitors()[0]);
    }

    #[test]
    fn dragging_highlight_follows_without_animating() {
        let mut d = desk(CaptureMode::Area);
        d.pointer_moved(0, Some(pos2(100., 100.)));
        d.press(pos2(100., 100.));
        d.pointer_moved(0, Some(pos2(400., 300.)));
        let h = d.highlight(0.0).unwrap();
        assert_eq!(h, Rect::from_min_max(pos2(100., 100.), pos2(400., 300.)));
        assert!(!d.is_animating(0.0));
    }

    #[test]
    fn controls_go_on_the_monitor_where_printscreen_was_pressed() {
        let d = Desktop::new(monitors(), CaptureMode::Area, Some(pos2(-100., 500.)));
        assert_eq!(d.controls_monitor(), 1);
    }

    #[test]
    fn controls_fall_back_to_the_first_monitor() {
        assert_eq!(desk(CaptureMode::Area).controls_monitor(), 0);
    }

    fn selected_area(d: &mut Desktop) {
        drag(d, (100., 100.), (500., 400.));
    }

    #[test]
    fn without_a_selection_a_drawing_tool_still_selects() {
        let mut d = desk(CaptureMode::Area);
        d.set_tool(Tool::Rect);
        selected_area(&mut d);
        assert!(d.annotations().is_empty());
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 100,
                y: 100,
                w: 400,
                h: 300
            })
        );
    }

    #[test]
    fn with_a_tool_a_drag_draws_and_keeps_the_selection() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Arrow);
        drag(&mut d, (150., 150.), (300., 250.));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 100,
                y: 100,
                w: 400,
                h: 300
            })
        );
        let shapes: Vec<_> = d.annotations().iter().map(|a| a.shape.clone()).collect();
        assert_eq!(
            shapes,
            vec![Shape::Arrow(pos2(150., 150.), pos2(300., 250.))]
        );
    }

    #[test]
    fn drawings_stay_inside_the_selection() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Line);
        drag(&mut d, (150., 150.), (900., -50.));
        let shape = &d.annotations().iter().next().unwrap().shape;
        assert_eq!(*shape, Shape::Line(pos2(150., 150.), pos2(500., 100.)));
    }

    #[test]
    fn new_drawings_use_the_current_style() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Rect);
        d.set_color(PALETTE[4]);
        d.set_width(WIDTHS[2]);
        drag(&mut d, (150., 150.), (300., 250.));
        let style = d.annotations().iter().next().unwrap().style;
        assert_eq!((style.color, style.width), (PALETTE[4], WIDTHS[2]));
    }

    #[test]
    fn the_custom_style_changes_and_draws_with_it() {
        let mut d = desk(CaptureMode::Area);
        let teal = egui::Color32::from_rgb(20, 184, 166);
        d.set_custom_color(teal);
        d.set_custom_width(2.4);
        assert_eq!(
            (d.custom().color, d.custom().width),
            (Some(teal), Some(2.0))
        );
        assert_eq!((d.style().color, d.style().width), (teal, 2.0));
    }

    #[test]
    fn moving_the_selection_carries_the_drawings() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Line);
        drag(&mut d, (150., 150.), (300., 250.));
        d.set_tool(Tool::Move);
        drag(&mut d, (200., 200.), (250., 260.));
        let shape = &d.annotations().iter().next().unwrap().shape;
        assert_eq!(*shape, Shape::Line(pos2(200., 210.), pos2(350., 310.)));
    }

    #[test]
    fn a_new_selection_or_mode_clears_the_drawings() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Line);
        drag(&mut d, (150., 150.), (300., 250.));
        d.set_tool(Tool::Move);
        drag(&mut d, (1000., 1000.), (1200., 1200.));
        assert!(d.annotations().is_empty());

        selected_area(&mut d);
        d.set_tool(Tool::Line);
        drag(&mut d, (150., 150.), (300., 250.));
        d.set_mode(CaptureMode::Screen);
        assert!(d.annotations().is_empty());
    }

    #[test]
    fn undo_and_redo_reach_the_drawings() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Rect);
        drag(&mut d, (150., 150.), (300., 250.));
        let before = d.revision();
        d.undo();
        assert!(d.annotations().is_empty());
        assert!(d.revision() > before);
        d.redo();
        assert_eq!(d.annotations().iter().count(), 1);
    }

    #[test]
    fn a_release_without_position_finishes_a_drawing() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Pen);
        d.pointer_moved(0, Some(pos2(150., 150.)));
        d.press(pos2(150., 150.));
        d.pointer_moved(0, Some(pos2(200., 200.)));
        d.release_at_pointer();
        assert!(!d.is_busy());
        assert_eq!(d.annotations().iter().count(), 1);
    }

    #[test]
    fn shift_while_dragging_makes_a_square() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Rect);
        d.pointer_moved(0, Some(pos2(150., 150.)));
        d.press(pos2(150., 150.));
        d.set_constrain(true);
        d.pointer_moved(0, Some(pos2(250., 180.)));
        d.release(pos2(250., 180.));
        let shape = &d.annotations().iter().next().unwrap().shape;
        assert_eq!(*shape, Shape::Rect(pos2(150., 150.), pos2(250., 250.)));
    }

    #[test]
    fn the_text_tool_types_where_clicked() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Text);
        d.press(pos2(200., 150.));
        d.release(pos2(200., 150.));
        assert!(d.is_editing_text());
        d.editing_text_mut().unwrap().push_str("Oi");
        assert_eq!(d.editing_text().map(|(p, _, _)| p), Some(pos2(200., 150.)));
        d.commit_text();
        assert!(!d.is_editing_text());
        let Shape::Text { text, .. } = &d.annotations().iter().next().unwrap().shape else {
            panic!("expected text");
        };
        assert_eq!(text, "Oi");
    }

    #[test]
    fn each_click_with_the_step_tool_places_the_next_number() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (10.0, 10.0), (500.0, 500.0));
        d.set_tool(Tool::Step);
        for (i, at) in [(50.0, 50.0), (100.0, 80.0), (900.0, 900.0)]
            .into_iter()
            .enumerate()
        {
            d.press(pos2(at.0, at.1));
            d.release(pos2(at.0, at.1));
            assert_eq!(d.editing_label(), Some(i));
            if i == 0 {
                d.editing_text_mut().unwrap().push_str("First");
            }
        }
        d.commit_text();
        let steps: Vec<_> = d
            .annotations()
            .iter()
            .map(|a| match a.shape {
                Shape::Step { center, number } => (center, number, a.label.clone()),
                _ => panic!("not a step"),
            })
            .collect();
        assert_eq!(steps[0], (pos2(50.0, 50.0), 1, "First".to_owned()));
        assert_eq!(steps[1].1, 2);
        // Kept inside the selection.
        assert_eq!((steps[2].0, steps[2].1), (pos2(500.0, 500.0), 3));
        // Undo takes the last one away; the next is numbered after the rest.
        d.undo();
        assert_eq!(d.annotations().iter().count(), 2);
        d.press(pos2(300.0, 300.0));
        assert!(matches!(
            d.annotations().iter().last().unwrap().shape,
            Shape::Step { number: 3, .. }
        ));
    }

    #[test]
    fn changing_the_style_while_typing_restyles_what_is_typed() {
        let mut d = desk(CaptureMode::Area);
        drag(&mut d, (10.0, 10.0), (500.0, 500.0));
        d.set_tool(Tool::Step);
        d.press(pos2(50.0, 50.0));
        d.set_width(10.0);
        d.set_color(egui::Color32::WHITE);
        d.commit_text();
        let style = d.annotations().iter().last().unwrap().style;
        assert_eq!((style.width, style.color), (10.0, egui::Color32::WHITE));
        // Undo first brings back the style the step was placed with.
        d.undo();
        let style = d.annotations().iter().last().unwrap().style;
        assert_eq!(style.width, Style::default().width);

        d.set_tool(Tool::Text);
        d.press(pos2(100.0, 100.0));
        d.release(pos2(100.0, 100.0));
        d.editing_text_mut().unwrap().push_str("Hi");
        d.set_width(3.0);
        assert_eq!(
            d.editing_text().unwrap().1,
            crate::annotation::text_size(3.0)
        );
    }

    #[test]
    fn while_recording_drawings_move_but_the_selection_stays() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        let selection = d.selection();
        d.set_recording(Some(Recording {
            monitor: 0,
            paused: false,
            elapsed: std::time::Duration::ZERO,
            format: OutputFormat::Gif,
        }));
        // On the arrow: it moves.
        drag(&mut d, (200., 150.), (200., 180.));
        assert_eq!(
            d.annotations().iter().next().unwrap().ends(),
            Some((pos2(150., 180.), pos2(300., 180.)))
        );
        // Inside the area, off the arrow, and outside it: nothing moves.
        drag(&mut d, (120., 120.), (160., 160.));
        drag(&mut d, (600., 600.), (700., 700.));
        assert_eq!(d.selection(), selection);
    }

    #[test]
    fn nudging_moves_the_selection_with_its_drawings() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        let before = d.selection().unwrap();
        assert!(d.nudge(egui::vec2(10.0, -1.0)));
        assert_eq!(
            d.selection().unwrap(),
            before.translate(egui::vec2(10.0, -1.0))
        );
        assert_eq!(
            d.annotations().iter().next().unwrap().ends(),
            Some((pos2(160., 149.), pos2(310., 149.)))
        );
        // Never past the desktop's edge (the left monitor's).
        d.nudge(egui::vec2(-10_000.0, 0.0));
        let left = monitors().iter().map(|m| m.left()).fold(f32::MAX, f32::min);
        assert_eq!(d.selection().unwrap().left(), left);
    }

    #[test]
    fn nudging_moves_the_picked_drawing_alone_and_undoes() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        d.press(pos2(200., 150.));
        d.release(pos2(200., 150.));
        let selection = d.selection();
        assert!(d.nudge(egui::vec2(0.0, 1.0)));
        assert_eq!(
            d.annotations().iter().next().unwrap().ends(),
            Some((pos2(150., 151.), pos2(300., 151.)))
        );
        assert_eq!(d.selection(), selection);
        d.undo();
        assert_eq!(
            d.annotations().iter().next().unwrap().ends(),
            Some((pos2(150., 150.), pos2(300., 150.)))
        );
    }

    #[test]
    fn nudging_leaves_a_recorded_or_whole_screen_selection_alone() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_recording(Some(Recording {
            monitor: 0,
            paused: false,
            elapsed: std::time::Duration::ZERO,
            format: OutputFormat::Gif,
        }));
        assert!(!d.nudge(egui::vec2(1.0, 0.0)));
        let mut d = desk(CaptureMode::Screen);
        d.press(pos2(10., 10.));
        d.release(pos2(10., 10.));
        assert!(!d.nudge(egui::vec2(1.0, 0.0)));
    }

    #[test]
    fn the_width_steps_through_the_ones_on_offer() {
        let mut d = desk(CaptureMode::Area);
        d.set_width(WIDTHS[1]);
        assert!(d.step_width(true));
        assert_eq!(d.style().width, WIDTHS[2]);
        assert!(!d.step_width(true), "already the thickest");
        let mut custom = d.custom();
        custom.set_width(20.0);
        d.set_custom(custom);
        assert!(d.step_width(true));
        assert_eq!(d.style().width, 20.0);
        d.set_width(4.0);
        assert!(d.step_width(false), "from between two, the next one down");
        assert_eq!(d.style().width, WIDTHS[0]);
    }

    #[test]
    fn hiding_the_tool_in_use_puts_it_down() {
        let mut d = desk(CaptureMode::Area);
        d.set_tool(Tool::Pen);
        let mut toolbar = Toolbar::default();
        toolbar.set_shown(crate::edit_bar::BarButton::Tool(Tool::Pen), false);
        d.set_toolbar(toolbar);
        assert_eq!(d.tool(), Tool::Move);
    }

    fn place_text(d: &mut Desktop, at: (f32, f32), text: &str) {
        d.set_tool(Tool::Text);
        d.press(pos2(at.0, at.1));
        d.release(pos2(at.0, at.1));
        d.editing_text_mut().unwrap().push_str(text);
        d.commit_text();
    }

    fn texts(d: &Desktop) -> Vec<String> {
        d.annotations()
            .iter()
            .filter_map(|a| match &a.shape {
                Shape::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn clicking_placed_text_with_the_text_tool_edits_it() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        place_text(&mut d, (200., 150.), "Oi");
        d.press(pos2(210., 160.));
        assert!(d.is_editing_text());
        d.editing_text_mut().unwrap().push_str(" tudo bem");
        d.commit_text();
        assert_eq!(texts(&d), vec!["Oi tudo bem".to_string()]);
    }

    #[test]
    fn double_clicking_text_with_the_move_tool_edits_it() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        place_text(&mut d, (200., 150.), "Oi");
        d.set_tool(Tool::Move);
        d.double_click(pos2(210., 160.));
        assert!(d.is_editing_text());
    }

    #[test]
    fn double_clicking_text_edits_it_with_any_tool() {
        for tool in [Tool::Rect, Tool::Pen, Tool::Arrow, Tool::Step] {
            let mut d = desk(CaptureMode::Area);
            selected_area(&mut d);
            place_text(&mut d, (200., 150.), "Oi");
            d.set_tool(tool);
            // The first click of the double click comes first.
            d.press(pos2(210., 160.));
            d.release(pos2(210., 160.));
            d.commit_text();
            d.double_click(pos2(210., 160.));
            assert!(d.is_editing_text(), "{tool:?}");
            assert_eq!(texts(&d), ["Oi"], "{tool:?}: nothing new was drawn");
        }
    }

    #[test]
    fn clicking_a_step_with_the_step_tool_edits_its_explanation() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Step);
        d.press(pos2(200., 150.));
        d.editing_text_mut().unwrap().push_str("First");
        d.commit_text();
        d.press(pos2(202., 152.));
        assert_eq!(d.editing_label(), Some(0));
        assert_eq!(d.annotations().iter().count(), 1, "no second step");
    }

    #[test]
    fn editable_drawings_say_how_to_edit_them() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        place_text(&mut d, (200., 150.), "Oi");
        d.set_tool(Tool::Rect);
        drag(&mut d, (300., 300.), (400., 380.));
        let over = |d: &mut Desktop, x: f32, y: f32| {
            d.pointer_moved(0, Some(pos2(x, y)));
            d.editable_under_pointer().map(|(i, _, hint)| (i, hint))
        };
        // Text: double click with most tools, one click with the text tool.
        assert_eq!(over(&mut d, 210., 160.), Some((0, EditHint::DoubleClick)));
        d.set_tool(Tool::Text);
        assert_eq!(over(&mut d, 210., 160.), Some((0, EditHint::Click)));
        // A bare box: only the move tool offers to write in it.
        assert_eq!(over(&mut d, 300., 340.), None);
        d.set_tool(Tool::Move);
        assert_eq!(over(&mut d, 300., 340.), Some((1, EditHint::AddText)));
        // Empty space and pen strokes: nothing.
        assert_eq!(over(&mut d, 600., 600.), None);
    }

    #[test]
    fn delete_takes_the_picked_drawing_away() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        assert!(!d.delete_picked(), "nothing picked yet");
        d.press(pos2(200., 150.));
        d.release(pos2(200., 150.));
        assert_eq!(d.picked(), Some(0));
        assert!(d.delete_picked());
        assert_eq!(d.annotations().iter().count(), 0);
        assert_eq!(d.picked(), None);
        d.undo();
        assert_eq!(d.annotations().iter().count(), 1);
    }

    #[test]
    fn a_click_elsewhere_finishes_the_text() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Text);
        d.press(pos2(200., 150.));
        d.editing_text_mut().unwrap().push_str("Oi");
        // Still typing: this click only finishes the text, it doesn't start
        // another one.
        d.press(pos2(400., 300.));
        assert!(!d.is_editing_text());
        assert_eq!(texts(&d), vec!["Oi".to_string()]);
    }

    #[test]
    fn switching_tools_keeps_the_text_being_typed() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Text);
        d.press(pos2(200., 150.));
        d.editing_text_mut().unwrap().push_str("Oi");
        d.set_tool(Tool::Arrow);
        assert!(!d.is_editing_text());
        assert_eq!(d.annotations().iter().count(), 1);
    }

    fn arrow_then_move_tool(d: &mut Desktop) {
        selected_area(d);
        d.set_tool(Tool::Arrow);
        drag(d, (150., 150.), (300., 150.));
        d.set_tool(Tool::Move);
    }

    #[test]
    fn the_move_tool_drags_a_shape_instead_of_the_selection() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        d.pointer_moved(0, Some(pos2(200., 152.)));
        assert_eq!(d.shape_under_pointer(), Some(0));
        drag(&mut d, (200., 152.), (250., 202.));
        let shape = &d.annotations().iter().next().unwrap().shape;
        assert_eq!(*shape, Shape::Arrow(pos2(200., 200.), pos2(350., 200.)));
        assert_eq!(
            d.confirm(),
            Some(DeskRect {
                x: 100,
                y: 100,
                w: 400,
                h: 300
            })
        );
    }

    #[test]
    fn undo_puts_a_moved_shape_back() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        drag(&mut d, (200., 152.), (250., 202.));
        d.undo();
        let shape = &d.annotations().iter().next().unwrap().shape;
        assert_eq!(*shape, Shape::Arrow(pos2(150., 150.), pos2(300., 150.)));
    }

    #[test]
    fn grabbing_a_shape_without_moving_it_adds_no_undo_step() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        drag(&mut d, (200., 152.), (200., 152.));
        d.undo();
        assert!(d.annotations().is_empty(), "undo removed the arrow itself");
    }

    #[test]
    fn away_from_shapes_the_move_tool_still_moves_the_selection() {
        let mut d = desk(CaptureMode::Area);
        arrow_then_move_tool(&mut d);
        d.pointer_moved(0, Some(pos2(200., 300.)));
        assert_eq!(d.shape_under_pointer(), None);
        drag(&mut d, (200., 300.), (210., 300.));
        assert_eq!(d.confirm().map(|r| r.x), Some(110));
    }

    /// An arrow from (150,150) to (300,150) inside the selection, then the
    /// move tool, then a click on the arrow to select it.
    fn selected_arrow(d: &mut Desktop) {
        arrow_then_move_tool(d);
        d.pointer_moved(0, Some(pos2(200., 150.)));
        d.press(pos2(200., 150.));
        d.release(pos2(200., 150.));
    }

    fn arrow(d: &Desktop) -> crate::annotation::Annotation {
        d.annotations().iter().next().unwrap().clone()
    }

    fn drag_handle(d: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
        drag(d, from, to);
    }

    #[test]
    fn clicking_an_arrow_shows_its_handles() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        let handles = d.handles();
        assert_eq!(
            handles,
            vec![
                (Handle::Start, pos2(150., 150.)),
                (Handle::Middle, pos2(225., 150.)),
                (Handle::End, pos2(300., 150.)),
            ]
        );
        // A click away from any drawing deselects it.
        d.press(pos2(400., 350.));
        d.release(pos2(400., 350.));
        assert!(d.handles().is_empty());
    }

    #[test]
    fn dragging_the_end_handle_moves_only_the_tip() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        drag_handle(&mut d, (300., 150.), (320., 250.));
        assert_eq!(
            arrow(&d).shape,
            Shape::Arrow(pos2(150., 150.), pos2(320., 250.))
        );
        d.undo();
        assert_eq!(
            arrow(&d).shape,
            Shape::Arrow(pos2(150., 150.), pos2(300., 150.))
        );
    }

    #[test]
    fn shift_snaps_a_dragged_end_to_45_degrees() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        d.set_constrain(true);
        // From the start (150, 150), (160, 290) is ~86°: it snaps to 90°.
        drag_handle(&mut d, (300., 150.), (160., 290.));
        let Shape::Arrow(a, b) = arrow(&d).shape else {
            panic!()
        };
        assert!((b.x - a.x).abs() < 1e-3, "snapped straight down: {b:?}");
    }

    #[test]
    fn dragging_the_middle_handle_bends_through_the_pointer() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        drag_handle(&mut d, (225., 150.), (225., 220.));
        let mid = arrow(&d).mid().unwrap();
        assert!(mid.distance(pos2(225., 220.)) < 1e-3);
        assert_eq!(d.handles()[1], (Handle::Middle, mid));
    }

    #[test]
    fn grabbing_a_handle_off_center_does_not_make_it_jump() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        let before = arrow(&d);
        drag_handle(&mut d, (219., 150.), (219., 150.));
        assert_eq!(arrow(&d), before);
        drag_handle(&mut d, (219., 150.), (219., 190.));
        let mid = arrow(&d).mid().unwrap();
        assert!(
            mid.distance(pos2(225., 190.)) < 1e-3,
            "moved by the drag, from the handle: {mid:?}"
        );
    }

    #[test]
    fn double_clicking_an_arrow_types_its_label() {
        let mut d = desk(CaptureMode::Area);
        selected_arrow(&mut d);
        d.double_click(pos2(200., 150.));
        assert!(d.is_editing_text());
        assert_eq!(d.editing_label(), Some(0));
        d.editing_text_mut().unwrap().push_str("aqui");
        d.commit_text();
        assert!(!d.is_editing_text());
        assert_eq!(arrow(&d).label, "aqui");
    }

    #[test]
    fn double_clicking_a_rectangle_types_text_in_its_middle() {
        let mut d = desk(CaptureMode::Area);
        selected_area(&mut d);
        d.set_tool(Tool::Rect);
        drag(&mut d, (150., 150.), (350., 250.));
        d.set_tool(Tool::Move);
        d.double_click(pos2(150., 200.));
        assert_eq!(d.editing_label(), Some(0));
        d.editing_text_mut().unwrap().push_str("Oi");
        let (top_left, size, color) = d.editing_text().unwrap();
        assert_eq!(color, d.style().color);
        let center = top_left + crate::render::text_bounds(top_left, "Oi", size).size() / 2.0;
        assert!(
            center.distance(pos2(250., 200.)) < 1e-3,
            "centered: {center:?}"
        );
    }

    #[test]
    fn changes_bump_the_revision() {
        let mut d = desk(CaptureMode::Area);
        let r0 = d.revision();
        d.pointer_moved(0, Some(pos2(10., 10.)));
        assert!(d.revision() > r0);
        let r1 = d.revision();
        d.pointer_moved(0, Some(pos2(10., 10.)));
        assert_eq!(d.revision(), r1);
    }
}
