//! The overlay's UI for one frame: frozen capture, dimming, the capture-mode
//! bar, the selection, hints, and the confirm/cancel toolbar, with the open,
//! switch and close animations. Independent of windows and GPU so it can be
//! tested headless.

use crate::anim::{Tween, progress};
use crate::geometry::{PxRect, points_to_image_px, selection_rect};
use egui::epaint::{RectShape, Shadow};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Painter, PointerButton, Pos2, Rect,
    Shape, Stroke, StrokeKind, TextureHandle, Vec2, lerp, pos2, vec2,
};

// Palette.
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const ACCENT_LIGHT: Color32 = Color32::from_rgb(167, 139, 250);
const DIM: Color32 = Color32::from_rgba_premultiplied(8, 6, 14, 133);
const GLASS_TINT: Color32 = Color32::from_rgba_premultiplied(13, 12, 18, 148);
const GLASS_BORDER: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
const HOVER: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
const TEXT: Color32 = Color32::from_rgb(236, 233, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(200, 195, 215);
const CONFIRM: Color32 = Color32::from_rgb(74, 222, 128);
const CANCEL: Color32 = Color32::from_rgb(248, 113, 113);

// Layout, in points.
const BUTTON: f32 = 32.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 8.0;
const MODE_BAR_TOP: f32 = 16.0;
const MODE_BUTTON_WIDTH: f32 = 116.0;
const BAR_PADDING: f32 = 4.0;
const PANEL_RADIUS: u8 = 12;
const BUTTON_RADIUS: u8 = 8;
const ICON: f32 = 14.0;

// Timing, in seconds.
const OPEN_TIME: f32 = 0.16;
const CLOSE_TIME: f32 = 0.14;
const FLASH_TIME: f32 = 0.22;
const SWITCH_TIME: f32 = 0.24;
const MORPH_TIME: f32 = 0.2;
const POP_TIME: f32 = 0.18;
const HINT_TIME: f32 = 0.15;
const HOVER_TIME: f32 = 0.12;

/// What a capture selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureMode {
    /// A dragged rectangle on one monitor.
    #[default]
    Area,
    /// One whole monitor.
    Screen,
    /// Every monitor in one image.
    AllScreens,
}

impl CaptureMode {
    pub const ALL: [CaptureMode; 3] = [Self::Area, Self::Screen, Self::AllScreens];

    pub fn label(self) -> &'static str {
        match self {
            Self::Area => "Area",
            Self::Screen => "Screen",
            Self::AllScreens => "All screens",
        }
    }

    /// Stable name for the config file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Area => "area",
            Self::Screen => "screen",
            Self::AllScreens => "all_screens",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverlayOutcome {
    /// Copy this rectangle of this monitor's capture.
    Selected(PxRect),
    /// Copy every monitor in one image.
    SelectedAll,
    Cancelled,
    /// The user picked another mode; applies to every overlay.
    ModeChanged(CaptureMode),
    /// The selection being moved left this monitor: hand it to the monitor
    /// under the pointer (`adopt_move`). Sizes are in capture pixels.
    MovedOut {
        size_px: [u32; 2],
        grab_px: [f32; 2],
    },
}

/// What one overlay frame shows.
pub struct OverlayView<'a> {
    /// The frozen capture of this monitor.
    pub capture: &'a TextureHandle,
    /// A small blurred copy of it, drawn behind the glass panels.
    pub blurred: &'a TextureHandle,
    pub image_size: [u32; 2],
    /// The top-left part of the capture the window shows at 1:1.
    pub view_px: [u32; 2],
    pub mode: CaptureMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarButton {
    Cancel,
    Confirm,
}

/// Where the confirm and cancel buttons go for a selection, in window points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Toolbar {
    pub cancel: Rect,
    pub confirm: Rect,
}

impl Toolbar {
    fn hit(&self, p: Pos2) -> Option<ToolbarButton> {
        if self.confirm.contains(p) {
            Some(ToolbarButton::Confirm)
        } else if self.cancel.contains(p) {
            Some(ToolbarButton::Cancel)
        } else {
            None
        }
    }

    fn panel(&self) -> Rect {
        self.cancel.union(self.confirm).expand(BAR_PADDING)
    }
}

/// Places the toolbar right-aligned below the selection; above it when there
/// is no room below; inside its bottom-right corner when neither fits. Always
/// kept on screen.
pub fn toolbar(sel: Rect, screen: Rect) -> Toolbar {
    let width = BUTTON * 2.0 + GAP;
    let top = if sel.max.y + MARGIN + BUTTON <= screen.max.y {
        sel.max.y + MARGIN
    } else if sel.min.y - MARGIN - BUTTON >= screen.min.y {
        sel.min.y - MARGIN - BUTTON
    } else {
        sel.max.y - MARGIN - BUTTON
    };
    let top = top.clamp(screen.min.y, screen.max.y - BUTTON);
    let right = sel.max.x.clamp(screen.min.x + width, screen.max.x);
    let size = vec2(BUTTON, BUTTON);
    Toolbar {
        cancel: Rect::from_min_size(pos2(right - width, top), size),
        confirm: Rect::from_min_size(pos2(right - BUTTON, top), size),
    }
}

/// The mode buttons, centered at the top of the screen.
pub fn mode_bar(screen: Rect) -> [(CaptureMode, Rect); 3] {
    let total = MODE_BUTTON_WIDTH * 3.0;
    let left = screen.center().x - total / 2.0;
    let top = screen.min.y + MODE_BAR_TOP;
    CaptureMode::ALL.map(|mode| {
        let i = mode as usize as f32;
        let min = pos2(left + i * MODE_BUTTON_WIDTH, top);
        (
            mode,
            Rect::from_min_size(min, vec2(MODE_BUTTON_WIDTH, BUTTON)),
        )
    })
}

