//! One monitor's overlay for one frame: the frozen capture, the dimmed part of
//! the shared desktop selection that falls on this monitor, the capture-mode
//! bar, hints and the confirm/cancel toolbar, with the open, switch and close
//! animations. Independent of windows and GPU so it can be tested headless.

use crate::anim::{Tween, progress};
use crate::desktop::{DeskRect, Desktop};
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
const FRAME_RADIUS: u8 = 10;

// Timing, in seconds.
const OPEN_TIME: f32 = 0.16;
const CLOSE_TIME: f32 = 0.14;
const FLASH_TIME: f32 = 0.22;
const SWITCH_TIME: f32 = 0.24;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayOutcome {
    /// Copy this rectangle of the desktop.
    Copy(DeskRect),
    Cancelled,
    /// The user picked another mode (already applied to the desktop).
    ModeChanged(CaptureMode),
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
    /// This overlay's monitor: its index in the desktop and its top-left
    /// corner in global physical pixels.
    pub monitor: usize,
    pub origin: Pos2,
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
enum Pressed {
    Toolbar(ToolbarButton),
    Mode(CaptureMode),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Closing {
    /// Set on the first closing frame.
    start: Option<f64>,
    /// Flash the selection (it was copied) before fading out.
    flash: bool,
    finished: bool,
}

/// One overlay's own state: the button a press started on and its
/// animations. The selection itself lives in the shared `Desktop`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OverlayState {
    pressed: Option<Pressed>,
    /// A drag or move started on this monitor's window.
    dragging_here: bool,
    opened_at: Option<f64>,
    closing: Option<Closing>,
    pill: Option<Tween<Rect>>,
    tools_since: Option<f64>,
    hint: Option<(&'static str, f64)>,
}

impl OverlayState {
    /// Starts the close animation; input is ignored from now on.
    pub fn begin_close(&mut self, flash: bool) {
        if self.closing.is_none() {
            self.closing = Some(Closing {
                start: None,
                flash,
                finished: false,
            });
        }
    }

    pub fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// The close animation has played to the end; hide the window.
    pub fn close_finished(&self) -> bool {
        self.closing.is_some_and(|c| c.finished)
    }

    /// The window saw the primary button go up (or lost focus) on its own,
    /// outside egui, which drops a release once it has lost the pointer
    /// position. Ends a drag or move that started on this window.
    pub fn primary_released(&mut self, desk: &mut Desktop) {
        if self.dragging_here {
            self.dragging_here = false;
            desk.release_at_pointer();
        }
    }
}

/// Local window points ↔ global desktop pixels for one monitor.
#[derive(Clone, Copy)]
struct Mapping {
    screen: Rect,
    origin: Pos2,
    px_per_point: Vec2,
}

impl Mapping {
    fn new(screen: Rect, view: &OverlayView) -> Self {
        let px_per_point = vec2(
            view.view_px[0] as f32 / screen.width(),
            view.view_px[1] as f32 / screen.height(),
        );
        Self {
            screen,
            origin: view.origin,
            px_per_point,
        }
    }

    fn to_global(self, p: Pos2) -> Pos2 {
        self.origin + (p - self.screen.min) * self.px_per_point
    }

    fn to_local(self, g: Pos2) -> Pos2 {
        self.screen.min + (g - self.origin) / self.px_per_point
    }

    fn rect_to_local(self, r: Rect) -> Rect {
        Rect::from_min_max(self.to_local(r.min), self.to_local(r.max))
    }
}

/// Draws one overlay frame and reports what the user did.
///
/// Pointer input goes to the shared `desk` in global pixels, so a drag can
/// cross monitors: the window where a drag started keeps receiving the
/// pointer even outside its monitor. The ✓ button or Enter returns `Copy`;
/// ✕, Esc or right click returns `Cancelled`; the mode bar or keys 1/2/3
/// switch mode. `now` is a clock shared by every overlay, in seconds. After
/// `begin_close` input is ignored and the close animation plays.
pub fn overlay_ui(
    ui: &mut egui::Ui,
    state: &mut OverlayState,
    desk: &mut Desktop,
    view: &OverlayView,
    now: f64,
) -> Option<OverlayOutcome> {
    let map = Mapping::new(ui.ctx().content_rect(), view);
    let input = if state.is_closing() {
        Input::default()
    } else {
        read_input(ui.ctx())
    };
    let outcome = handle_input(state, desk, &input, map, view);
    if paint(ui, state, desk, &input, map, view, now) {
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
    /// The pointer actually moved (`Some(p)`) or left (`None`) this frame.
    pointer_event: Option<Option<Pos2>>,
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
        pointer_event: i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerMoved(p) => Some(Some(*p)),
            egui::Event::PointerGone => Some(None),
            _ => None,
        }),
    })
}