fn mode_bar_hit(screen: Rect, p: Pos2) -> Option<CaptureMode> {
    mode_bar(screen)
        .into_iter()
        .find(|(_, rect)| rect.contains(p))
        .map(|(mode, _)| mode)
}

fn mode_button(screen: Rect, mode: CaptureMode) -> Rect {
    mode_bar(screen)[mode as usize].1
}

/// The line under the mode bar telling the user what to do next.
pub fn hint(mode: CaptureMode, has_selection: bool) -> &'static str {
    match (mode, has_selection) {
        (CaptureMode::Area, false) => "Drag to select an area  ·  Esc to cancel",
        (CaptureMode::Screen, false) => "Click a screen to select it  ·  Esc to cancel",
        (CaptureMode::AllScreens, false) => "Click to select all screens  ·  Esc to cancel",
        (CaptureMode::Area, true) => "Enter to copy  ·  Esc to cancel  ·  Drag to select again",
        (_, true) => "Enter to copy  ·  Esc to cancel",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Selection {
    /// A rectangle of this monitor: window points and capture pixels.
    Region(Rect, PxRect),
    /// Every monitor.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pressed {
    Toolbar(ToolbarButton),
    Mode(CaptureMode),
}

/// A selection being dragged to a new place, in capture pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Moving {
    size_px: [u32; 2],
    /// Where the pointer holds the selection, from its top-left.
    grab_px: [f32; 2],
    /// `MovedOut` was already reported for the current exit.
    reported_out: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Closing {
    /// Set on the first closing frame.
    start: Option<f64>,
    /// Flash the selection (it was copied) before fading out.
    flash: bool,
    finished: bool,
}

/// Animation state; survives mode switches, reset when the overlay opens.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Anim {
    opened_at: Option<f64>,
    closing: Option<Closing>,
    pill: Option<Tween<Rect>>,
    highlight: Option<Tween<Rect>>,
    tools_since: Option<f64>,
    hint: Option<(&'static str, f64)>,
}

/// The selection in progress (window points) plus animation state.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionState {
    drag_start: Option<Pos2>,
    drag_now: Option<Pos2>,
    /// The finished selection waiting for confirm.
    selected: Option<Selection>,
    /// The button the current press started on.
    pressed: Option<Pressed>,
    moving: Option<Moving>,
    anim: Anim,
}

impl SelectionState {
    /// The region waiting for confirm, in capture pixels.
    pub fn selected(&self) -> Option<PxRect> {
        match self.selected {
            Some(Selection::Region(_, px)) => Some(px),
            _ => None,
        }
    }

    pub fn has_selection(&self) -> bool {
        self.selected.is_some()
    }

    /// Drops the selection and any drag, keeping animations running.
    pub fn clear_selection(&mut self) {
        self.drag_start = None;
        self.drag_now = None;
        self.selected = None;
        self.pressed = None;
        self.moving = None;
    }

    /// Continues moving a selection that another monitor handed over (see
    /// `OverlayOutcome::MovedOut`); it lands where the button is released.
    pub fn adopt_move(&mut self, size_px: [u32; 2], grab_px: [f32; 2]) {
        self.clear_selection();
        self.moving = Some(Moving {
            size_px,
            grab_px,
            reported_out: false,
        });
    }

    /// Dragging a new rectangle or moving the selection.
    fn is_dragging(&self) -> bool {
        self.moving.is_some() || (self.drag_start.is_some() && self.pressed.is_none())
    }

    /// Starts the close animation; input is ignored from now on.
    pub fn begin_close(&mut self, flash: bool) {
        if self.anim.closing.is_none() {
            self.anim.closing = Some(Closing {
                start: None,
                flash,
                finished: false,
            });
        }
    }

    pub fn is_closing(&self) -> bool {
        self.anim.closing.is_some()
    }

    /// The close animation has played to the end; hide the window.
    pub fn close_finished(&self) -> bool {
        self.anim.closing.is_some_and(|c| c.finished)
    }

    fn outcome(&self) -> Option<OverlayOutcome> {
        match self.selected? {
            Selection::Region(_, px) => Some(OverlayOutcome::Selected(px)),
            Selection::All => Some(OverlayOutcome::SelectedAll),
        }
    }
}

/// Draws one overlay frame and reports what the user did.
///
/// - Area: left drag selects; a stray click keeps the previous selection.
/// - Screen: a click selects this whole monitor.
/// - All screens: a click selects every monitor.
///
/// A selection waits for confirm: the ✓ button or Enter returns `Selected` /
/// `SelectedAll`; ✕, Esc or right click returns `Cancelled`. The mode bar or
/// keys 1/2/3 return `ModeChanged`. After `begin_close` input is ignored and
/// the close animation plays until `close_finished`.
pub fn overlay_ui(
    ui: &mut egui::Ui,
    state: &mut SelectionState,
    view: &OverlayView,
) -> Option<OverlayOutcome> {
    let screen = ui.ctx().content_rect();
    let now = ui.ctx().input(|i| i.time);
    let input = if state.is_closing() {
        Input::default()
    } else {
        read_input(ui.ctx())
    };

    let outcome = handle_input(state, &input, screen, view);
    let animating = paint(ui, state, &input, screen, view, now);
    if animating {
        ui.ctx().request_repaint();
    }
    outcome
}

#[derive(Default)]
struct Input {
    escape: bool,
    enter: bool,
    mode_key: Option<CaptureMode>,
    right_click: bool,
    pressed: bool,
    released: bool,
    pos: Option<Pos2>,
    hover: Option<Pos2>,
}

fn read_input(ctx: &egui::Context) -> Input {
    ctx.input(|i| Input {
        escape: i.key_pressed(Key::Escape),
        enter: i.key_pressed(Key::Enter),
        mode_key: [Key::Num1, Key::Num2, Key::Num3]
            .into_iter()
            .position(|k| i.key_pressed(k))
            .map(|n| CaptureMode::ALL[n]),
        right_click: i.pointer.button_pressed(PointerButton::Secondary),
        pressed: i.pointer.button_pressed(PointerButton::Primary),
        released: i.pointer.button_released(PointerButton::Primary),
        pos: i.pointer.latest_pos(),
        hover: i.pointer.hover_pos(),
    })
}

/// Points → capture pixels through the 1:1 view.
fn to_px(p: Pos2, screen: Rect, view_px: [u32; 2]) -> [f32; 2] {
    points_to_image_px((p - screen.min).to_pos2(), screen.size(), view_px)
}

/// Capture pixels → points; the inverse of `to_px`.
fn to_points(px: [f32; 2], screen: Rect, view_px: [u32; 2]) -> Pos2 {
    screen.min
        + vec2(
            px[0] * screen.width() / view_px[0] as f32,
            px[1] * screen.height() / view_px[1] as f32,
        )
}

/// Places a moving selection under the pointer at `p`, kept on the capture.
fn moved_selection(moving: &Moving, p: Pos2, screen: Rect, view: &OverlayView) -> Selection {
    let pointer = to_px(p, screen, view.view_px);
    let w = moving.size_px[0].min(view.image_size[0]);
    let h = moving.size_px[1].min(view.image_size[1]);
    let max_x = (view.image_size[0] - w) as f32;
    let max_y = (view.image_size[1] - h) as f32;
    let x = (pointer[0] - moving.grab_px[0]).clamp(0.0, max_x).round();
    let y = (pointer[1] - moving.grab_px[1]).clamp(0.0, max_y).round();
    let px = PxRect {
        x: x as u32,
        y: y as u32,
        w,
        h,
    };
    let rect = Rect::from_min_max(
        to_points([x, y], screen, view.view_px),
        to_points([x + w as f32, y + h as f32], screen, view.view_px),
    );
    Selection::Region(rect, px)
}

fn toolbar_for(state: &SelectionState, screen: Rect) -> Option<Toolbar> {
    if state.drag_start.is_some() || state.moving.is_some() {
        return None;
    }
    match state.selected? {
        Selection::Region(rect, _) => Some(toolbar(rect, screen)),
        Selection::All => Some(toolbar(screen, screen)),
    }
}

fn handle_input(
    state: &mut SelectionState,
    input: &Input,
    screen: Rect,
    view: &OverlayView,
) -> Option<OverlayOutcome> {
    if input.escape || input.right_click {
        state.clear_selection();
        return Some(OverlayOutcome::Cancelled);
    }
    if let Some(new_mode) = input.mode_key {
        state.clear_selection();
        return Some(OverlayOutcome::ModeChanged(new_mode));
    }
    if input.enter
        && let Some(outcome) = state.outcome()
    {
        return Some(outcome);
    }

    if let Some(moving) = state.moving.as_mut() {
        if input.released {
            state.moving = None;
            return None;
        }
        let out = input.hover.is_none() || input.pos.is_some_and(|p| !screen.contains(p));
        if out {
            if moving.reported_out {
                return None;
            }
            moving.reported_out = true;
            return Some(OverlayOutcome::MovedOut {
                size_px: moving.size_px,
                grab_px: moving.grab_px,
            });
        }
        moving.reported_out = false;
        let moving = *moving;
        if let Some(p) = input.pos {
            state.selected = Some(moved_selection(&moving, p, screen, view));
        }
        return None;
    }

    let bar = toolbar_for(state, screen);
    if input.pressed
        && let Some(p) = input.pos
    {
        state.pressed = mode_bar_hit(screen, p)
            .map(Pressed::Mode)
            .or_else(|| bar.and_then(|b| b.hit(p)).map(Pressed::Toolbar));
        let grabbed = match state.selected {
            Some(Selection::Region(rect, px))
                if view.mode == CaptureMode::Area && rect.contains(p) =>
            {
                Some(px)
            }
            _ => None,
        };
        match (state.pressed, grabbed) {
            (Some(_), _) => {}
            (None, Some(px)) => {
                let at = to_px(p, screen, view.view_px);
                state.moving = Some(Moving {
                    size_px: [px.w, px.h],
                    grab_px: [at[0] - px.x as f32, at[1] - px.y as f32],
                    reported_out: false,
                });
                return None;
            }
            (None, None) => {
                state.drag_start = Some(p);
                state.drag_now = Some(p);
            }
        }
    } else if state.drag_start.is_some() && input.pos.is_some() {
        state.drag_now = input.pos;
    }

    if !input.released {
        return None;
    }
    let (start, end) = (state.drag_start.take(), state.drag_now.take());
    match state.pressed.take() {
        Some(Pressed::Mode(m)) => {
            if input.pos.and_then(|p| mode_bar_hit(screen, p)) == Some(m) {
                state.clear_selection();
                return Some(OverlayOutcome::ModeChanged(m));
            }
        }
        Some(Pressed::Toolbar(button)) => {
            if bar.zip(input.pos).and_then(|(b, p)| b.hit(p)) == Some(button) {
                return match button {
                    ToolbarButton::Confirm => state.outcome(),
                    ToolbarButton::Cancel => {
                        state.clear_selection();
                        Some(OverlayOutcome::Cancelled)
                    }
                };
            }
        }
        None => match view.mode {
            CaptureMode::Area => {
                if let (Some(a), Some(b)) = (start, end)
                    && let Some(px) = selection_rect(
                        to_px(a, screen, view.view_px),
                        to_px(b, screen, view.view_px),
                        view.image_size,
                    )
                {
                    state.selected = Some(Selection::Region(Rect::from_two_pos(a, b), px));
                }
            }
            CaptureMode::Screen if start.is_some() => {
                let full = PxRect {
                    x: 0,
                    y: 0,
                    w: view.image_size[0],
                    h: view.image_size[1],
                };
                state.selected = Some(Selection::Region(screen, full));
            }
            CaptureMode::AllScreens if start.is_some() => state.selected = Some(Selection::All),
            _ => {}
        },
    }
    None
}