/// This monitor's toolbar, if the selection's toolbar is shown here.
fn toolbar_here(desk: &Desktop, map: Mapping, view: &OverlayView) -> Option<Toolbar> {
    if desk.is_dragging() || desk.toolbar_monitor() != Some(view.monitor) {
        return None;
    }
    let sel = map.rect_to_local(desk.selection()?);
    Some(toolbar(sel.intersect(map.screen), map.screen))
}

fn handle_input(
    state: &mut OverlayState,
    desk: &mut Desktop,
    input: &Input,
    map: Mapping,
    view: &OverlayView,
) -> Option<OverlayOutcome> {
    if input.escape || input.right_click {
        desk.clear();
        return Some(OverlayOutcome::Cancelled);
    }
    if let Some(mode) = input.mode_key {
        desk.set_mode(mode);
        return Some(OverlayOutcome::ModeChanged(mode));
    }
    if input.enter
        && let Some(rect) = desk.confirm()
    {
        return Some(OverlayOutcome::Copy(rect));
    }

    // Pointer position, in global pixels, only from real movement: a window
    // that merely keeps drawing must not re-claim a pointer that has moved to
    // another monitor. While a drag started here, this window keeps getting
    // the pointer even past its monitor's edge.
    if let Some(update) = input.pointer_event {
        desk.pointer_moved(view.monitor, update.map(|p| map.to_global(p)));
    }

    let bar = toolbar_here(desk, map, view);
    if input.pressed
        && let Some(p) = input.pos
    {
        // The toolbar is drawn over the mode bar, so it wins where they overlap.
        let controls_here = desk.controls_monitor() == view.monitor;
        state.pressed = bar
            .and_then(|b| b.hit(p))
            .map(Pressed::Toolbar)
            .or_else(|| {
                controls_here
                    .then(|| mode_bar_hit(map.screen, p))
                    .flatten()
                    .map(Pressed::Mode)
            });
        if state.pressed.is_none() {
            desk.press(map.to_global(p));
            state.dragging_here = desk.is_dragging();
        }
    }

    if !input.released {
        return None;
    }
    match state.pressed.take() {
        Some(Pressed::Mode(mode)) => {
            if input.pos.and_then(|p| mode_bar_hit(map.screen, p)) == Some(mode) {
                desk.set_mode(mode);
                return Some(OverlayOutcome::ModeChanged(mode));
            }
        }
        Some(Pressed::Toolbar(button)) => {
            if bar.zip(input.pos).and_then(|(b, p)| b.hit(p)) == Some(button) {
                return match button {
                    ToolbarButton::Confirm => desk.confirm().map(OverlayOutcome::Copy),
                    ToolbarButton::Cancel => {
                        desk.clear();
                        Some(OverlayOutcome::Cancelled)
                    }
                };
            }
        }
        None => {
            if let Some(p) = input.pos
                && state.dragging_here
            {
                desk.release(map.to_global(p));
            }
            state.dragging_here = false;
        }
    }
    None
}