/// Draws the frame; returns whether an animation is still running.
fn paint(
    ui: &egui::Ui,
    state: &mut SelectionState,
    input: &Input,
    screen: Rect,
    view: &OverlayView,
    now: f64,
) -> bool {
    let ctx = ui.ctx();
    let painter = ui.painter();
    let mut animating = false;

    // Opening / closing envelope.
    let opened_at = *state.anim.opened_at.get_or_insert(now);
    let open = progress(opened_at, now, OPEN_TIME);
    animating |= open < 1.0;
    let mut fade = open;
    let mut flash = 0.0;
    if let Some(closing) = state.anim.closing.as_mut() {
        let start = *closing.start.get_or_insert(now);
        let close = progress(start, now, CLOSE_TIME);
        fade *= 1.0 - close;
        if closing.flash {
            flash = 1.0 - ((now - start) as f32 / FLASH_TIME).clamp(0.0, 1.0);
        }
        closing.finished = close >= 1.0 && flash <= 0.0;
        animating |= !closing.finished;
    }

    // The frozen capture: identical to the screen, so it never fades.
    let view_uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(
            view.view_px[0] as f32 / view.image_size[0] as f32,
            view.view_px[1] as f32 / view.image_size[1] as f32,
        ),
    );
    painter.image(view.capture.id(), screen, view_uv, Color32::WHITE);

    // What is highlighted, morphing between targets.
    let dragging = state.is_dragging();
    let nothing = Rect::from_center_size(screen.center(), Vec2::ZERO);
    let (target, whole) = highlight_target(state, input, screen, view, dragging);
    let highlight = state
        .anim
        .highlight
        .get_or_insert_with(|| Tween::new(target.unwrap_or(nothing)));
    if dragging {
        highlight.snap(target.unwrap_or(nothing));
    } else {
        highlight.set(target.unwrap_or(nothing), now, MORPH_TIME);
    }
    animating |= highlight.is_animating(now);
    let hole = highlight.value(now);
    paint_dim(painter, screen, hole, fade);
    if hole.area() >= 1.0 {
        if whole {
            let stroke = Stroke::new(2.0, ACCENT.gamma_multiply(fade));
            painter.rect_stroke(hole, 0.0, stroke, StrokeKind::Inside);
        } else {
            let stroke = Stroke::new(1.0, Color32::WHITE.gamma_multiply(fade));
            painter.rect_stroke(hole, 0.0, stroke, StrokeKind::Outside);
            paint_size_label(painter, state, view, screen, hole, dragging, fade);
        }
    }
    if flash > 0.0 {
        let area = if hole.area() >= 1.0 { hole } else { screen };
        painter.rect_filled(area, 0.0, Color32::WHITE.gamma_multiply(0.55 * flash));
    }

    // Cursor.
    let bar = toolbar_for(state, screen);
    let hovered_tool = bar.zip(input.hover).and_then(|(b, p)| b.hit(p));
    let hovered_mode = input.hover.and_then(|p| mode_bar_hit(screen, p));
    let over_selection = view.mode == CaptureMode::Area
        && matches!((state.selected, input.hover),
            (Some(Selection::Region(rect, _)), Some(p)) if rect.contains(p));
    ctx.set_cursor_icon(if hovered_tool.is_some() || hovered_mode.is_some() {
        CursorIcon::PointingHand
    } else if state.moving.is_some() || (over_selection && state.drag_start.is_none()) {
        CursorIcon::Move
    } else if view.mode == CaptureMode::Area {
        CursorIcon::Crosshair
    } else {
        CursorIcon::Default
    });

    // Mode bar: slides down into place while opening; the pill slides between modes.
    let drop = vec2(0.0, -8.0 * (1.0 - open));
    let target_pill = mode_button(screen, view.mode);
    let pill = state
        .anim
        .pill
        .get_or_insert_with(|| Tween::new(target_pill));
    pill.set(target_pill, now, SWITCH_TIME);
    animating |= pill.is_animating(now);
    let pill_rect = pill.value(now).translate(drop);
    paint_mode_bar(
        ctx,
        painter,
        screen,
        view,
        pill_rect,
        hovered_mode,
        drop,
        fade,
    );

    // Toolbar pops in when a selection appears.
    match (bar, state.anim.tools_since) {
        (Some(_), None) => state.anim.tools_since = Some(now),
        (None, Some(_)) => state.anim.tools_since = None,
        _ => {}
    }
    if let (Some(bar), Some(since)) = (bar, state.anim.tools_since) {
        let pop = progress(since, now, POP_TIME);
        animating |= pop < 1.0;
        paint_toolbar(ctx, painter, screen, view, bar, hovered_tool, pop, fade);
    }

    // Hint fades in whenever its text changes.
    if !dragging {
        let text = hint(view.mode, state.has_selection());
        let since = match state.anim.hint {
            Some((current, since)) if current == text => since,
            _ => {
                state.anim.hint = Some((text, now));
                now
            }
        };
        let appear = progress(since, now, HINT_TIME);
        animating |= appear < 1.0;
        paint_hint(painter, screen, view, text, drop, fade * appear);
    }

    animating
}