/// Draws the frame; returns whether an animation is still running.
fn paint(
    ui: &egui::Ui,
    state: &mut OverlayState,
    desk: &mut Desktop,
    input: &Input,
    map: Mapping,
    view: &OverlayView,
    now: f64,
) -> bool {
    let ctx = ui.ctx();
    let painter = ui.painter();
    let screen = map.screen;
    let mode = desk.mode();
    let mut animating = false;

    // Opening / closing envelope.
    let opened_at = *state.opened_at.get_or_insert(now);
    let open = progress(opened_at, now, OPEN_TIME);
    animating |= open < 1.0;
    let mut fade = open;
    let mut flash = 0.0;
    if let Some(closing) = state.closing.as_mut() {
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
    let view_uv = Rect::from_min_max(pos2(0.0, 0.0), view_uv_max(view).to_pos2());
    painter.image(view.capture.id(), screen, view_uv, Color32::WHITE);

    // The shared highlight, mapped onto this monitor.
    let highlight = desk.highlight(now).map(|r| map.rect_to_local(r));
    animating |= desk.is_animating(now);
    let hole = highlight.map_or(Rect::NOTHING, |r| r.intersect(screen));
    match mode {
        CaptureMode::Area => {
            let cut = if hole.is_positive() {
                hole
            } else {
                Rect::NOTHING
            };
            paint_dim(painter, screen, cut, fade);
            if let Some(rect) = highlight
                && hole.is_positive()
            {
                let stroke = Stroke::new(1.0, Color32::WHITE.gamma_multiply(fade));
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
            }
        }
        CaptureMode::Screen | CaptureMode::AllScreens => {
            // Each monitor cross-fades between dimmed and lit, frame included.
            let lit = desk.lit(view.monitor, now);
            paint_dim(painter, screen, Rect::NOTHING, fade * (1.0 - lit));
            paint_frame(painter, screen, fade * lit);
        }
    }
    if mode == CaptureMode::Area
        && desk.label_monitor() == Some(view.monitor)
        && let Some(rect) = desk.current_rect()
    {
        let size = DeskRect::covering(rect);
        paint_size_label(painter, screen, map.rect_to_local(rect), size, fade);
    }
    if flash > 0.0 && hole.is_positive() {
        painter.rect_filled(hole, 0.0, Color32::WHITE.gamma_multiply(0.55 * flash));
    }

    // Cursor.
    let bar = toolbar_here(desk, map, view);
    let hovered_tool = bar.zip(input.hover).and_then(|(b, p)| b.hit(p));
    let controls_here = desk.controls_monitor() == view.monitor;
    let hovered_mode = input
        .hover
        .filter(|_| hovered_tool.is_none() && controls_here)
        .and_then(|p| mode_bar_hit(screen, p));
    let over_selection = mode == CaptureMode::Area
        && matches!((desk.selection(), input.hover),
            (Some(sel), Some(p)) if sel.contains(map.to_global(p)));
    ctx.set_cursor_icon(if hovered_tool.is_some() || hovered_mode.is_some() {
        CursorIcon::PointingHand
    } else if desk.is_moving() || (over_selection && !desk.is_dragging()) {
        CursorIcon::Move
    } else if mode == CaptureMode::Area {
        CursorIcon::Crosshair
    } else {
        CursorIcon::Default
    });

    // Mode bar: slides down into place while opening; the pill slides between modes.
    let drop = vec2(0.0, -8.0 * (1.0 - open));
    let target_pill = mode_button(screen, mode);
    let pill = state.pill.get_or_insert_with(|| Tween::new(target_pill));
    pill.set(target_pill, now, SWITCH_TIME);
    animating |= pill.is_animating(now);
    let pill_rect = pill.value(now).translate(drop);
    if controls_here {
        paint_mode_bar(
            ctx,
            painter,
            screen,
            view,
            mode,
            pill_rect,
            hovered_mode,
            drop,
            fade,
        );
    }

    // Toolbar pops in when a selection appears.
    match (bar, state.tools_since) {
        (Some(_), None) => state.tools_since = Some(now),
        (None, Some(_)) => state.tools_since = None,
        _ => {}
    }
    if let (Some(bar), Some(since)) = (bar, state.tools_since) {
        let pop = progress(since, now, POP_TIME);
        animating |= pop < 1.0;
        paint_toolbar(ctx, painter, screen, view, bar, hovered_tool, pop, fade);
    }

    // Hint fades in whenever its text changes.
    if controls_here && !desk.is_dragging() {
        let text = hint(mode, desk.has_selection());
        let since = match state.hint {
            Some((current, since)) if current == text => since,
            _ => {
                state.hint = Some((text, now));
                now
            }
        };
        let appear = progress(since, now, HINT_TIME);
        animating |= appear < 1.0;
        paint_hint(painter, screen, view, text, drop, fade * appear);
    }

    animating
}

/// The Screen / All screens frame: a rounded purple border with a soft glow
/// fading inwards (the frame hugs the monitor's edge, so it can't glow out).
fn paint_frame(painter: &Painter, rect: Rect, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    const GLOW: [(f32, f32); 4] = [(3.0, 0.22), (6.0, 0.12), (10.0, 0.06), (15.0, 0.03)];
    for (inset, strength) in GLOW {
        let r = rect.shrink(inset);
        if r.is_positive() {
            let stroke = Stroke::new(4.0, ACCENT.gamma_multiply(strength * alpha));
            painter.rect_stroke(r, FRAME_RADIUS, stroke, StrokeKind::Middle);
        }
    }
    let stroke = Stroke::new(2.5, ACCENT_LIGHT.gamma_multiply(alpha));
    painter.rect_stroke(rect, FRAME_RADIUS, stroke, StrokeKind::Inside);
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

fn paint_size_label(painter: &Painter, screen: Rect, rect: Rect, size: DeskRect, fade: f32) {
    let (anchor, at) = if rect.min.y - screen.min.y > 20.0 {
        (Align2::LEFT_BOTTOM, rect.left_top() + vec2(0.0, -5.0))
    } else {
        (Align2::LEFT_TOP, rect.left_top() + vec2(5.0, 5.0))
    };
    let at = pos2(at.x.max(screen.min.x + 4.0), at.y);
    let text = format!("{} × {}", size.w, size.h);
    let font = FontId::proportional(12.0);
    let shadow = Color32::from_black_alpha((160.0 * fade) as u8);
    painter.text(at + vec2(0.0, 1.0), anchor, &text, font.clone(), shadow);
    painter.text(at, anchor, text, font, Color32::WHITE.gamma_multiply(fade));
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
    current: CaptureMode,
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
        if hover > 0.0 && mode != current {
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

    /// One overlay window over a desktop of two monitors (in global pixels):
    /// monitor 0 is 200x200 at (0,0); monitor 1 is 200x200 to its left. The
    /// window is 100x100 points, so 2 px per point.
    struct Harness {
        ctx: egui::Context,
        texture: egui::TextureHandle,
        state: OverlayState,
        desk: Desktop,
        monitor: usize,
        time: f64,
        repaint_requested: bool,
    }

    fn monitors() -> Vec<Rect> {
        vec![
            Rect::from_min_size(pos2(0., 0.), vec2(200., 200.)),
            Rect::from_min_size(pos2(-200., 0.), vec2(200., 200.)),
        ]
    }

    impl Harness {
        fn new() -> Self {
            Self::on(0, CaptureMode::Area)
        }

        fn on(monitor: usize, mode: CaptureMode) -> Self {
            let ctx = egui::Context::default();
            let texture = ctx.load_texture(
                "capture",
                egui::ColorImage::filled([2, 2], egui::Color32::GRAY),
                egui::TextureOptions::NEAREST,
            );
            Self {
                ctx,
                texture,
                state: OverlayState::default(),
                desk: Desktop::new(monitors(), mode, None),
                monitor,
                time: 0.0,
                repaint_requested: false,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            self.time += 0.01;
            let time = self.time;
            self.frame_at(time, events)
        }

        fn frame_at(&mut self, time: f64, events: Vec<Event>) -> Option<OverlayOutcome> {
            self.time = time;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(100., 100.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let origin = monitors()[self.monitor].min;
            let view = OverlayView {
                capture: &self.texture,
                blurred: &self.texture,
                image_size: [200, 200],
                view_px: [200, 200],
                monitor: self.monitor,
                origin,
            };
            let mut outcome = None;
            let output = self.ctx.run_ui(input, |ui| {
                outcome = overlay_ui(ui, &mut self.state, &mut self.desk, &view, time);
            });
            self.repaint_requested = output
                .viewport_output
                .values()
                .any(|v| v.repaint_delay.is_zero());
            output.drop_without_applying_deltas();
            outcome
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

    fn drag(h: &mut Harness, from: (f32, f32), to: (f32, f32)) {
        h.frame(vec![
            moved(from.0, from.1),
            button(from.0, from.1, PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(to.0, to.1)]);
        h.frame(vec![button(to.0, to.1, PointerButton::Primary, false)]);
    }

    /// Drags (10,60)-(50,90) points = (20,120)-(100,180) global px, below the
    /// mode bar.
    fn select(h: &mut Harness) {
        drag(h, (10., 60.), (50., 90.));
    }

    const SELECTED: DeskRect = DeskRect {
        x: 20,
        y: 120,
        w: 80,
        h: 60,
    };

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(100., 100.))
    }

    #[test]
    fn a_drag_selects_in_global_pixels() {
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn a_drag_continues_past_the_window_onto_the_next_monitor() {
        // Starting on monitor 0 and dragging to x = -40 points (outside this
        // window, which keeps the pointer while the button is down).
        let mut h = Harness::new();
        drag(&mut h, (30., 60.), (-40., 90.));
        assert_eq!(
            h.desk.confirm(),
            Some(DeskRect {
                x: -80,
                y: 120,
                w: 140,
                h: 60
            })
        );
    }

    #[test]
    fn local_points_map_through_the_monitor_origin() {
        let mut h = Harness::on(1, CaptureMode::Area);
        select(&mut h);
        assert_eq!(
            h.desk.confirm(),
            Some(DeskRect {
                x: -180,
                y: 120,
                w: 80,
                h: 60
            })
        );
    }

    #[test]
    fn enter_copies_and_escape_cancels() {
        let mut h = Harness::new();
        assert_eq!(h.frame(vec![key(Key::Enter)]), None);
        select(&mut h);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::Copy(SELECTED))
        );
        assert_eq!(
            h.frame(vec![key(Key::Escape)]),
            Some(OverlayOutcome::Cancelled)
        );
        assert_eq!(h.desk.confirm(), None);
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

    #[test]
    fn the_confirm_button_copies() {
        let mut h = Harness::new();
        select(&mut h);
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let c = toolbar(sel, screen()).confirm.center();
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::Copy(SELECTED))
        );
    }

    #[test]
    fn the_cancel_button_cancels() {
        let mut h = Harness::new();
        select(&mut h);
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let c = toolbar(sel, screen()).cancel.center();
        assert_eq!(h.frame(click(c.x, c.y)), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn the_toolbar_is_only_on_the_monitor_holding_the_corner() {
        // The selection sits on monitor 0; this window is monitor 1, so
        // clicking where its toolbar would be (below the mode bar) does not
        // confirm anything.
        let mut h = Harness::on(1, CaptureMode::Area);
        h.desk.pointer_moved(0, Some(pos2(20., 40.)));
        h.desk.press(pos2(20., 40.));
        h.desk.release(pos2(100., 80.));
        let sel = Rect::from_min_max(pos2(10., 20.), pos2(50., 40.));
        let c = toolbar(sel, screen()).confirm.center();
        assert!(c.y > 48.0, "toolbar must not overlap the mode bar here");
        assert_eq!(h.frame(click(c.x, c.y)), None);
        assert_eq!(h.desk.confirm().map(|r| r.x), Some(20));
    }

    #[test]
    fn the_mode_bar_switches_mode() {
        let mut h = Harness::new();
        let (mode, rect) = mode_bar(screen())[1];
        let c = rect.center();
        assert_eq!(mode, CaptureMode::Screen);
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Screen))
        );
        assert_eq!(h.desk.mode(), CaptureMode::Screen);
    }

    #[test]
    fn the_mode_bar_is_only_on_the_controls_monitor() {
        // Controls are on monitor 0 (no cursor given); this is monitor 1.
        let mut h = Harness::on(1, CaptureMode::Area);
        let c = mode_bar(screen())[1].1.center();
        assert_eq!(h.frame(click(c.x, c.y)), None);
        assert_eq!(h.desk.mode(), CaptureMode::Area);
    }

    #[test]
    fn number_keys_switch_mode_on_any_monitor() {
        let mut h = Harness::on(1, CaptureMode::Area);
        assert_eq!(
            h.frame(vec![key(Key::Num2)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Screen))
        );
    }

    #[test]
    fn number_keys_switch_mode() {
        let mut h = Harness::new();
        assert_eq!(
            h.frame(vec![key(Key::Num3)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::AllScreens))
        );
        assert_eq!(h.desk.mode(), CaptureMode::AllScreens);
        assert_eq!(
            h.frame(vec![key(Key::Num1)]),
            Some(OverlayOutcome::ModeChanged(CaptureMode::Area))
        );
    }

    #[test]
    fn pressing_the_mode_bar_does_not_start_a_selection() {
        let mut h = Harness::new();
        let c = mode_bar(screen())[0].1.center();
        drag(&mut h, (c.x, c.y), (90., 90.));
        assert_eq!(h.desk.confirm(), None);
    }

    #[test]
    fn a_release_reported_outside_egui_ends_the_drag() {
        // egui drops a button release when it has lost the pointer position
        // (the pointer left the window mid-drag); the window reports it to us
        // directly instead.
        let mut h = Harness::new();
        h.frame(vec![
            moved(10., 60.),
            button(10., 60., PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(50., 90.)]);
        assert!(h.desk.is_dragging());
        h.state.primary_released(&mut h.desk);
        assert!(!h.desk.is_dragging());
        assert_eq!(h.desk.confirm(), Some(SELECTED));
        // A late release from egui changes nothing.
        h.frame(vec![button(70., 95., PointerButton::Primary, false)]);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn a_release_on_another_window_does_not_touch_this_drag() {
        let mut h = Harness::new();
        h.frame(vec![
            moved(10., 60.),
            button(10., 60., PointerButton::Primary, true),
        ]);
        let mut other = OverlayState::default();
        other.primary_released(&mut h.desk);
        assert!(h.desk.is_dragging());
    }

    #[test]
    fn a_window_does_not_pull_the_pointer_back_without_new_movement() {
        // The pointer was over monitor 1, then moved to monitor 0. Monitor
        // 1's window still thinks the pointer is inside (no leave event yet)
        // and keeps drawing frames; it must not claim the pointer again.
        let mut h = Harness::on(1, CaptureMode::Screen);
        h.frame(vec![moved(50., 50.)]);
        h.desk.pointer_moved(0, Some(pos2(100., 100.)));
        h.frame(vec![]);
        h.frame(vec![]);
        assert_eq!(h.desk.highlight(99.0), Some(monitors()[0]));
    }

    #[test]
    fn screen_mode_click_selects_this_monitor() {
        let mut h = Harness::on(1, CaptureMode::Screen);
        h.frame(click(30., 70.));
        assert_eq!(
            h.desk.confirm(),
            Some(DeskRect {
                x: -200,
                y: 0,
                w: 200,
                h: 200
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
    fn toolbar_goes_below_selection_when_there_is_room() {
        let sel = Rect::from_min_max(pos2(200., 10.), pos2(500., 40.));
        let t = toolbar(sel, Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.)));
        assert!(t.cancel.min.y > 40. && t.confirm.min.y > 40.);
        assert!(t.cancel.max.x < t.confirm.min.x);
        assert!((t.confirm.max.x - 500.).abs() < 0.01);
    }

    #[test]
    fn toolbar_stays_on_screen() {
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 1000.));
        for sel in [
            Rect::from_min_max(pos2(100., 900.), pos2(400., 999.)),
            Rect::from_min_max(pos2(0., 10.), pos2(20., 40.)),
            screen,
        ] {
            let t = toolbar(sel, screen);
            assert!(screen.contains_rect(t.cancel) && screen.contains_rect(t.confirm));
        }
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
}