/// The rectangle to keep undimmed, and whether it is a whole monitor.
fn highlight_target(
    state: &SelectionState,
    input: &Input,
    screen: Rect,
    view: &OverlayView,
    dragging: bool,
) -> (Option<Rect>, bool) {
    match view.mode {
        CaptureMode::Area => {
            let rect = match (state.drag_start, state.drag_now) {
                (Some(a), Some(b)) if dragging => Some(Rect::from_two_pos(a, b)),
                _ => match state.selected {
                    Some(Selection::Region(rect, _)) => Some(rect),
                    _ => None,
                },
            };
            (rect, false)
        }
        CaptureMode::Screen => {
            let on = state.selected.is_some() || input.hover.is_some();
            (on.then_some(screen), true)
        }
        CaptureMode::AllScreens => (Some(screen), true),
    }
}

/// Dims everything except `hole`, with four bands.
fn paint_dim(painter: &Painter, screen: Rect, hole: Rect, fade: f32) {
    let dim = DIM.gamma_multiply(fade);
    if hole.area() < 1.0 {
        painter.rect_filled(screen, 0.0, dim);
        return;
    }
    let bands = [
        Rect::from_min_max(screen.min, pos2(screen.max.x, hole.min.y)),
        Rect::from_min_max(pos2(screen.min.x, hole.max.y), screen.max),
        Rect::from_min_max(pos2(screen.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
        Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(screen.max.x, hole.max.y)),
    ];
    for band in bands {
        if band.is_positive() {
            painter.rect_filled(band, 0.0, dim);
        }
    }
}

fn paint_size_label(
    painter: &Painter,
    state: &SelectionState,
    view: &OverlayView,
    screen: Rect,
    hole: Rect,
    dragging: bool,
    fade: f32,
) {
    let px = match (state.drag_start, state.drag_now, state.selected) {
        (Some(a), Some(b), _) if dragging => selection_rect(
            to_px(a, screen, view.view_px),
            to_px(b, screen, view.view_px),
            view.image_size,
        ),
        (_, _, Some(Selection::Region(_, px))) => Some(px),
        _ => None,
    };
    let Some(px) = px else { return };
    let (anchor, at) = if hole.min.y - screen.min.y > 20.0 {
        (Align2::LEFT_BOTTOM, hole.left_top() + vec2(0.0, -5.0))
    } else {
        (Align2::LEFT_TOP, hole.left_top() + vec2(5.0, 5.0))
    };
    let text = format!("{} × {}", px.w, px.h);
    painter.text(
        at + vec2(0.0, 1.0),
        anchor,
        &text,
        FontId::proportional(12.0),
        Color32::from_black_alpha((160.0 * fade) as u8),
    );
    painter.text(
        at,
        anchor,
        text,
        FontId::proportional(12.0),
        Color32::WHITE.gamma_multiply(fade),
    );
}

/// A frosted panel: shadow, the blurred capture behind it, a dark tint and a
/// faint border.
fn glass(painter: &Painter, screen: Rect, view: &OverlayView, rect: Rect, radius: u8, fade: f32) {
    let shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha((110.0 * fade) as u8),
    };
    painter.add(shadow.as_shape(rect, radius));
    let to_uv = |p: Pos2| {
        let t = (p - screen.min) / screen.size();
        pos2(t.x * view_uv_max(view).x, t.y * view_uv_max(view).y)
    };
    let uv = Rect::from_min_max(to_uv(rect.min), to_uv(rect.max));
    painter.add(
        RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(fade))
            .with_texture(view.blurred.id(), uv),
    );
    painter.rect_filled(rect, radius, GLASS_TINT.gamma_multiply(fade));
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, GLASS_BORDER.gamma_multiply(fade)),
        StrokeKind::Inside,
    );
}

fn view_uv_max(view: &OverlayView) -> Vec2 {
    vec2(
        view.view_px[0] as f32 / view.image_size[0] as f32,
        view.view_px[1] as f32 / view.image_size[1] as f32,
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_mode_bar(
    ctx: &egui::Context,
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    pill: Rect,
    hovered: Option<CaptureMode>,
    drop: Vec2,
    fade: f32,
) {
    let buttons = mode_bar(screen).map(|(m, r)| (m, r.translate(drop)));
    let panel = buttons[0].1.union(buttons[2].1).expand(BAR_PADDING);
    glass(painter, screen, view, panel, PANEL_RADIUS, fade);

    for (mode, rect) in buttons {
        let hover = ctx.animate_bool_with_time(
            Id::unique(("mode-hover", mode as usize)),
            hovered == Some(mode),
            HOVER_TIME,
        );
        if hover > 0.0 && mode != view.mode {
            painter.rect_filled(rect, BUTTON_RADIUS, HOVER.gamma_multiply(hover * fade));
        }
    }
    let glow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: ACCENT.gamma_multiply(0.45 * fade),
    };
    painter.add(glow.as_shape(pill, BUTTON_RADIUS));
    painter.rect_filled(pill, BUTTON_RADIUS, ACCENT.gamma_multiply(fade));
    // A lighter top edge gives the pill some depth.
    painter.rect_stroke(
        pill,
        BUTTON_RADIUS,
        Stroke::new(1.0, ACCENT_LIGHT.gamma_multiply(0.6 * fade)),
        StrokeKind::Inside,
    );

    for (mode, rect) in buttons {
        let active = rect.intersect(pill).area() / rect.area();
        let color = lerp_color(TEXT_MUTED, Color32::WHITE, active).gamma_multiply(fade);
        let font = FontId::proportional(13.5);
        let galley = painter.layout_no_wrap(mode.label().to_owned(), font, color);
        let width = ICON + 7.0 + galley.size().x;
        let left = rect.center().x - width / 2.0;
        let icon =
            Rect::from_center_size(pos2(left + ICON / 2.0, rect.center().y), vec2(ICON, ICON));
        paint_mode_icon(painter, mode, icon, color);
        painter.galley(
            pos2(left + ICON + 7.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| lerp(f32::from(x)..=f32::from(y), t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Line icons: a dashed rectangle, a monitor, two monitors.
fn paint_mode_icon(painter: &Painter, mode: CaptureMode, r: Rect, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    match mode {
        CaptureMode::Area => {
            let b = r.shrink2(vec2(0.5, 2.0));
            let corners = [
                b.left_top(),
                b.right_top(),
                b.right_bottom(),
                b.left_bottom(),
                b.left_top(),
            ];
            painter.extend(Shape::dashed_line(&corners, stroke, 2.5, 2.0));
        }
        CaptureMode::Screen => {
            let display = Rect::from_min_max(
                r.left_top() + vec2(0.0, 1.0),
                pos2(r.right(), r.top() + 10.0),
            );
            painter.rect_stroke(display, 2.0, stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    pos2(r.center().x, display.bottom()),
                    pos2(r.center().x, r.bottom() - 0.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(r.center().x - 3.5, r.bottom() - 0.5),
                    pos2(r.center().x + 3.5, r.bottom() - 0.5),
                ],
                stroke,
            );
        }
        CaptureMode::AllScreens => {
            let small = Rect::from_min_max(
                pos2(r.left(), r.top() + 4.0),
                pos2(r.left() + 5.5, r.top() + 9.0),
            );
            let big = Rect::from_min_max(
                pos2(r.left() + 7.0, r.top() + 2.0),
                pos2(r.right(), r.top() + 9.5),
            );
            painter.rect_stroke(small, 1.5, stroke, StrokeKind::Middle);
            painter.rect_stroke(big, 1.5, stroke, StrokeKind::Middle);
            painter.line_segment(
                [
                    pos2(r.left() + 1.0, r.bottom() - 1.0),
                    pos2(r.right() - 1.0, r.bottom() - 1.0),
                ],
                stroke,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_toolbar(
    ctx: &egui::Context,
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    bar: Toolbar,
    hovered: Option<ToolbarButton>,
    pop: f32,
    fade: f32,
) {
    // Grow from 85% around the corner nearest the selection.
    let anchor = bar.panel().right_top();
    let scale = lerp(0.85..=1.0, pop);
    let grow = |r: Rect| {
        Rect::from_min_max(
            anchor + (r.min - anchor) * scale,
            anchor + (r.max - anchor) * scale,
        )
    };
    let alpha = fade * pop;
    glass(
        painter,
        screen,
        view,
        grow(bar.panel()),
        PANEL_RADIUS,
        alpha,
    );
    for (rect, button) in [
        (bar.cancel, ToolbarButton::Cancel),
        (bar.confirm, ToolbarButton::Confirm),
    ] {
        let rect = grow(rect);
        let hover = ctx.animate_bool_with_time(
            Id::unique(("tool-hover", button as usize)),
            hovered == Some(button),
            HOVER_TIME,
        );
        if hover > 0.0 {
            painter.rect_filled(rect, BUTTON_RADIUS, HOVER.gamma_multiply(hover * alpha));
        }
        let c = rect.center();
        let r = BUTTON * 0.2 * scale;
        match button {
            ToolbarButton::Cancel => {
                let stroke = Stroke::new(2.0, CANCEL.gamma_multiply(alpha));
                painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
                painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], stroke);
            }
            ToolbarButton::Confirm => {
                let stroke = Stroke::new(2.2, CONFIRM.gamma_multiply(alpha));
                let corner = c + vec2(-r * 0.25, r * 0.8);
                painter.line_segment([c + vec2(-r * 1.05, 0.0), corner], stroke);
                painter.line_segment([corner, c + vec2(r * 1.1, -r * 0.85)], stroke);
            }
        }
    }
}

/// A small frosted pill under the mode bar explaining what to do next.
fn paint_hint(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    text: &str,
    drop: Vec2,
    fade: f32,
) {
    if fade <= 0.0 {
        return;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.5),
        TEXT.gamma_multiply(fade),
    );
    let top = screen.min.y + MODE_BAR_TOP + BUTTON + BAR_PADDING + 10.0;
    let size = galley.size() + vec2(26.0, 12.0);
    let pill =
        Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, top), size).translate(drop);
    glass(
        painter,
        screen,
        view,
        pill,
        CornerRadius::same(255).nw,
        fade,
    );
    painter.galley(
        pill.center() - galley.size() / 2.0,
        galley,
        TEXT.gamma_multiply(fade),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    const IMAGE: [u32; 2] = [200, 200];

    struct Harness {
        ctx: egui::Context,
        texture: egui::TextureHandle,
        state: SelectionState,
        screen: egui::Vec2,
        view: [u32; 2],
        mode: CaptureMode,
        /// Input time of the next frame; `None` lets egui pick.
        time: Option<f64>,
        repaint_requested: bool,
    }

    impl Harness {
        fn new() -> Self {
            Self::with_view(vec2(100., 100.), IMAGE)
        }

        /// A window of `screen` points showing the top-left `view` pixels of
        /// the capture.
        fn with_view(screen: egui::Vec2, view: [u32; 2]) -> Self {
            let ctx = egui::Context::default();
            let texture = ctx.load_texture(
                "capture",
                egui::ColorImage::filled([2, 2], egui::Color32::GRAY),
                egui::TextureOptions::NEAREST,
            );
            Self {
                ctx,
                texture,
                state: SelectionState::default(),
                screen,
                view,
                mode: CaptureMode::Area,
                time: None,
                repaint_requested: false,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.screen)),
                time: self.time,
                events,
                ..Default::default()
            };
            let mut outcome = None;
            let view = OverlayView {
                capture: &self.texture,
                blurred: &self.texture,
                image_size: IMAGE,
                view_px: self.view,
                mode: self.mode,
            };
            let output = self.ctx.run_ui(input, |ui| {
                outcome = overlay_ui(ui, &mut self.state, &view);
            });
            self.repaint_requested = output
                .viewport_output
                .values()
                .any(|v| v.repaint_delay.is_zero());
            output.drop_without_applying_deltas();
            outcome
        }

        fn frame_at(&mut self, time: f64, events: Vec<Event>) -> Option<OverlayOutcome> {
            self.time = Some(time);
            self.frame(events)
        }
    }

    fn button(x: f32, y: f32, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: pos2(x, y),
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn moved(x: f32, y: f32) -> Event {
        Event::PointerMoved(pos2(x, y))
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(x: f32, y: f32) -> Vec<Event> {
        vec![
            moved(x, y),
            button(x, y, PointerButton::Primary, true),
            button(x, y, PointerButton::Primary, false),
        ]
    }

    /// Drags from (10,10) to (50,40) points = image px (20,20)-(100,80).
    fn select(h: &mut Harness) {
        assert_eq!(
            h.frame(vec![
                moved(10., 10.),
                button(10., 10., PointerButton::Primary, true)
            ]),
            None
        );
        assert_eq!(h.frame(vec![moved(50., 40.)]), None);
        assert_eq!(
            h.frame(vec![button(50., 40., PointerButton::Primary, false)]),
            None
        );
    }

    const SELECTED: PxRect = PxRect {
        x: 20,
        y: 20,
        w: 80,
        h: 60,
    };

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(100., 100.))
    }

    fn selection_points() -> Rect {
        Rect::from_min_max(pos2(10., 10.), pos2(50., 40.))
    }

    fn drag(h: &mut Harness, from: (f32, f32), to: (f32, f32)) {
        h.frame(vec![
            moved(from.0, from.1),
            button(from.0, from.1, PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(to.0, to.1)]);
        h.frame(vec![button(to.0, to.1, PointerButton::Primary, false)]);
    }

    fn in_mode(mode: CaptureMode) -> Harness {
        let mut h = Harness::new();
        h.mode = mode;
        h
    }

    #[test]
    fn dragging_inside_the_selection_moves_it() {
        let mut h = Harness::new();
        select(&mut h);
        // Grab above the mode bar (y 16..48 on this small test screen).
        drag(&mut h, (30., 12.), (40., 22.));
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 40,
                y: 40,
                w: 80,
                h: 60
            })
        );
    }

    #[test]
    fn moving_stays_on_screen() {
        let mut h = Harness::new();
        select(&mut h);
        drag(&mut h, (30., 12.), (95., 98.));
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 120,
                y: 140,
                w: 80,
                h: 60
            })
        );
    }

    #[test]
    fn a_click_inside_the_selection_keeps_it() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(click(30., 12.));
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn moving_past_the_screen_edge_hands_the_selection_off() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![
            moved(30., 12.),
            button(30., 12., PointerButton::Primary, true),
        ]);
        // Grabbed 40x4 px from the selection's top-left; it's 80x60 px.
        assert_eq!(
            h.frame(vec![moved(150., 25.)]),
            Some(OverlayOutcome::MovedOut {
                size_px: [80, 60],
                grab_px: [40., 4.],
            })
        );
        // Reported once, not on every frame while outside.
        assert_eq!(h.frame(vec![moved(160., 25.)]), None);
    }

    #[test]
    fn an_adopted_move_follows_the_pointer_and_lands_on_release() {
        let mut h = Harness::new();
        h.state.adopt_move([80, 60], [40., 30.]);
        assert_eq!(h.frame(vec![moved(50., 50.)]), None);
        assert_eq!(
            h.frame(vec![button(50., 50., PointerButton::Primary, false)]),
            None
        );
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 60,
                y: 70,
                w: 80,
                h: 60
            })
        );
    }

    #[test]
    fn opening_animates_then_settles() {
        let mut h = Harness::new();
        h.frame_at(10.0, vec![]);
        assert!(h.repaint_requested);
        // egui itself asks for one follow-up frame; after that it must go idle.
        h.frame_at(11.0, vec![]);
        h.frame_at(12.0, vec![]);
        assert!(!h.repaint_requested);
    }

    #[test]
    fn closing_plays_then_finishes() {
        let mut h = Harness::new();
        h.frame_at(10.0, vec![]);
        h.frame_at(11.0, vec![]);
        h.state.begin_close(true);
        h.frame_at(12.0, vec![]);
        assert!(h.repaint_requested);
        assert!(!h.state.close_finished());
        h.frame_at(13.0, vec![]);
        assert!(h.state.close_finished());
    }

    #[test]
    fn input_is_ignored_while_closing() {
        let mut h = Harness::new();
        h.frame_at(10.0, vec![]);
        h.state.begin_close(false);
        assert_eq!(h.frame_at(10.01, vec![key(Key::Escape)]), None);
        assert_eq!(h.frame_at(10.02, vec![key(Key::Num2)]), None);
    }

    #[test]
    fn switching_mode_keeps_the_overlay_state_but_drops_the_selection() {
        let mut h = Harness::new();
        select(&mut h);
        h.state.clear_selection();
        assert_eq!(h.state.selected(), None);
    }

    #[test]
    fn mode_bar_click_switches_mode() {
        let mut h = Harness::new();
        let bar = mode_bar(screen());
        let c = bar[1].1.center();
        assert_eq!(bar[1].0, CaptureMode::Screen);
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Screen))
        );
        assert_eq!(h.state.selected(), None);
    }

    #[test]
    fn number_keys_switch_mode() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![key(Key::Num2)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Screen))
        );
        assert_eq!(
            h.frame(vec![key(Key::Num3)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::AllScreens))
        );
        assert_eq!(
            h.frame(vec![key(Key::Num1)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Area))
        );
    }

    #[test]
    fn screen_mode_click_selects_whole_screen() {
        let mut h = in_mode(CaptureMode::Screen);
        assert_eq!(h.frame(click(30., 60.)), None);
        let full = PxRect {
            x: 0,
            y: 0,
            w: 200,
            h: 200,
        };
        assert_eq!(h.state.selected(), Some(full));
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::Selected(full))
        );
    }

    #[test]
    fn screen_mode_selects_full_capture_even_when_window_is_short() {
        let mut h = Harness::with_view(vec2(100., 99.), [200, 198]);
        h.mode = CaptureMode::Screen;
        h.frame(click(30., 60.));
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 0,
                y: 0,
                w: 200,
                h: 200
            })
        );
    }

    #[test]
    fn all_screens_click_then_confirm() {
        let mut h = in_mode(CaptureMode::AllScreens);
        assert_eq!(h.frame(click(30., 60.)), None);
        assert!(h.state.has_selection());
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::SelectedAll)
        );
    }

    #[test]
    fn all_screens_confirm_button() {
        let mut h = in_mode(CaptureMode::AllScreens);
        h.frame(click(30., 60.));
        let c = toolbar(screen(), screen()).confirm.center();
        assert_eq!(h.frame(click(c.x, c.y)), Some(OverlayOutcome::SelectedAll));
    }

    #[test]
    fn clicking_the_mode_bar_does_not_start_a_selection() {
        let mut h = Harness::new();
        let c = mode_bar(screen())[0].1.center();
        h.frame(vec![
            moved(c.x, c.y),
            button(c.x, c.y, PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(90., 90.)]);
        h.frame(vec![button(90., 90., PointerButton::Primary, false)]);
        assert_eq!(h.state.selected(), None);
    }

    #[test]
    fn hints_match_mode_and_selection() {
        assert_eq!(
            hint(CaptureMode::Area, false),
            "Drag to select an area  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::Screen, false),
            "Click a screen to select it  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::AllScreens, false),
            "Click to select all screens  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::Area, true),
            "Enter to copy  ·  Esc to cancel  ·  Drag to select again"
        );
        assert_eq!(
            hint(CaptureMode::Screen, true),
            "Enter to copy  ·  Esc to cancel"
        );
    }

    #[test]
    fn window_one_row_short_still_maps_one_to_one() {
        // 200x200 capture, window shows the top 200x198 px in 100x99 points.
        let mut h = Harness::with_view(vec2(100., 99.), [200, 198]);
        drag(&mut h, (10., 10.), (50., 40.));
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn dragging_past_the_bottom_edge_reaches_the_last_row() {
        let mut h = Harness::with_view(vec2(100., 99.), [200, 198]);
        drag(&mut h, (10., 90.), (50., 150.));
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 20,
                y: 180,
                w: 80,
                h: 20
            })
        );
    }

    #[test]
    fn release_keeps_selection_open() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn confirm_button_copies_selection() {
        let mut h = Harness::new();
        select(&mut h);
        let c = toolbar(selection_points(), screen()).confirm.center();
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::Selected(SELECTED))
        );
    }

    #[test]
    fn enter_copies_selection() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::Selected(SELECTED))
        );
    }

    #[test]
    fn enter_without_selection_does_nothing() {
        let mut h = Harness::new();
        assert_eq!(h.frame(vec![key(Key::Enter)]), None);
    }

    #[test]
    fn cancel_button_cancels() {
        let mut h = Harness::new();
        select(&mut h);
        let c = toolbar(selection_points(), screen()).cancel.center();
        assert_eq!(h.frame(click(c.x, c.y)), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn new_drag_replaces_selection() {
        let mut h = Harness::new();
        select(&mut h);
        // Starts below the toolbar, which sits at y 48..80 here.
        assert_eq!(
            h.frame(vec![
                moved(60., 82.),
                button(60., 82., PointerButton::Primary, true)
            ]),
            None
        );
        assert_eq!(h.frame(vec![moved(80., 98.)]), None);
        assert_eq!(
            h.frame(vec![button(80., 98., PointerButton::Primary, false)]),
            None
        );
        assert_eq!(
            h.state.selected(),
            Some(PxRect {
                x: 120,
                y: 164,
                w: 40,
                h: 32
            })
        );
    }

    #[test]
    fn stray_click_keeps_previous_selection() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(h.frame(click(80., 80.)), None);
        assert_eq!(h.state.selected(), Some(SELECTED));
    }

    #[test]
    fn toolbar_goes_below_selection_when_there_is_room() {
        let sel = Rect::from_min_max(pos2(200., 10.), pos2(500., 40.));
        let t = toolbar(sel, Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.)));
        assert!(t.cancel.min.y > 40. && t.confirm.min.y > 40.);
        assert!(t.cancel.max.x < t.confirm.min.x);
        assert!((t.confirm.max.x - 500.).abs() < 0.01);
    }

    #[test]
    fn toolbar_stays_on_screen_near_left_edge() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.));
        let t = toolbar(Rect::from_min_max(pos2(0., 10.), pos2(20., 40.)), screen);
        assert!(screen.contains_rect(t.cancel) && screen.contains_rect(t.confirm));
    }

    #[test]
    fn toolbar_stays_on_screen_at_bottom_edge() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.));
        let t = toolbar(
            Rect::from_min_max(pos2(100., 900.), pos2(400., 999.)),
            screen,
        );
        assert!(screen.contains_rect(t.cancel) && screen.contains_rect(t.confirm));
    }

    #[test]
    fn click_without_selection_keeps_overlay_open() {
        let mut h = Harness::new();
        assert_eq!(h.frame(click(10., 10.)), None);
        assert_eq!(h.state.selected(), None);
    }

    #[test]
    fn escape_cancels() {
        let mut h = Harness::new();
        let esc = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(h.frame(vec![esc]), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn right_click_cancels() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![
                moved(10., 10.),
                button(10., 10., PointerButton::Secondary, true)
            ]),
            Some(OverlayOutcome::Cancelled)
        );
    }
}
