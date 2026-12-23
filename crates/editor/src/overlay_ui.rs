//! One monitor's overlay for one frame: the frozen capture, the dimmed part of
//! the shared desktop selection that falls on this monitor, the capture-mode
//! bar, hints and the confirm/cancel toolbar, with the open, switch and close
//! animations. Independent of windows and GPU so it can be tested headless.

use crate::anim::{Tween, progress};
use crate::annotation::{
    Annotation, Shape as Drawn, Tool, WIDTHS, label_size, smooth_points, step_ink,
    step_number_size, step_radius,
};
use crate::desktop::{DeskRect, Desktop, Handle};
use crate::edit_bar::{
    BarButton, EditBar, Popover, PopoverLayout, edit_bar, popover_layout, recording_bar, tooltip,
};
use crate::fonts::TEXT_FAMILY;
use crate::keys::{Command, Keymap};
use crate::options::EnterAction;
use crate::picker::{self, Hsv};
use crate::recording::compose::OutputFormat;
use egui::epaint::{RectShape, Shadow};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Painter, PointerButton, Pos2, Rect,
    Shape, Stroke, StrokeKind, TextureId, Vec2, lerp, pos2, vec2,
};

// Palette.
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const ACCENT_LIGHT: Color32 = Color32::from_rgb(167, 139, 250);
const DIM: Color32 = Color32::from_rgba_premultiplied(8, 6, 14, 133);
/// Painted where a see-through overlay must still take clicks.
const CLICK_WASH: Color32 = Color32::from_black_alpha(1);
const GLASS_TINT: Color32 = Color32::from_rgba_premultiplied(13, 12, 18, 148);
const GLASS_BORDER: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
const HOVER: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
const TEXT: Color32 = Color32::from_rgb(236, 233, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(200, 195, 215);
const CONFIRM: Color32 = Color32::from_rgb(74, 222, 128);
const CANCEL: Color32 = Color32::from_rgb(248, 113, 113);
const RECORD: Color32 = Color32::from_rgb(239, 68, 68);
/// How long the Record button takes to pulse once, in seconds.
const RECORD_PULSE: f64 = 1.2;
/// How long Esc waits for its second press while recording, in seconds.
const DISCARD_WAIT: f64 = 3.0;
const DISCARD_NOTICE: &str = "Press again to discard";
const RECORDING_HINT: &str =
    "PrintScreen pauses  ·  Save or Copy to finish  ·  Cancel twice to discard";

// Layout, in points.
const BUTTON: f32 = 32.0;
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
const TOOLTIP_DELAY: f64 = 0.35;
const TOAST_HOLD: f32 = 0.9;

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

/// What to do with the finished selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Whatever the user set Enter to do (see `options::EnterAction`).
    Enter,
    /// Copy to the clipboard.
    Copy,
    /// Save a PNG to the screenshots folder.
    Save,
    /// Ask where to save the PNG.
    SaveAs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayOutcome {
    /// Export this rectangle of the desktop (with its drawings).
    Finish(DeskRect, Action),
    Cancelled,
    /// The user picked another mode (already applied to the desktop).
    ModeChanged(CaptureMode),
    /// The Record button or key: start, pause or resume a recording.
    Record,
    /// The recording's switch: make it this, not what the settings say.
    RecordFormat(OutputFormat),
}

/// What one overlay frame shows.
pub struct OverlayView {
    /// The frozen capture of this monitor.
    pub capture: TextureId,
    /// A small blurred copy of it, drawn behind the glass panels.
    pub blurred: TextureId,
    pub image_size: [u32; 2],
    /// The top-left part of the capture the window shows at 1:1.
    pub view_px: [u32; 2],
    /// This overlay's monitor: its index in the desktop and its top-left
    /// corner in global physical pixels.
    pub monitor: usize,
    pub origin: Pos2,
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

/// The top of the screen the mode bar and the hint under it take up.
fn mode_bar_area(screen: Rect) -> Rect {
    let bar = mode_bar(screen);
    let panel = bar[0].1.union(bar[2].1).expand(BAR_PADDING);
    Rect::from_min_max(panel.min, pos2(panel.max.x, panel.max.y + 44.0))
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

/// The line under the mode bar telling the user what to do next; `enter`
/// is what Enter does.
pub fn hint(mode: CaptureMode, has_selection: bool, enter: EnterAction) -> &'static str {
    use EnterAction::{Copy, CopyAndSave, Save};
    match (mode, has_selection, enter) {
        (CaptureMode::Area, false, _) => "Drag to select an area  ·  Esc to cancel",
        (CaptureMode::Screen, false, _) => "Click a screen to select it  ·  Esc to cancel",
        (CaptureMode::AllScreens, false, _) => "Click to select all screens  ·  Esc to cancel",
        (CaptureMode::Area, true, Copy) => {
            "Enter to copy  ·  Esc to cancel  ·  Drag to select again"
        }
        (CaptureMode::Area, true, Save) => {
            "Enter to save  ·  Esc to cancel  ·  Drag to select again"
        }
        (CaptureMode::Area, true, CopyAndSave) => {
            "Enter to copy and save  ·  Esc to cancel  ·  Drag to select again"
        }
        (_, true, Copy) => "Enter to copy  ·  Esc to cancel",
        (_, true, Save) => "Enter to save  ·  Esc to cancel",
        (_, true, CopyAndSave) => "Enter to copy and save  ·  Esc to cancel",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pressed {
    Bar(BarButton),
    Mode(CaptureMode),
    Swatch(usize),
    Width(usize),
    /// The popover's button that opens or closes its detailed editor.
    EditorButton,
    /// A click outside an open popover, which only closes it.
    Dismiss,
    /// Dragging in the detailed editor: the color square, the hue bar, the
    /// width slider.
    PickSv,
    PickHue,
    PickWidth,
    /// One of the color picker's recent colors.
    Recent(usize),
}

/// The detailed editor's parts, inside the open popover.
#[derive(Debug, Clone, Copy)]
enum EditorLayout {
    Color(picker::ColorLayout),
    Width(picker::WidthLayout),
}

impl EditorLayout {
    fn new(kind: Popover, popover: &PopoverLayout) -> Option<Self> {
        let area = popover.editor?;
        Some(match kind {
            Popover::Color => Self::Color(picker::color_layout(area)),
            Popover::Width => Self::Width(picker::width_layout(area)),
        })
    }

    /// What a press at `p` grabs, if anything.
    fn part_at(&self, p: Pos2) -> Option<Pressed> {
        match self {
            Self::Color(l) if l.square.contains(p) => Some(Pressed::PickSv),
            Self::Color(l) if l.hue.expand(4.0).contains(p) => Some(Pressed::PickHue),
            Self::Color(l) => l.recent_at(p).map(Pressed::Recent),
            Self::Width(l) if l.track.expand2(vec2(8.0, 4.0)).contains(p) => {
                Some(Pressed::PickWidth)
            }
            _ => None,
        }
    }
}

/// What the color picker shows and changes: the custom color, or the color
/// in use as a starting point before there is one.
fn picker_color(desk: &Desktop) -> Color32 {
    desk.custom().color.unwrap_or(desk.style().color)
}

/// What the width slider shows and changes, likewise.
fn slider_width(desk: &Desktop) -> f32 {
    desk.custom().width.unwrap_or(desk.style().width)
}

/// The color being edited as hue, saturation and value: the last one the
/// picker made while it is still that color (so the hue survives dragging
/// to grey or black), else `color`.
fn shown_hsv(state: &OverlayState, color: Color32) -> Hsv {
    state
        .hsv
        .filter(|hsv| hsv.to_color() == color)
        .unwrap_or_else(|| Hsv::from_color(color))
}

/// The id of the color picker's hex field.
fn hex_id() -> Id {
    Id::unique("custom-hex")
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Closing {
    /// Set on the first closing frame.
    start: Option<f64>,
    /// Flash the selection (it was copied) before fading out.
    flash: bool,
    /// A message held on screen before fading out.
    toast: Option<&'static str>,
    finished: bool,
}

/// One overlay's own state: the button a press started on, its open
/// popover, and its animations. The selection itself lives in the shared
/// `Desktop`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OverlayState {
    pressed: Option<Pressed>,
    /// A drag, move or drawing started on this monitor's window.
    dragging_here: bool,
    opened_at: Option<f64>,
    closing: Option<Closing>,
    pill: Option<Tween<Rect>>,
    tool_pill: Option<Tween<Rect>>,
    tools_since: Option<f64>,
    hint: Option<(&'static str, f64)>,
    popover: Option<(Popover, f64)>,
    /// The popover's detailed editor is open, since when (NaN until its
    /// first frame).
    editor: Option<f64>,
    /// See `shown_hsv`.
    hsv: Option<Hsv>,
    /// The current drag in the color picker changed the color: it joins the
    /// recent colors when it ends.
    picked: bool,
    /// The popover's panel as drawn, growing when the editor opens.
    popover_panel: Option<Tween<Rect>>,
    hovered: Option<(BarButton, f64)>,
    /// The editable drawing under the pointer, since when, and whether the
    /// pointer moved onto it (one that turned editable under a still
    /// pointer, like a step just finished, gets no hint).
    edit_hover: Option<(usize, f64, bool)>,
    /// The text being typed on this monitor (from the last frame): a press
    /// on it places the caret instead of reaching the desktop.
    text_rect: Option<Rect>,
    /// A short message over the bar, and when it appeared.
    notice: Option<(&'static str, f64)>,
    /// Only this message shows, and input is ignored (a recording is being
    /// saved), until the overlay closes.
    hold: Option<&'static str>,
    /// The bar and its open popover as last painted, in window points.
    bar_rect: Option<Rect>,
}

impl OverlayState {
    /// Shows only `toast` and ignores input until the overlay closes.
    pub fn hold(&mut self, toast: &'static str) {
        self.hold = Some(toast);
        self.popover = None;
        self.editor = None;
    }

    /// Shows `text` over the bar for a few seconds.
    pub fn notify(&mut self, text: &'static str) {
        // Timed from its first frame.
        self.notice = Some((text, f64::NAN));
    }

    /// The bar (with its open popover) as last painted, in window points.
    pub fn bar_rect(&self) -> Option<Rect> {
        self.bar_rect
    }

    /// Starts the close animation; input is ignored from now on.
    pub fn begin_close(&mut self, flash: bool) {
        self.begin_close_with(flash, None);
    }

    /// Closes after showing `toast` (e.g. "Saved") for a moment.
    pub fn begin_close_with(&mut self, flash: bool, toast: Option<&'static str>) {
        if self.closing.is_none() {
            self.closing = Some(Closing {
                start: None,
                flash,
                toast,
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
    /// position. Ends a drag, move or drawing that started on this window.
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
    let input = if state.is_closing() || state.hold.is_some() {
        Input::default()
    } else {
        read_input(ui.ctx(), desk.keymap())
    };
    let outcome = handle_input(state, desk, &input, map, view, now);
    if paint(ui, state, desk, &input, map, view, now) {
        ui.ctx().request_repaint();
    }
    if state.is_closing() {
        state.text_rect = None;
    } else {
        text_editor(ui, state, desk, map);
        hex_editor(ui, state, desk, map, view, now);
    }
    outcome
}

/// The open popover on this monitor and its layout.
fn popover_here(
    state: &OverlayState,
    desk: &Desktop,
    map: Mapping,
    view: &OverlayView,
) -> Option<(Popover, PopoverLayout)> {
    let bar = bar_here(desk, map, view)?;
    let (kind, _) = state.popover?;
    Some((
        kind,
        popover_layout(
            kind,
            desk.palette().len(),
            &bar,
            map.screen,
            state.editor.is_some(),
        ),
    ))
}

/// The open detailed editor on this monitor and its layout.
fn editor_here(
    state: &OverlayState,
    desk: &Desktop,
    map: Mapping,
    view: &OverlayView,
) -> Option<(Popover, EditorLayout)> {
    let (kind, popover) = popover_here(state, desk, map, view)?;
    EditorLayout::new(kind, &popover).map(|layout| (kind, layout))
}

/// The color picker's hex field, when the picker is open here.
fn hex_editor(
    ui: &mut egui::Ui,
    state: &mut OverlayState,
    desk: &mut Desktop,
    map: Mapping,
    view: &OverlayView,
    now: f64,
) {
    let Some((Popover::Color, EditorLayout::Color(layout))) = editor_here(state, desk, map, view)
    else {
        return;
    };
    // Not while the popover is still growing to make room for it.
    if state
        .popover_panel
        .as_ref()
        .is_some_and(|panel| panel.is_animating(now))
    {
        ui.ctx().request_repaint();
        return;
    }
    let current = picker_color(desk);
    if let Some(color) = picker::hex_field(ui, layout.field, hex_id(), current, 1.0) {
        desk.set_custom_color(color);
        desk.remember_color(color);
        state.hsv = Some(Hsv::from_color(color));
    }
}

/// Applies a press or drag in the detailed editor at `p`: changes the custom
/// color or width, and draws with it.
fn pick(
    state: &mut OverlayState,
    desk: &mut Desktop,
    pressed: Pressed,
    layout: EditorLayout,
    p: Pos2,
) {
    match (pressed, layout) {
        (Pressed::PickSv | Pressed::PickHue, EditorLayout::Color(l)) => {
            let current = picker_color(desk);
            let mut hsv = shown_hsv(state, current);
            if pressed == Pressed::PickSv {
                (hsv.s, hsv.v) = picker::sv_at(l.square, p);
            } else {
                hsv.h = picker::hue_at(l.hue, p);
            }
            state.hsv = Some(hsv);
            if hsv.to_color() != current || desk.style().color != current {
                desk.set_custom_color(hsv.to_color());
                state.picked = true;
            }
        }
        (Pressed::PickWidth, EditorLayout::Width(l)) => {
            let width = picker::width_at(l.track, p);
            if desk.custom().width != Some(width) || desk.style().width != width {
                desk.set_custom_width(width);
            }
        }
        _ => {}
    }
}

/// Opens or closes the popover's detailed editor. Opening it draws with the
/// custom color or width, when there is one.
fn toggle_editor(state: &mut OverlayState, desk: &mut Desktop, kind: Popover) {
    if state.editor.take().is_some() {
        return;
    }
    state.editor = Some(f64::NAN);
    state.hsv = None;
    let custom = desk.custom();
    match kind {
        Popover::Color => {
            if let Some(color) = custom.color {
                desk.set_color(color);
            }
        }
        Popover::Width => {
            if let Some(width) = custom.width {
                desk.set_width(width);
            }
        }
    }
}

/// The text box for the text being typed, if it sits on this monitor: an
/// egui text edit with the text-drawing font and color, a purple caret, no
/// frame, as wide as the selection allows.
fn text_editor(ui: &mut egui::Ui, state: &mut OverlayState, desk: &mut Desktop, map: Mapping) {
    let Some((pos, size, color)) = desk.editing_text() else {
        state.text_rect = None;
        return;
    };
    let at = map.to_local(pos);
    if !map.screen.contains(at) {
        state.text_rect = None;
        return;
    }
    let font = FontId::new(
        size / map.px_per_point.y,
        egui::FontFamily::Name(TEXT_FAMILY.into()),
    );
    let right = desk.selection().map_or(map.screen.max.x, |sel| {
        map.rect_to_local(sel).max.x.min(map.screen.max.x)
    });
    let width = if desk.editing_label().is_some() {
        // Labels grow from their center: as wide as the text plus a letter.
        let text = desk
            .editing_text_mut()
            .map(|t| crate::render::text_bounds(Pos2::ZERO, t, size).width())
            .unwrap_or(0.0);
        (text + size) / map.px_per_point.x
    } else {
        (right - at.x).max(font.size)
    };
    let Some(text) = desk.editing_text_mut() else {
        return;
    };
    let visuals = ui.visuals_mut();
    visuals.text_cursor.stroke = Stroke::new(2.0, ACCENT_LIGHT);
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    let edit = egui::TextEdit::multiline(text)
        .id_salt("annotation-text")
        .font(font.clone())
        .text_color(color)
        .hint_text("Type…")
        .frame(egui::Frame::NONE)
        .desired_width(width)
        .desired_rows(1);
    let area = Rect::from_min_max(at, pos2(right.max(at.x + width), map.screen.max.y));
    let response = ui.put(area, edit);
    // Keep the keyboard here while typing. egui lets go of it when a click
    // lands elsewhere, but such a click has already finished this text (see
    // `Desktop::press`); only the color picker's hex field may take it.
    if !response.has_focus() && !picker::hex_field_focused(ui.ctx(), hex_id()) {
        response.request_focus();
    }
    // A click counts as on the text only over the text itself (at least a
    // letter wide), not over the room the box may grow into.
    let typed = map.rect_to_local(crate::render::text_bounds(pos, text, size));
    let line = font.size * 1.3;
    let on_text = Rect::from_min_size(at, typed.size().max(vec2(width.min(font.size * 2.0), line)));
    state.text_rect = Some(on_text.expand(4.0));
}

#[derive(Default, Clone, Copy)]
struct Input {
    escape: bool,
    mode_key: Option<CaptureMode>,
    tool_key: Option<Tool>,
    undo: bool,
    redo: bool,
    delete: bool,
    record: bool,
    /// Arrow keys: move the picked drawing or the selection by this many
    /// pixels.
    nudge: Option<Vec2>,
    /// The mouse wheel turned: up (`Some(true)`) or down.
    wheel: Option<bool>,
    action: Option<Action>,
    right_click: bool,
    double_click: bool,
    shift: bool,
    pressed: bool,
    released: bool,
    pos: Option<Pos2>,
    hover: Option<Pos2>,
    /// The pointer actually moved (`Some(p)`) or left (`None`) this frame.
    pointer_event: Option<Option<Pos2>>,
    /// A text field (the color picker's hex field) has keyboard focus.
    field_focused: bool,
}

/// This frame's input; the shortcuts as `keys` sets them (Enter and Esc
/// are fixed).
fn read_input(ctx: &egui::Context, keys: &Keymap) -> Input {
    let field_focused = picker::hex_field_focused(ctx, hex_id());
    ctx.input(|i| {
        let commands = keys.pressed(&i.events);
        let action = if i.key_pressed(Key::Enter) {
            Some(Action::Enter)
        } else {
            commands.iter().find_map(|c| match c {
                Command::Copy => Some(Action::Copy),
                Command::Save => Some(Action::Save),
                Command::SaveAs => Some(Action::SaveAs),
                _ => None,
            })
        };
        Input {
            escape: i.key_pressed(Key::Escape),
            mode_key: commands.iter().find_map(|c| match c {
                Command::Mode(mode) => Some(*mode),
                _ => None,
            }),
            tool_key: commands.iter().find_map(|c| match c {
                Command::Tool(tool) => Some(*tool),
                _ => None,
            }),
            undo: commands.contains(&Command::Undo),
            redo: commands.contains(&Command::Redo),
            delete: commands.contains(&Command::Delete),
            record: commands.contains(&Command::Record),
            nudge: {
                let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                let d = [
                    (Key::ArrowLeft, vec2(-step, 0.0)),
                    (Key::ArrowRight, vec2(step, 0.0)),
                    (Key::ArrowUp, vec2(0.0, -step)),
                    (Key::ArrowDown, vec2(0.0, step)),
                ]
                .into_iter()
                .filter(|(key, _)| !i.modifiers.command && i.key_pressed(*key))
                .fold(Vec2::ZERO, |sum, (_, d)| sum + d);
                (d != Vec2::ZERO).then_some(d)
            },
            wheel: {
                let dy: f32 = i
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                        _ => None,
                    })
                    .sum();
                (dy != 0.0).then_some(dy > 0.0)
            },
            action,
            right_click: i.pointer.button_pressed(PointerButton::Secondary),
            double_click: i.pointer.button_double_clicked(PointerButton::Primary),
            shift: i.modifiers.shift,
            pressed: i.pointer.button_pressed(PointerButton::Primary),
            released: i.pointer.button_released(PointerButton::Primary),
            pos: i.pointer.latest_pos(),
            hover: i.pointer.hover_pos(),
            pointer_event: i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerMoved(p) => Some(Some(*p)),
                egui::Event::PointerGone => Some(None),
                _ => None,
            }),
            field_focused,
        }
    })
}

/// This monitor's editing bar, if the selection's bar is shown here.
fn bar_here(desk: &Desktop, map: Mapping, view: &OverlayView) -> Option<EditBar> {
    if desk.is_dragging() || desk.toolbar_monitor() != Some(view.monitor) {
        return None;
    }
    let sel = map.rect_to_local(desk.selection()?).intersect(map.screen);
    let lay_out = if desk.recording().is_some() {
        recording_bar
    } else {
        edit_bar
    };
    Some(lay_out(sel, map.screen, desk.toolbar()))
}

fn finish(desk: &Desktop, action: Action) -> Option<OverlayOutcome> {
    desk.confirm()
        .map(|rect| OverlayOutcome::Finish(rect, action))
}

fn handle_input(
    state: &mut OverlayState,
    desk: &mut Desktop,
    input: &Input,
    map: Mapping,
    view: &OverlayView,
    now: f64,
) -> Option<OverlayOutcome> {
    desk.set_constrain(input.shift);
    if input.escape && state.editor.take().is_some() {
        return None;
    }
    if input.escape && state.popover.take().is_some() {
        state.editor = None;
        return None;
    }
    // While typing text, keys belong to the text box: Esc only finishes the
    // text, and no shortcut fires.
    let typing = desk.is_editing_text();
    if typing && input.escape {
        desk.commit_text();
        return None;
    }
    let input = &if typing || input.field_focused {
        Input {
            pressed: input.pressed,
            released: input.released,
            pos: input.pos,
            hover: input.hover,
            pointer_event: input.pointer_event,
            shift: input.shift,
            ..Input::default()
        }
    } else {
        *input
    };
    if input.escape || input.right_click {
        return cancel(state, desk, now);
    }
    if input.record {
        return record(desk);
    }
    if let Some(mode) = input.mode_key
        && desk.recording().is_none()
    {
        desk.set_mode(mode);
        return Some(OverlayOutcome::ModeChanged(mode));
    }
    // Only the tools the bar shows answer to their keys.
    if let Some(tool) = input.tool_key
        && desk.has_selection()
        && desk.toolbar().shows(BarButton::Tool(tool))
    {
        desk.set_tool(tool);
        state.popover = None;
    }
    if input.undo {
        desk.undo();
    }
    if input.redo {
        desk.redo();
    }
    if input.delete {
        desk.delete_picked();
    }
    if let Some(d) = input.nudge {
        desk.nudge(d);
    }
    // The wheel thickens or thins the stroke while a drawing tool is out.
    if let Some(up) = input.wheel
        && desk.has_selection()
        && desk.tool() != Tool::Move
    {
        desk.step_width(up);
    }
    if let Some(action) = input.action
        && let Some(outcome) = finish(desk, action)
    {
        return Some(outcome);
    }

    // Pointer position, in global pixels, only from real movement: a window
    // that merely keeps drawing must not re-claim a pointer that has moved to
    // another monitor. While a drag started here, this window keeps getting
    // the pointer even past its monitor's edge.
    if let Some(update) = input.pointer_event {
        desk.pointer_moved(view.monitor, update.map(|p| map.to_global(p)));
    }

    let bar = bar_here(desk, map, view);
    let popover = popover_here(state, desk, map, view);
    let editor = editor_here(state, desk, map, view).map(|(_, layout)| layout);
    if input.pressed
        && let Some(p) = input.pos
    {
        let on_editor = editor.and_then(|layout| layout.part_at(p)).or_else(|| {
            popover
                .as_ref()
                .filter(|(_, layout)| layout.editor_button.contains(p))
                .map(|_| Pressed::EditorButton)
        });
        let controls_here = desk.controls_monitor() == view.monitor;
        let item = popover.as_ref().and_then(|(kind, layout)| {
            layout
                .items
                .iter()
                .position(|r| r.contains(p))
                .map(|i| (*kind, i))
        });
        state.pressed = match (on_editor, item) {
            (Some(part), _) => Some(part),
            (None, Some((Popover::Color, i))) => Some(Pressed::Swatch(i)),
            (None, Some((Popover::Width, i))) => Some(Pressed::Width(i)),
            (None, None) => bar
                .as_ref()
                .and_then(|b| b.hit(p))
                .map(Pressed::Bar)
                .or_else(|| {
                    controls_here
                        .then(|| mode_bar_hit(map.screen, p))
                        .flatten()
                        .map(Pressed::Mode)
                })
                .or_else(|| {
                    popover
                        .as_ref()
                        .filter(|(_, layout)| !layout.panel.contains(p))
                        .map(|_| Pressed::Dismiss)
                }),
        };
        if let Some(part @ (Pressed::PickSv | Pressed::PickHue | Pressed::PickWidth)) =
            state.pressed
            && let Some(layout) = editor
        {
            pick(state, desk, part, layout, p);
        }
        let in_text_box = state.text_rect.is_some_and(|r| r.contains(p));
        if state.pressed.is_none() && popover.is_none() && !in_text_box {
            desk.press(map.to_global(p));
            state.dragging_here = desk.is_busy() && !desk.is_editing_text();
        }
    }

    // Dragging in the detailed editor follows the pointer.
    if !input.pressed
        && let (Some(part @ (Pressed::PickSv | Pressed::PickHue | Pressed::PickWidth)), Some(p)) =
            (state.pressed, input.pos)
        && let Some(layout) = editor
    {
        pick(state, desk, part, layout, p);
    }

    if !input.released {
        return None;
    }
    let released_on = |hit: Option<Pressed>, pressed: Pressed| hit == Some(pressed);
    match state.pressed.take() {
        Some(Pressed::Dismiss) => {
            state.popover = None;
            state.editor = None;
        }
        Some(Pressed::PickSv | Pressed::PickHue) => {
            if std::mem::take(&mut state.picked) {
                desk.remember_color(desk.style().color);
            }
        }
        Some(Pressed::PickWidth) => {}
        Some(Pressed::Recent(i)) => {
            let on_it = editor
                .zip(input.pos)
                .and_then(|(layout, p)| layout.part_at(p))
                == Some(Pressed::Recent(i));
            if on_it && let Some(color) = desk.custom().recent[i] {
                desk.set_custom_color(color);
                desk.remember_color(color);
            }
        }
        Some(Pressed::EditorButton) => {
            let on_button = popover
                .as_ref()
                .zip(input.pos)
                .filter(|((_, l), p)| l.editor_button.contains(*p));
            if let Some(((kind, _), _)) = on_button {
                toggle_editor(state, desk, *kind);
            }
        }
        Some(Pressed::Swatch(i)) => {
            let hit = popover.as_ref().zip(input.pos).and_then(|((_, l), p)| {
                l.items
                    .iter()
                    .position(|r| r.contains(p))
                    .map(Pressed::Swatch)
            });
            if released_on(hit, Pressed::Swatch(i)) {
                if let Some(&color) = desk.palette().colors().get(i) {
                    desk.set_color(color);
                }
                state.popover = None;
                state.editor = None;
            }
        }
        Some(Pressed::Width(i)) => {
            let hit = popover.as_ref().zip(input.pos).and_then(|((_, l), p)| {
                l.items
                    .iter()
                    .position(|r| r.contains(p))
                    .map(Pressed::Width)
            });
            if released_on(hit, Pressed::Width(i)) {
                desk.set_width(WIDTHS[i]);
                state.popover = None;
                state.editor = None;
            }
        }
        Some(Pressed::Mode(mode)) => {
            if desk.recording().is_none()
                && input.pos.and_then(|p| mode_bar_hit(map.screen, p)) == Some(mode)
            {
                desk.set_mode(mode);
                return Some(OverlayOutcome::ModeChanged(mode));
            }
        }
        Some(Pressed::Bar(button)) => {
            let hit = bar.as_ref().zip(input.pos).and_then(|(b, p)| b.hit(p));
            if hit == Some(button) {
                return press_bar_button(state, desk, button, now);
            }
        }
        None => {
            if let Some(p) = input.pos
                && state.dragging_here
            {
                desk.release(map.to_global(p));
            }
            state.dragging_here = false;
            // egui reports a double click on the second release: handle it
            // once that click's drag (if any) has ended.
            if input.double_click
                && let Some(p) = input.pos
                && !state.text_rect.is_some_and(|r| r.contains(p))
            {
                desk.double_click(map.to_global(p));
            }
        }
    }
    None
}

fn toggle(state: &mut OverlayState, kind: Popover) {
    state.popover = match state.popover {
        Some((open, _)) if open == kind => None,
        _ => Some((kind, f64::NAN)),
    };
    state.editor = None;
}

/// The Record button or key: only for a selection on one monitor.
fn record(desk: &Desktop) -> Option<OverlayOutcome> {
    desk.recordable_monitor().map(|_| OverlayOutcome::Record)
}

/// Esc, right click or Cancel. A recording is only discarded by a second
/// press within `DISCARD_WAIT`; the first one says so.
fn cancel(state: &mut OverlayState, desk: &mut Desktop, now: f64) -> Option<OverlayOutcome> {
    if desk.recording().is_some() {
        let armed = state
            .notice
            .is_some_and(|(text, at)| text == DISCARD_NOTICE && now - at < DISCARD_WAIT);
        if !armed {
            state.notice = Some((DISCARD_NOTICE, now));
            return None;
        }
        state.notice = None;
    }
    desk.clear();
    Some(OverlayOutcome::Cancelled)
}

/// Whether a click at `p` (global pixels) should go to the app under the
/// overlay: anywhere while recording but on `bar` (the bar and its
/// popover, global pixels) and, with a drawing tool, on the selection.
pub fn click_through(desk: &Desktop, bar: Option<Rect>, p: Pos2) -> bool {
    let drawing_here =
        desk.tool() != Tool::Move && desk.selection().is_some_and(|sel| sel.contains(p));
    desk.recording().is_some() && !drawing_here && !bar.is_some_and(|b| b.contains(p))
}

fn press_bar_button(
    state: &mut OverlayState,
    desk: &mut Desktop,
    button: BarButton,
    now: f64,
) -> Option<OverlayOutcome> {
    match button {
        BarButton::Tool(tool) => {
            desk.set_tool(tool);
            state.popover = None;
        }
        BarButton::Color => toggle(state, Popover::Color),
        BarButton::Width => toggle(state, Popover::Width),
        BarButton::Undo => desk.undo(),
        BarButton::Redo => desk.redo(),
        BarButton::Record => return record(desk),
        BarButton::Cancel => return cancel(state, desk, now),
        BarButton::Save => return finish(desk, Action::Save),
        BarButton::Copy => return finish(desk, Action::Copy),
        BarButton::Format(format) => {
            return desk
                .recording()
                .filter(|r| r.format != format)
                .map(|_| OverlayOutcome::RecordFormat(format));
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

    // Saving a recording: nothing but the message, and on closing only the
    // message that replaces it, already in place, fading away.
    if let Some(text) = state.hold {
        let (text, alpha, animating) = match state.closing.as_mut() {
            Some(closing) => {
                let start = *closing.start.get_or_insert(now);
                let hold = if closing.toast.is_some() {
                    TOAST_HOLD
                } else {
                    0.0
                };
                let close = progress(start + f64::from(hold), now, CLOSE_TIME);
                closing.finished = close >= 1.0;
                (closing.toast.unwrap_or(text), 1.0 - close, close < 1.0)
            }
            None => (text, 1.0, false),
        };
        if desk.toolbar_monitor() == Some(view.monitor) {
            paint_toast(painter, screen, view, text, alpha, false);
        }
        return animating;
    }
    let recording = desk.recording().copied();
    // The Record button pulses and the time runs while recording, at the
    // pace of the app's recording tick: no frames asked for here.

    // Opening / closing envelope. A toast holds the overlay before it fades.
    let opened_at = *state.opened_at.get_or_insert(now);
    let open = progress(opened_at, now, OPEN_TIME);
    animating |= open < 1.0;
    let mut fade = open;
    let mut flash = 0.0;
    let mut toast = None;
    if let Some(closing) = state.closing.as_mut() {
        let start = *closing.start.get_or_insert(now);
        let hold = if closing.toast.is_some() {
            TOAST_HOLD
        } else {
            0.0
        };
        let close = progress(start + f64::from(hold), now, CLOSE_TIME);
        fade *= 1.0 - close;
        if closing.flash {
            flash = 1.0 - ((now - start) as f32 / FLASH_TIME).clamp(0.0, 1.0);
        }
        toast = closing
            .toast
            .map(|text| (text, progress(start, now, POP_TIME) * (1.0 - close)));
        closing.finished = close >= 1.0 && flash <= 0.0;
        animating |= !closing.finished;
    }

    // The frozen capture: identical to the screen, so it never fades. While
    // recording, every window stays clear and the live screens show
    // through, undimmed: only the frame, the bar and the time are left.
    if recording.is_none() {
        let view_uv = Rect::from_min_max(pos2(0.0, 0.0), view_uv_max(view).to_pos2());
        painter.image(view.capture, screen, view_uv, Color32::WHITE);
    }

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
            if recording.is_none() {
                paint_dim(painter, screen, cut, fade);
            }
            if let Some(rect) = highlight
                && hole.is_positive()
            {
                paint_area_frame(painter, rect, fade, recording.is_some());
            }
        }
        CaptureMode::Screen | CaptureMode::AllScreens => {
            // Each monitor cross-fades between dimmed and lit, frame included.
            let lit = desk.lit(view.monitor, now);
            if recording.is_none() {
                paint_dim(painter, screen, Rect::NOTHING, fade * (1.0 - lit));
            }
            paint_frame(painter, screen, fade * lit, recording.is_some());
        }
    }

    // While recording the window is see-through, and a see-through window
    // gets no clicks where nothing is painted: with a drawing tool out, the
    // area takes a wash too faint to see (and the overlay is left out of
    // the recording), so drawing and typing land here, not in the app.
    if recording.is_some()
        && desk.tool() != Tool::Move
        && let Some(sel) = desk.selection()
    {
        let area = map.rect_to_local(sel).intersect(screen);
        if area.is_positive() {
            painter.rect_filled(area, 0.0, CLICK_WASH);
        }
    }

    // Drawings, clipped to the selection. They're part of the picture, so
    // they don't fade while the overlay closes.
    let typing_here = desk
        .editing_text()
        .is_some_and(|(pos, _, _)| screen.contains(map.to_local(pos)));
    if let Some(sel) = desk.selection() {
        let clip = map.rect_to_local(sel).intersect(screen);
        if clip.is_positive() {
            let clipped = painter.with_clip_rect(clip);
            let count = desk.annotations().iter().count();
            for (i, annotation) in desk.annotations().iter().enumerate() {
                // The text being typed here is shown by its text box instead.
                let typing_this =
                    typing_here && i + 1 == count && desk.annotations().is_editing_text();
                if !typing_this {
                    let label_text = desk.editing_label() != Some(i);
                    paint_annotation(&clipped, map, annotation, label_text);
                }
            }
        }
    }

    // The picked drawing (Delete takes it away): a solid purple outline.
    if let Some(bounds) = desk.picked().and_then(|i| desk.annotations().bounds(i)) {
        let r = map.rect_to_local(bounds).expand(5.0);
        let stroke = Stroke::new(1.5, ACCENT_LIGHT.gamma_multiply(fade));
        painter.rect_stroke(r, 3.0, stroke, StrokeKind::Middle);
    }
    // Something editable under the pointer: a dashed outline (the move tool
    // already outlines what it would grab) and, after a moment, how to edit.
    let editable = desk.editable_under_pointer();
    let pointer_moved = matches!(input.pointer_event, Some(Some(_)));
    match (editable, state.edit_hover) {
        (Some((i, ..)), Some((j, ..))) if i == j => {}
        (Some((i, ..)), _) => state.edit_hover = Some((i, now, pointer_moved)),
        (None, _) => state.edit_hover = None,
    }
    let hovered = state.edit_hover.is_some_and(|(.., moved_onto)| moved_onto);
    if let Some((_, area, hint)) = editable.filter(|_| hovered) {
        let area = map.rect_to_local(area).expand(5.0);
        if desk.tool() != Tool::Move {
            let outline = [
                area.left_top(),
                area.right_top(),
                area.right_bottom(),
                area.left_bottom(),
                area.left_top(),
            ];
            let stroke = Stroke::new(1.5, ACCENT_LIGHT.gamma_multiply(fade));
            painter.extend(Shape::dashed_line(&outline, stroke, 5.0, 4.0));
        }
        let since = state.edit_hover.map_or(now, |(_, t, _)| t);
        let shown = now - since - TOOLTIP_DELAY;
        if shown < 0.0 {
            animating = true;
        } else {
            let appear = progress(since + TOOLTIP_DELAY, now, HINT_TIME);
            animating |= appear < 1.0;
            paint_edit_hint(painter, screen, view, area, hint.text(), appear * fade);
        }
    }

    // The drawing the move tool would grab: a dashed purple outline.
    if let Some(bounds) = desk
        .shape_under_pointer()
        .filter(|i| Some(*i) != desk.picked())
        .and_then(|i| desk.annotations().bounds(i))
    {
        let r = map.rect_to_local(bounds).expand(5.0);
        let outline = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        let stroke = Stroke::new(1.5, ACCENT_LIGHT.gamma_multiply(fade));
        painter.extend(Shape::dashed_line(&outline, stroke, 5.0, 4.0));
    }

    // The picked line's or arrow's handles: white ends, a purple middle that
    // bends it.
    let hovered_handle = input.hover.and_then(|p| desk.handle_at(map.to_global(p)));
    for (handle, at) in desk.handles() {
        let at = map.to_local(at);
        let grow = if hovered_handle == Some(handle) {
            1.25
        } else {
            1.0
        };
        let (fill, ring) = match handle {
            Handle::Middle => (ACCENT, Color32::WHITE),
            _ => (Color32::WHITE, ACCENT),
        };
        painter.circle_filled(
            at + vec2(0.0, 1.0),
            7.5 * grow,
            Color32::from_black_alpha((70.0 * fade) as u8),
        );
        painter.circle_filled(at, 6.0 * grow, fill.gamma_multiply(fade));
        painter.circle_stroke(at, 6.0 * grow, Stroke::new(2.0, ring.gamma_multiply(fade)));
    }

    if mode == CaptureMode::Area
        && desk.label_monitor() == Some(view.monitor)
        // While recording it is the time, kept in place.
        && (recording.is_some() || !desk.annotations().is_drawing())
        && let Some(rect) = desk.current_rect()
    {
        let size = DeskRect::covering(rect);
        let controls_here = desk.controls_monitor() == view.monitor;
        // The mode bar, or across the top where a recording's hint goes.
        let avoid = match recording {
            None => controls_here.then(|| mode_bar_area(screen)),
            Some(_) => (controls_here && desk.show_hints()).then(|| {
                let top = hint_top(screen, true);
                Rect::from_min_max(
                    pos2(screen.min.x, top),
                    pos2(screen.max.x, top + HINT_HEIGHT),
                )
            }),
        };
        let local = map.rect_to_local(rect);
        // While recording it tells the time instead, after a red dot (a
        // pause mark when paused).
        let (text, mark) = match recording {
            Some(r) => {
                let secs = r.elapsed.as_secs();
                let mark = if r.paused {
                    TimeMark::Paused
                } else {
                    TimeMark::Recording(record_pulse(now))
                };
                (format!("{}:{:02}", secs / 60, secs % 60), Some(mark))
            }
            None => (format!("{} × {}", size.w, size.h), None),
        };
        paint_size_label(painter, screen, view, local, (&text, mark), avoid, fade);
    }
    // The magnifier, while an area is being picked.
    let picking = !desk.has_selection() || (desk.is_dragging() && !desk.is_moving());
    if desk.magnifier()
        && mode == CaptureMode::Area
        && picking
        && let Some(p) = input.hover
        && !(desk.controls_monitor() == view.monitor && mode_bar_area(screen).contains(p))
    {
        paint_magnifier(painter, screen, view, map, p, fade);
    }
    if flash > 0.0 && hole.is_positive() {
        painter.rect_filled(hole, 0.0, Color32::WHITE.gamma_multiply(0.55 * flash));
    }

    // What the pointer is over.
    let bar = bar_here(desk, map, view);
    let popover = popover_here(state, desk, map, view);
    state.bar_rect = bar.as_ref().map(|b| match &popover {
        Some((_, layout)) => b.panel.union(layout.panel),
        None => b.panel,
    });
    let over_popover = popover
        .as_ref()
        .zip(input.hover)
        .is_some_and(|((_, l), p)| l.panel.contains(p));
    let hovered_button = bar
        .as_ref()
        .zip(input.hover)
        .and_then(|(b, p)| b.hit(p))
        .filter(|_| !over_popover);
    let controls_here = desk.controls_monitor() == view.monitor;
    let hovered_mode = input
        .hover
        .filter(|_| hovered_button.is_none() && !over_popover && controls_here)
        .and_then(|p| mode_bar_hit(screen, p));
    let over_selection = matches!((desk.selection(), input.hover),
        (Some(sel), Some(p)) if sel.contains(map.to_global(p)));
    let drawing_tool = desk.tool() != Tool::Move && desk.has_selection();
    ctx.set_cursor_icon(
        if hovered_button.is_some() || hovered_mode.is_some() || over_popover {
            CursorIcon::PointingHand
        } else if hovered_handle.is_some() {
            CursorIcon::Grab
        } else if desk.shape_under_pointer().is_some() {
            CursorIcon::Move
        } else if desk.editable_under_pointer().is_some() && desk.tool() != Tool::Move {
            CursorIcon::Text
        } else if drawing_tool {
            CursorIcon::Crosshair
        } else if desk.is_moving()
            || (mode == CaptureMode::Area && over_selection && !desk.is_dragging())
        {
            CursorIcon::Move
        } else if mode == CaptureMode::Area {
            CursorIcon::Crosshair
        } else {
            CursorIcon::Default
        },
    );

    // Mode bar: slides down into place while opening; the pill slides between modes.
    let drop = vec2(0.0, -8.0 * (1.0 - open));
    let target_pill = mode_button(screen, mode);
    let pill = state.pill.get_or_insert_with(|| Tween::new(target_pill));
    pill.set(target_pill, now, SWITCH_TIME);
    animating |= pill.is_animating(now);
    let pill_rect = pill.value(now).translate(drop);
    // No other mode to pick while recording.
    if controls_here && recording.is_none() {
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

    // The editing bar pops in when a selection appears.
    match (&bar, state.tools_since) {
        (Some(_), None) => state.tools_since = Some(now),
        (None, Some(_)) => {
            state.tools_since = None;
            state.popover = None;
            state.editor = None;
        }
        _ => {}
    }
    if let (Some(bar), Some(since)) = (&bar, state.tools_since) {
        let pop = progress(since, now, POP_TIME);
        animating |= pop < 1.0;
        let tool_target = bar.rect(BarButton::Tool(desk.tool())).unwrap_or(bar.panel);
        let tool_pill = state
            .tool_pill
            .get_or_insert_with(|| Tween::new(tool_target));
        if tool_pill.target().size() != tool_target.size() || pop < 1.0 {
            tool_pill.snap(tool_target);
        } else {
            tool_pill.set(tool_target, now, SWITCH_TIME);
        }
        animating |= tool_pill.is_animating(now);
        let bar_view = BarView {
            desk,
            now,
            hovered: hovered_button,
            tool_pill: tool_pill.value(now),
            pop,
            fade,
        };
        paint_edit_bar(ctx, painter, screen, view, bar, &bar_view);

        // The open popover grows out of its button, and grows taller when its
        // detailed editor opens.
        if let Some((kind, layout)) = &popover {
            if let Some((_, opened)) = state.popover.as_mut()
                && opened.is_nan()
            {
                *opened = now;
            }
            let opened = state.popover.map_or(now, |(_, t)| t);
            let grow = progress(opened, now, POP_TIME);
            animating |= grow < 1.0;
            let panel = state
                .popover_panel
                .get_or_insert_with(|| Tween::new(layout.panel));
            if grow < 1.0 || panel.target().width() != layout.panel.width() {
                panel.snap(layout.panel);
            } else {
                panel.set(layout.panel, now, SWITCH_TIME);
            }
            animating |= panel.is_animating(now);
            let panel = panel.value(now);
            let hovered_item = input
                .hover
                .and_then(|p| layout.items.iter().position(|r| r.contains(p)));
            let hovered_editor_button = input
                .hover
                .is_some_and(|p| layout.editor_button.contains(p));
            paint_popover(
                painter,
                screen,
                view,
                &PopoverView {
                    kind: *kind,
                    layout,
                    panel,
                    hovered_item,
                    hovered_editor_button,
                    editor_open: state.editor.is_some(),
                    px_per_point: map.px_per_point.x,
                },
                desk,
                grow * fade,
            );

            // The editor fades in once there is room for it.
            if let Some(opened) = state.editor.as_mut()
                && let Some(editor) = EditorLayout::new(*kind, layout)
            {
                if opened.is_nan() {
                    *opened = now;
                }
                let appear = progress(*opened + f64::from(SWITCH_TIME) * 0.5, now, POP_TIME);
                animating |= appear < 1.0;
                let alpha = appear * grow * fade;
                let painter = painter.with_clip_rect(panel.shrink(1.0));
                let style = desk.style();
                match editor {
                    EditorLayout::Color(l) => {
                        let hsv = shown_hsv(state, picker_color(desk));
                        let recent = picker::RecentView {
                            colors: desk.custom().recent,
                            hovered: input.hover.and_then(|p| l.recent_at(p)),
                        };
                        picker::paint_color(&painter, &l, hsv, recent, alpha);
                    }
                    EditorLayout::Width(l) => picker::paint_width(
                        &painter,
                        &l,
                        slider_width(desk),
                        style.color,
                        map.px_per_point.x,
                        alpha,
                    ),
                }
            }
        } else {
            state.editor = None;
            state.popover_panel = None;
        }

        // Tooltip after hovering a button for a moment.
        let since = match (state.hovered, hovered_button) {
            (Some((b, t)), Some(h)) if b == h => Some(t),
            (_, Some(h)) => {
                state.hovered = Some((h, now));
                Some(now)
            }
            (_, None) => {
                state.hovered = None;
                None
            }
        };
        if let (Some(button), Some(since)) = (hovered_button, since)
            && popover.is_none()
        {
            let shown = now - since - TOOLTIP_DELAY;
            if shown < 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(-shown));
            } else {
                let appear = progress(since + TOOLTIP_DELAY, now, HINT_TIME);
                animating |= appear < 1.0;
                if let Some(rect) = bar.rect(button) {
                    paint_tooltip(
                        painter,
                        screen,
                        view,
                        bar,
                        rect,
                        &match (button, desk.recording()) {
                            (BarButton::Record, _) if desk.recordable_monitor().is_none() => {
                                "Recording works on one screen".to_owned()
                            }
                            // It says what a click does.
                            (BarButton::Record, Some(r)) => {
                                tooltip(button, desk.enter_action(), desk.keymap()).replacen(
                                    "Record",
                                    if r.paused { "Resume" } else { "Pause" },
                                    1,
                                )
                            }
                            _ => tooltip(button, desk.enter_action(), desk.keymap()),
                        },
                        appear * fade,
                    );
                }
            }
        }
    } else {
        state.hovered = None;
    }

    // Hint fades in whenever its text changes.
    if controls_here && desk.show_hints() && (recording.is_some() || !desk.is_busy()) {
        let text = if recording.is_some() {
            RECORDING_HINT
        } else {
            hint(mode, desk.has_selection(), desk.enter_action())
        };
        let since = match state.hint {
            Some((current, since)) if current == text => since,
            _ => {
                state.hint = Some((text, now));
                now
            }
        };
        let appear = progress(since, now, HINT_TIME);
        animating |= appear < 1.0;
        paint_hint(
            painter,
            screen,
            view,
            text,
            (drop, recording.is_some()),
            fade * appear,
        );
    }

    if let Some((text, alpha)) = toast {
        paint_toast(painter, screen, view, text, alpha, true);
    } else if let Some((text, at)) = state.notice.as_mut().map(|(text, at)| {
        if at.is_nan() {
            *at = now;
        }
        (*text, *at)
    }) && desk.toolbar_monitor() == Some(view.monitor)
    {
        // A notice (like "press again to discard") fades in, then away.
        let age = now - at;
        if age < DISCARD_WAIT {
            let alpha =
                progress(at, now, POP_TIME) * (1.0 - progress(at + DISCARD_WAIT - 0.3, now, 0.3));
            paint_toast(painter, screen, view, text, alpha * fade, false);
            animating = true;
        } else {
            state.notice = None;
        }
    }

    animating
}

/// The Area selection's frame, in printaí's look: a thin purple line and the
/// app icon's rounded corner brackets in white over a purple glow.
/// In red while `recording`.
fn paint_area_frame(painter: &Painter, rect: Rect, fade: f32, recording: bool) {
    if fade <= 0.0 {
        return;
    }
    let (line, glow, mark) = if recording {
        (RECORD, RECORD, RECORD)
    } else {
        (ACCENT_LIGHT, ACCENT, Color32::WHITE)
    };
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, line.gamma_multiply(0.85 * fade)),
        StrokeKind::Outside,
    );
    let brackets = corner_brackets(rect.expand(1.5));
    for bracket in &brackets {
        painter.line(
            bracket.clone(),
            Stroke::new(7.0, glow.gamma_multiply(0.35 * fade)),
        );
    }
    for bracket in brackets {
        painter.line(bracket, Stroke::new(3.0, mark.gamma_multiply(fade)));
    }
}

/// The four corner brackets of `rect`, like the app icon's: arms along each
/// edge with a rounded corner, shorter on a small selection.
fn corner_brackets(rect: Rect) -> [Vec<Pos2>; 4] {
    let arm = (rect.width().min(rect.height()) / 3.0).clamp(3.0, 18.0);
    let round = (arm / 3.0).min(5.0);
    let corners = [
        (rect.left_top(), vec2(1.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 1.0)),
        (rect.right_bottom(), vec2(-1.0, -1.0)),
        (rect.left_bottom(), vec2(1.0, -1.0)),
    ];
    corners.map(|(c, inward)| {
        let along_y = vec2(0.0, inward.y);
        let along_x = vec2(inward.x, 0.0);
        let mut points = vec![c + along_y * arm];
        // A quarter circle from the vertical arm to the horizontal one.
        let center = c + along_x * round + along_y * round;
        for i in 0..=6 {
            let t = i as f32 / 6.0 * std::f32::consts::FRAC_PI_2;
            points.push(center - along_x * round * t.cos() - along_y * round * t.sin());
        }
        points.push(c + along_x * arm);
        points
    })
}

/// Where the size label of the selection `sel` goes: just above its top
/// left corner; inside that corner when there is no room above or it would
/// cover `avoid`.
fn size_label_rect(sel: Rect, size: Vec2, screen: Rect, avoid: Option<Rect>) -> Rect {
    let left = sel.left().clamp(
        screen.min.x + 4.0,
        (screen.max.x - size.x - 4.0).max(screen.min.x),
    );
    // Clear of the frame's corner brackets.
    let above = Rect::from_min_size(pos2(left, sel.top() - 12.0 - size.y), size);
    let fits = above.top() >= screen.min.y + 4.0
        && !avoid.is_some_and(|r| r.expand(6.0).intersects(above));
    if fits {
        above
    } else {
        let top = (sel.top() + 10.0).max(screen.min.y + 4.0);
        Rect::from_min_size(pos2(left.max(sel.left() + 10.0), top), size)
    }
}

/// The Screen / All screens frame: a rounded purple border with a soft glow
/// fading inwards (the frame hugs the monitor's edge, so it can't glow out).
/// In red while `recording`.
fn paint_frame(painter: &Painter, rect: Rect, alpha: f32, recording: bool) {
    if alpha <= 0.0 {
        return;
    }
    let (glow_color, line) = if recording {
        (RECORD, RECORD)
    } else {
        (ACCENT, ACCENT_LIGHT)
    };
    const GLOW: [(f32, f32); 4] = [(3.0, 0.22), (6.0, 0.12), (10.0, 0.06), (15.0, 0.03)];
    for (inset, strength) in GLOW {
        let r = rect.shrink(inset);
        if r.is_positive() {
            let stroke = Stroke::new(4.0, glow_color.gamma_multiply(strength * alpha));
            painter.rect_stroke(r, FRAME_RADIUS, stroke, StrokeKind::Middle);
        }
    }
    let stroke = Stroke::new(2.5, line.gamma_multiply(alpha));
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

/// How many capture pixels the magnifier shows across, and how big.
const MAGNIFIED_PIXELS: f32 = 15.0;
const MAGNIFIER_SIZE: f32 = 120.0;

/// Where the magnifier goes for the pointer at `p`: below and right of it,
/// flipped to the other side near the screen's edges.
fn magnifier_rect(p: Pos2, screen: Rect) -> Rect {
    let gap = 24.0;
    let size = Vec2::splat(MAGNIFIER_SIZE);
    let x = if p.x + gap + size.x <= screen.max.x {
        p.x + gap
    } else {
        p.x - gap - size.x
    };
    let y = if p.y + gap + size.y <= screen.max.y {
        p.y + gap
    } else {
        p.y - gap - size.y
    };
    Rect::from_min_size(pos2(x, y), size)
}

/// The capture's pixels around `p`, blown up in a circle by the pointer,
/// with the pixel under it outlined.
fn paint_magnifier(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    map: Mapping,
    p: Pos2,
    fade: f32,
) {
    if fade <= 0.0 {
        return;
    }
    let rect = magnifier_rect(p, screen);
    let radius = (MAGNIFIER_SIZE / 2.0) as u8;
    // The pixel under the pointer, in the capture, and the square around it.
    let px = (p - screen.min) * map.px_per_point;
    let center = pos2(px.x.floor() + 0.5, px.y.floor() + 0.5);
    let half = MAGNIFIED_PIXELS / 2.0;
    let size = vec2(view.image_size[0] as f32, view.image_size[1] as f32);
    let uv = Rect::from_min_max(
        ((center - Vec2::splat(half)).to_vec2() / size).to_pos2(),
        ((center + Vec2::splat(half)).to_vec2() / size).to_pos2(),
    );
    let shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha((120.0 * fade) as u8),
    };
    painter.add(shadow.as_shape(rect, radius));
    painter.add(
        RectShape::filled(rect, radius, Color32::WHITE.gamma_multiply(fade))
            .with_texture(view.capture, uv),
    );
    let cell = MAGNIFIER_SIZE / MAGNIFIED_PIXELS;
    let pixel = Rect::from_center_size(rect.center(), Vec2::splat(cell));
    let faint = Stroke::new(1.0, Color32::from_white_alpha(70).gamma_multiply(fade));
    painter.hline(rect.x_range(), rect.center().y, faint);
    painter.vline(rect.center().x, rect.y_range(), faint);
    painter.rect_stroke(
        pixel.expand(1.0),
        0.0,
        Stroke::new(1.0, Color32::from_black_alpha(160).gamma_multiply(fade)),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        pixel,
        0.0,
        Stroke::new(1.0, Color32::WHITE.gamma_multiply(fade)),
        StrokeKind::Outside,
    );
    painter.circle_stroke(
        rect.center(),
        MAGNIFIER_SIZE / 2.0,
        Stroke::new(2.0, ACCENT_LIGHT.gamma_multiply(fade)),
    );
}

/// The selection's size in pixels on a glass label by its top left corner
/// (see `size_label_rect`).
fn paint_size_label(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    rect: Rect,
    (text, mark): (&str, Option<TimeMark>),
    avoid: Option<Rect>,
    fade: f32,
) {
    if fade <= 0.0 {
        return;
    }
    let color = TEXT;
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        color.gamma_multiply(fade),
    );
    // Room for the mark before the time.
    let mark_room = if mark.is_some() { 14.0 } else { 0.0 };
    let size = galley.size() + vec2(16.0 + mark_room, 8.0);
    let label = size_label_rect(rect, size, screen, avoid);
    glass(painter, screen, view, label, BUTTON_RADIUS, fade);
    let text_left = label.left() + 8.0 + mark_room;
    if let Some(mark) = mark {
        let c = pos2(label.left() + 8.0 + 4.5, label.center().y);
        match mark {
            TimeMark::Recording(pulse) => {
                painter.circle_filled(c, 4.0, RECORD.gamma_multiply(fade * (0.5 + 0.5 * pulse)));
            }
            TimeMark::Paused => {
                for dx in [-2.0, 2.0] {
                    let bar = Rect::from_center_size(c + vec2(dx, 0.0), vec2(2.4, 8.0));
                    painter.rect_filled(bar, 1.0, RECORD.gamma_multiply(fade));
                }
            }
        }
    }
    painter.galley(
        pos2(text_left, label.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// The mark before a recording's time.
#[derive(Debug, Clone, Copy)]
enum TimeMark {
    /// A red dot, at this point of its pulse (0..=1).
    Recording(f32),
    Paused,
}

/// Where the recording pulse is at `now`: 0..=1, once per `RECORD_PULSE`.
fn record_pulse(now: f64) -> f32 {
    let t = (now % RECORD_PULSE) / RECORD_PULSE * std::f64::consts::TAU;
    (0.5 + 0.5 * t.cos()) as f32
}

/// How to edit the drawing outlined by `area`: a glass pill under it, or
/// over it when there is no room below.
fn paint_edit_hint(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    area: Rect,
    text: &str,
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        TEXT.gamma_multiply(alpha),
    );
    let size = galley.size() + vec2(16.0, 8.0);
    let below = area.bottom() + 6.0;
    let top = if below + size.y <= screen.max.y {
        below
    } else {
        (area.top() - 6.0 - size.y).max(screen.min.y)
    };
    let left = (area.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    let pill = Rect::from_min_size(pos2(left, top), size).translate(vec2(0.0, 3.0 * (1.0 - alpha)));
    glass(painter, screen, view, pill, BUTTON_RADIUS, alpha);
    painter.galley(pill.center() - galley.size() / 2.0, galley, TEXT);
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
            .with_texture(view.blurred, uv),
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

/// A drawing, mapped onto this monitor. Round caps and joins, like the
/// exported image.
/// `show_label_text` is false for the arrow whose label is being typed (its
/// text box shows the text).
fn paint_annotation(
    painter: &Painter,
    map: Mapping,
    annotation: &Annotation,
    show_label_text: bool,
) {
    if let Drawn::Text { pos, text, size } = &annotation.shape {
        let font = FontId::new(
            *size / map.px_per_point.y,
            egui::FontFamily::Name(TEXT_FAMILY.into()),
        );
        painter.text(
            map.to_local(*pos),
            Align2::LEFT_TOP,
            text,
            font,
            annotation.style.color,
        );
        return;
    }
    let color = annotation.style.color;
    let width = annotation.style.width / map.px_per_point.x;
    let stroke = Stroke::new(width, color);
    let local = |p: Pos2| map.to_local(p);
    let dot = |p: Pos2| painter.circle_filled(p, width / 2.0, color);
    match &annotation.shape {
        Drawn::Rect(a, b) => {
            let rect = Rect::from_two_pos(local(*a), local(*b));
            painter.rect_stroke(rect, width / 2.0, stroke, StrokeKind::Middle);
        }
        Drawn::Ellipse(a, b) => {
            let rect = Rect::from_two_pos(local(*a), local(*b));
            painter.add(Shape::ellipse_stroke(
                rect.center(),
                rect.size() / 2.0,
                stroke,
            ));
        }
        Drawn::Line(..) | Drawn::Arrow(..) => {
            let is_line = matches!(annotation.shape, Drawn::Line(..));
            let pieces = annotation.stroke_pieces();
            let count = pieces.len();
            for (i, piece) in pieces.into_iter().enumerate() {
                let piece: Vec<Pos2> = piece.into_iter().map(local).collect();
                // Round caps at the real ends only, not where the label cuts.
                if let (true, Some(first)) = (i == 0, piece.first()) {
                    dot(*first);
                }
                if let (true, Some(last)) = (is_line && i + 1 == count, piece.last()) {
                    dot(*last);
                }
                if piece.len() >= 2 {
                    painter.add(Shape::line(piece, stroke));
                }
            }
            if let Some(head) = annotation.head() {
                painter.add(Shape::convex_polygon(
                    head.map(local).to_vec(),
                    color,
                    Stroke::NONE,
                ));
            }
        }
        Drawn::Pen(points) => {
            let points: Vec<Pos2> = smooth_points(points).iter().map(|p| local(*p)).collect();
            for p in &points {
                dot(*p);
            }
            if points.len() >= 2 {
                painter.add(Shape::line(points, stroke));
            }
        }
        Drawn::Text { .. } => {}
        Drawn::Step { center, number } => {
            let c = local(*center);
            let r = step_radius(annotation.style.width) / map.px_per_point.x;
            painter.circle_filled(c + vec2(0.0, 1.0), r, Color32::from_black_alpha(60));
            painter.circle_filled(c, r, color);
            let size = step_number_size(annotation.style.width) / map.px_per_point.y;
            painter.text(
                c,
                Align2::CENTER_CENTER,
                number.to_string(),
                FontId::new(size, egui::FontFamily::Name(TEXT_FAMILY.into())),
                step_ink(color),
            );
        }
    }
    if show_label_text && let Some(label_box) = annotation.label_box() {
        let px = label_size(annotation.style.width);
        let font = FontId::new(
            px / map.px_per_point.y,
            egui::FontFamily::Name(TEXT_FAMILY.into()),
        );
        // A step's explanation starts right after its badge, where it is
        // typed (and exported); other labels sit centered in their shape.
        let (at, align) = match annotation.shape {
            Drawn::Step { .. } => (
                pos2(label_box.left() + px * 0.25, label_box.center().y),
                Align2::LEFT_CENTER,
            ),
            _ => (label_box.center(), Align2::CENTER_CENTER),
        };
        painter.text(map.to_local(at), align, &annotation.label, font, color);
    }
}

/// What the editing bar shows besides its layout.
struct BarView<'a> {
    desk: &'a Desktop,
    now: f64,
    hovered: Option<BarButton>,
    /// Where the active-tool pill is (animating between tools).
    tool_pill: Rect,
    /// Pop-in progress and overall fade.
    pop: f32,
    fade: f32,
}

fn paint_edit_bar(
    ctx: &egui::Context,
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    bar: &EditBar,
    bv: &BarView,
) {
    // Grow from 90% around the corner nearest the selection.
    let anchor = bar.panel.right_top();
    let scale = lerp(0.9..=1.0, bv.pop);
    let grow = |r: Rect| {
        Rect::from_min_max(
            anchor + (r.min - anchor) * scale,
            anchor + (r.max - anchor) * scale,
        )
    };
    let alpha = bv.fade * bv.pop;
    glass(painter, screen, view, grow(bar.panel), PANEL_RADIUS, alpha);
    for x in &bar.separators {
        let top = pos2(*x, bar.panel.top() + 10.0);
        let bottom = pos2(*x, bar.panel.bottom() - 10.0);
        let line = [
            anchor + (top - anchor) * scale,
            anchor + (bottom - anchor) * scale,
        ];
        painter.line_segment(
            line,
            Stroke::new(1.0, Color32::from_white_alpha(28).gamma_multiply(alpha)),
        );
    }

    // The active tool's pill (slides between tools) and the primary Copy button.
    let pill = grow(bv.tool_pill);
    painter.rect_filled(pill, BUTTON_RADIUS, ACCENT.gamma_multiply(0.55 * alpha));
    if let Some(copy) = bar.rect(BarButton::Copy).map(grow) {
        let glow = Shadow {
            offset: [0, 3],
            blur: 14,
            spread: 0,
            color: ACCENT.gamma_multiply(0.5 * alpha),
        };
        painter.add(glow.as_shape(copy, BUTTON_RADIUS));
        let copy_hover = ctx.animate_bool_with_time(
            Id::unique("copy-hover"),
            bv.hovered == Some(BarButton::Copy),
            HOVER_TIME,
        );
        let fill = lerp_color(ACCENT, ACCENT_LIGHT, copy_hover);
        painter.rect_filled(copy, BUTTON_RADIUS, fill.gamma_multiply(alpha));
    }
    // Record, while recording: a soft red that breathes, held still when
    // paused, with a red edge.
    if let (Some(rec), Some(button)) = (bv.desk.recording(), bar.rect(BarButton::Record).map(grow))
    {
        let strength = if rec.paused {
            0.22
        } else {
            0.2 + 0.25 * record_pulse(bv.now)
        };
        painter.rect_filled(
            button,
            BUTTON_RADIUS,
            RECORD.gamma_multiply(alpha * strength),
        );
        painter.rect_stroke(
            button,
            BUTTON_RADIUS,
            Stroke::new(1.0, RECORD.gamma_multiply(alpha * 0.8)),
            StrokeKind::Inside,
        );
    }

    // The GIF | MP4 switch: a track with the format in use lit.
    if let (Some(rec), Some(gif), Some(mp4)) = (
        bv.desk.recording(),
        bar.rect(BarButton::Format(OutputFormat::Gif)),
        bar.rect(BarButton::Format(OutputFormat::Mp4)),
    ) {
        let track = grow(gif.union(mp4));
        painter.rect_filled(
            track,
            BUTTON_RADIUS,
            Color32::from_white_alpha(16).gamma_multiply(alpha),
        );
        if let Some(lit) = bar.rect(BarButton::Format(rec.format)).map(grow) {
            painter.rect_filled(lit, BUTTON_RADIUS, ACCENT.gamma_multiply(0.55 * alpha));
        }
    }

    let annotations = bv.desk.annotations();
    for (i, (button, rect)) in bar.buttons.iter().enumerate() {
        let rect = grow(*rect);
        if *button != BarButton::Copy {
            let hover = ctx.animate_bool_with_time(
                Id::unique(("bar-hover", i)),
                bv.hovered == Some(*button),
                HOVER_TIME,
            );
            if hover > 0.0 {
                painter.rect_filled(rect, BUTTON_RADIUS, HOVER.gamma_multiply(hover * alpha));
            }
        }
        let enabled = match button {
            BarButton::Undo => annotations.can_undo(),
            BarButton::Redo => annotations.can_redo(),
            BarButton::Record => bv.desk.recordable_monitor().is_some(),
            _ => true,
        };
        let recording = bv.desk.recording();
        let active = *button == BarButton::Tool(bv.desk.tool())
            || *button == BarButton::Copy
            || (*button == BarButton::Record && recording.is_some());
        let color = if active { Color32::WHITE } else { TEXT };
        let color = color.gamma_multiply(alpha * if enabled { 1.0 } else { 0.35 });
        let icon = Rect::from_center_size(rect.center(), vec2(ICON, ICON) * scale);
        // The Record button shows what a click does: pause while recording,
        // record (resume) otherwise.
        if let BarButton::Format(format) = button {
            let lit = recording.is_some_and(|r| r.format == *format);
            let color = if lit { Color32::WHITE } else { TEXT };
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                button.name(),
                FontId::proportional(12.5 * scale),
                color.gamma_multiply(alpha),
            );
        } else if *button == BarButton::Record && recording.is_some_and(|r| !r.paused) {
            for dx in [-2.6, 2.6] {
                let bar = Rect::from_center_size(
                    icon.center() + vec2(dx * scale, 0.0),
                    vec2(2.8, 10.0) * scale,
                );
                painter.rect_filled(bar, 1.0, color);
            }
        } else {
            paint_bar_icon(painter, *button, icon, color, bv.desk.style(), alpha);
        }
    }
}

/// Line icons for the editing bar, drawn into the square `r`.
/// Draws `button`'s icon in `r`; the color and width icons show `style`.
pub(crate) fn paint_bar_icon(
    painter: &Painter,
    button: BarButton,
    r: Rect,
    color: Color32,
    style: crate::annotation::Style,
    alpha: f32,
) {
    let stroke = Stroke::new(1.6, color);
    let c = r.center();
    let s = r.width() / 14.0;
    let at = |x: f32, y: f32| r.min + vec2(x, y) * s;
    let head = |tip: Pos2, dir: Vec2| {
        let dir = dir.normalized();
        let side = dir.rot90() * 2.6 * s;
        let base = tip - dir * 3.6 * s;
        painter.add(Shape::convex_polygon(
            vec![tip, base + side, base - side],
            color,
            Stroke::NONE,
        ));
    };
    match button {
        BarButton::Tool(Tool::Move) => {
            // A mouse pointer.
            let pointer = [
                at(3.0, 1.0),
                at(3.0, 12.0),
                at(5.8, 9.4),
                at(7.8, 13.4),
                at(9.6, 12.6),
                at(7.6, 8.7),
                at(11.4, 8.7),
            ];
            painter.add(Shape::closed_line(
                pointer.to_vec(),
                Stroke::new(1.4, color),
            ));
        }
        BarButton::Tool(Tool::Rect) => {
            painter.rect_stroke(r.shrink(1.5 * s), 2.0 * s, stroke, StrokeKind::Middle);
        }
        BarButton::Tool(Tool::Ellipse) => {
            painter.add(Shape::ellipse_stroke(c, vec2(6.0, 5.0) * s, stroke));
        }
        BarButton::Tool(Tool::Line) => {
            painter.line_segment([at(1.5, 12.5), at(12.5, 1.5)], stroke);
        }
        BarButton::Tool(Tool::Step) => {
            painter.circle_stroke(c, 6.2 * s, stroke);
            let one = Stroke::new(1.7, color);
            painter.line_segment([at(7.3, 4.0), at(7.3, 10.0)], one);
            painter.line_segment([at(5.6, 5.4), at(7.3, 4.0)], one);
        }
        BarButton::Tool(Tool::Text) => {
            let stroke = Stroke::new(1.9, color);
            painter.line_segment([at(2.0, 2.0), at(12.0, 2.0)], stroke);
            painter.line_segment([at(7.0, 2.0), at(7.0, 12.5)], stroke);
            painter.line_segment([at(5.0, 12.5), at(9.0, 12.5)], Stroke::new(1.4, color));
        }
        BarButton::Tool(Tool::Arrow) => {
            painter.line_segment([at(1.5, 12.5), at(10.0, 4.0)], stroke);
            head(at(13.0, 1.0), vec2(1.0, -1.0));
        }
        BarButton::Tool(Tool::Pen) => {
            let points: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let t = i as f32 / 16.0;
                    at(
                        1.0 + 12.0 * t,
                        7.0 + (t * std::f32::consts::TAU).sin() * 4.0,
                    )
                })
                .collect();
            painter.add(Shape::line(points, stroke));
        }
        BarButton::Color => {
            painter.circle_filled(c, 6.0 * s, style.color.gamma_multiply(alpha));
            painter.circle_stroke(
                c,
                6.0 * s,
                Stroke::new(1.5, Color32::from_white_alpha(200).gamma_multiply(alpha)),
            );
        }
        BarButton::Width => {
            let width = style.width;
            let thickness = match WIDTHS.iter().position(|w| *w == width) {
                Some(i) => [1.5, 3.0, 4.5][i],
                None => (width * 0.45).clamp(1.0, 6.0),
            } * s;
            painter.line_segment([at(2.0, 7.0), at(12.0, 7.0)], Stroke::new(thickness, color));
            painter.circle_filled(at(2.0, 7.0), thickness / 2.0, color);
            painter.circle_filled(at(12.0, 7.0), thickness / 2.0, color);
        }
        BarButton::Undo | BarButton::Redo => {
            let flip = if button == BarButton::Undo { 1.0 } else { -1.0 };
            let center = at(7.0, 8.0);
            let points: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 12.0);
                    center + vec2(-a.cos() * 5.0 * flip, -a.sin() * 5.0) * s
                })
                .collect();
            painter.add(Shape::line(points, stroke));
            head(center + vec2(-5.0 * flip, 3.2) * s, vec2(0.0, 1.0));
        }
        // The record symbol: a ring around a red dot.
        BarButton::Record => {
            painter.circle_stroke(c, 6.4 * s, stroke);
            painter.circle_filled(c, 3.6 * s, RECORD.gamma_multiply(alpha));
        }
        BarButton::Cancel => {
            let stroke = Stroke::new(2.0, CANCEL.gamma_multiply(alpha));
            painter.line_segment([at(2.5, 2.5), at(11.5, 11.5)], stroke);
            painter.line_segment([at(2.5, 11.5), at(11.5, 2.5)], stroke);
        }
        BarButton::Save => {
            painter.rect_stroke(r.shrink(1.0 * s), 2.0 * s, stroke, StrokeKind::Middle);
            painter.rect_stroke(
                Rect::from_min_max(at(4.0, 1.0), at(10.0, 5.0)),
                0.5 * s,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(at(3.5, 8.5), at(10.5, 13.0)),
                0.5 * s,
                stroke,
                StrokeKind::Middle,
            );
        }
        BarButton::Copy => {
            painter.rect_stroke(
                Rect::from_min_max(at(2.0, 2.5), at(12.0, 13.5)),
                2.0 * s,
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_filled(
                Rect::from_min_max(at(4.5, 0.8), at(9.5, 4.0)),
                1.2 * s,
                color,
            );
            painter.line_segment([at(4.5, 7.5), at(9.5, 7.5)], Stroke::new(1.3, color));
            painter.line_segment([at(4.5, 10.0), at(8.0, 10.0)], Stroke::new(1.3, color));
        }
        // Words, not icons: drawn with the bar.
        BarButton::Format(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
/// What one popover frame shows.
struct PopoverView<'a> {
    kind: Popover,
    layout: &'a PopoverLayout,
    /// The panel as drawn (it grows when the editor opens).
    panel: Rect,
    hovered_item: Option<usize>,
    hovered_editor_button: bool,
    editor_open: bool,
    px_per_point: f32,
}

fn paint_popover(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    popover: &PopoverView,
    desk: &Desktop,
    alpha: f32,
) {
    let (kind, layout) = (popover.kind, popover.layout);
    let custom = desk.custom();
    let anchor = layout.panel.center_top();
    let scale = lerp(0.9..=1.0, alpha);
    let grow = |r: Rect| {
        Rect::from_min_max(
            anchor + (r.min - anchor) * scale,
            anchor + (r.max - anchor) * scale,
        )
    };
    glass(
        painter,
        screen,
        view,
        grow(popover.panel),
        PANEL_RADIUS,
        alpha,
    );
    let style = desk.style();
    for (i, item) in layout.items.iter().enumerate() {
        let item = grow(*item);
        let hover = popover.hovered_item == Some(i);
        match kind {
            Popover::Color => {
                let Some(&color) = desk.palette().colors().get(i) else {
                    continue;
                };
                let radius = if hover { 10.5 } else { 9.0 } * scale;
                if color == style.color {
                    painter.circle_stroke(
                        item.center(),
                        12.5 * scale,
                        Stroke::new(2.0, Color32::WHITE.gamma_multiply(alpha)),
                    );
                }
                painter.circle_filled(item.center(), radius, color.gamma_multiply(alpha));
                painter.circle_stroke(
                    item.center(),
                    radius,
                    Stroke::new(1.0, Color32::from_white_alpha(60).gamma_multiply(alpha)),
                );
            }
            Popover::Width => {
                if WIDTHS[i] == style.width {
                    painter.rect_filled(item, BUTTON_RADIUS, ACCENT.gamma_multiply(0.55 * alpha));
                } else if hover {
                    painter.rect_filled(item, BUTTON_RADIUS, HOVER.gamma_multiply(alpha));
                }
                let thickness = (WIDTHS[i] / popover.px_per_point).clamp(1.5, 12.0) * scale;
                let (a, b) = (
                    item.left_center() + vec2(9.0, 0.0),
                    item.right_center() - vec2(9.0, 0.0),
                );
                let color = TEXT.gamma_multiply(alpha);
                painter.line_segment([a, b], Stroke::new(thickness, color));
                painter.circle_filled(a, thickness / 2.0, color);
                painter.circle_filled(b, thickness / 2.0, color);
            }
        }
    }

    // A thin line, then the button that opens the detailed editor.
    let row = grow(layout.items[0]).y_range();
    let x = anchor.x + (layout.divider - anchor.x) * scale;
    painter.vline(
        x,
        (row.min + 4.0)..=(row.max - 4.0),
        Stroke::new(1.0, GLASS_BORDER.gamma_multiply(2.0 * alpha)),
    );
    // It holds the custom color or width, and is marked like the others
    // while that is in use.
    let button = grow(layout.editor_button);
    let in_use = match kind {
        Popover::Color => custom.is_color(style.color, desk.palette()),
        Popover::Width => custom.is_width(style.width),
    };
    if popover.editor_open || (in_use && kind == Popover::Width) {
        painter.rect_filled(button, BUTTON_RADIUS, ACCENT.gamma_multiply(0.55 * alpha));
    } else if popover.hovered_editor_button {
        painter.rect_filled(button, BUTTON_RADIUS, HOVER.gamma_multiply(alpha));
    }
    match kind {
        Popover::Color => {
            if in_use && !popover.editor_open {
                painter.circle_stroke(
                    button.center(),
                    12.5 * scale,
                    Stroke::new(2.0, Color32::WHITE.gamma_multiply(alpha)),
                );
            }
            picker::paint_hue_ring(painter, button.center(), 7.5 * scale, custom.color, alpha);
        }
        Popover::Width => {
            picker::paint_slider_icon(painter, button.center(), scale, TEXT.gamma_multiply(alpha));
        }
    }
}

/// A small label above (or below) the bar naming a button and its shortcut.
#[allow(clippy::too_many_arguments)]
fn paint_tooltip(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    bar: &EditBar,
    button: Rect,
    text: &str,
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(12.0),
        TEXT.gamma_multiply(alpha),
    );
    let size = galley.size() + vec2(16.0, 8.0);
    let above = bar.panel.min.y - 6.0 - size.y;
    let top = if above >= screen.min.y {
        above
    } else {
        bar.panel.max.y + 6.0
    };
    let left = (button.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    let pill = Rect::from_min_size(pos2(left, top), size).translate(vec2(0.0, 3.0 * (1.0 - alpha)));
    glass(painter, screen, view, pill, BUTTON_RADIUS, alpha);
    painter.galley(
        pill.center() - galley.size() / 2.0,
        galley,
        TEXT.gamma_multiply(alpha),
    );
}

/// A confirmation like "Saved" shown while the overlay closes.
/// A message in a glass pill near the bottom of the screen, after a check
/// mark when `check` (something was done).
fn paint_toast(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    text: &str,
    alpha: f32,
    check: bool,
) {
    if alpha <= 0.0 {
        return;
    }
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(14.0),
        TEXT.gamma_multiply(alpha),
    );
    let size = galley.size() + vec2(if check { 52.0 } else { 36.0 }, 18.0);
    let center = pos2(
        screen.center().x,
        screen.max.y - 120.0 + 8.0 * (1.0 - alpha),
    );
    let pill = Rect::from_center_size(center, size * lerp(0.94..=1.0, alpha));
    glass(
        painter,
        screen,
        view,
        pill,
        CornerRadius::same(255).nw,
        alpha,
    );
    let text_left = if check {
        let mark = pill.left_center() + vec2(20.0, 0.0);
        let stroke = Stroke::new(2.0, CONFIRM.gamma_multiply(alpha));
        painter.line_segment([mark + vec2(-5.0, 0.0), mark + vec2(-1.5, 3.5)], stroke);
        painter.line_segment([mark + vec2(-1.5, 3.5), mark + vec2(5.0, -3.5)], stroke);
        mark.x + 12.0
    } else {
        pill.left() + 18.0
    };
    painter.galley(
        pos2(text_left, pill.center().y - galley.size().y / 2.0),
        galley,
        TEXT.gamma_multiply(alpha),
    );
}

/// A small frosted pill under the mode bar explaining what to do next.
/// Where the hint's top goes: under the mode bar, or in its place while
/// recording (there is no mode to pick then).
fn hint_top(screen: Rect, recording: bool) -> f32 {
    if recording {
        screen.min.y + MODE_BAR_TOP - BAR_PADDING
    } else {
        screen.min.y + MODE_BAR_TOP + BUTTON + BAR_PADDING + 10.0
    }
}

/// The hint's height, padding included.
const HINT_HEIGHT: f32 = 30.0;

fn paint_hint(
    painter: &Painter,
    screen: Rect,
    view: &OverlayView,
    text: &str,
    (drop, recording): (Vec2, bool),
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
    let top = hint_top(screen, recording);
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
    use crate::annotation::{PALETTE, Palette};
    use crate::desktop::Recording;
    use crate::edit_bar::Toolbar;
    use egui::{Event, Key, Modifiers, PointerButton, RawInput, Rect, pos2, vec2};

    /// One overlay window over a desktop of two monitors (in global pixels):
    /// monitor 0 is 1200x800 at (0,0); monitor 1 is 1200x800 to its left. The
    /// window is 600x400 points, so 2 px per point.
    struct Harness {
        ctx: egui::Context,
        texture: egui::TextureHandle,
        blurred: egui::TextureHandle,
        /// The textures painted in the last frame.
        textures: Vec<egui::TextureId>,
        state: OverlayState,
        desk: Desktop,
        monitor: usize,
        time: f64,
        repaint_requested: bool,
        /// The texts drawn in the last frame.
        texts: Vec<String>,
        /// The colors rectangles were filled with in the last frame.
        fills: Vec<egui::Color32>,
    }

    fn monitors() -> Vec<Rect> {
        vec![
            Rect::from_min_size(pos2(0., 0.), vec2(1200., 800.)),
            Rect::from_min_size(pos2(-1200., 0.), vec2(1200., 800.)),
        ]
    }

    impl Harness {
        fn new() -> Self {
            Self::on(0, CaptureMode::Area)
        }

        fn on(monitor: usize, mode: CaptureMode) -> Self {
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::fonts::font_definitions(None));
            let texture = ctx.load_texture(
                "capture",
                egui::ColorImage::filled([2, 2], egui::Color32::GRAY),
                egui::TextureOptions::NEAREST,
            );
            let blurred = ctx.load_texture(
                "blurred",
                egui::ColorImage::filled([2, 2], egui::Color32::DARK_GRAY),
                egui::TextureOptions::LINEAR,
            );
            Self {
                ctx,
                texture,
                blurred,
                textures: Vec::new(),
                state: OverlayState::default(),
                desk: Desktop::new(monitors(), mode, None),
                monitor,
                time: 0.0,
                repaint_requested: false,
                texts: Vec::new(),
                fills: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            self.time += 0.01;
            let time = self.time;
            self.frame_at(time, events)
        }

        fn frame_with(
            &mut self,
            modifiers: Modifiers,
            events: Vec<Event>,
        ) -> Option<OverlayOutcome> {
            let mut all = vec![Event::ModifiersChanged(modifiers)];
            all.extend(events);
            let outcome = self.frame(all);
            self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
            outcome
        }

        fn frame_at(&mut self, time: f64, events: Vec<Event>) -> Option<OverlayOutcome> {
            self.time = time;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(600., 400.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let origin = monitors()[self.monitor].min;
            let view = OverlayView {
                capture: self.texture.id(),
                blurred: self.blurred.id(),
                image_size: [1200, 800],
                view_px: [1200, 800],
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
            self.texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            self.textures = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => rect.brush.as_ref().map(|b| b.fill_texture_id),
                    egui::Shape::Mesh(mesh) => Some(mesh.texture_id),
                    _ => None,
                })
                .collect();
            self.fills = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) => Some(rect.fill),
                    _ => None,
                })
                .collect();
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

    fn key_with(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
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
        Rect::from_min_size(pos2(0., 0.), vec2(600., 400.))
    }

    /// Where the editing bar's `button` is for the usual selection.
    fn bar_button(button: BarButton) -> Pos2 {
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        edit_bar(sel, screen(), &Toolbar::default())
            .rect(button)
            .unwrap()
            .center()
    }

    /// The same, on the bar a recording shows.
    fn recording_bar_button(button: BarButton) -> Pos2 {
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        recording_bar(sel, screen(), &Toolbar::default())
            .rect(button)
            .unwrap()
            .center()
    }

    #[test]
    fn corner_brackets_hug_each_corner_and_shrink_on_small_selections() {
        let rect = Rect::from_min_max(pos2(100., 100.), pos2(400., 300.));
        let brackets = corner_brackets(rect);
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
        for (bracket, corner) in brackets.iter().zip(corners) {
            let (first, last) = (bracket[0], *bracket.last().unwrap());
            // One arm along each edge, 18 points long.
            assert_eq!(first.x, corner.x);
            assert_eq!((first.y - corner.y).abs(), 18.0);
            assert_eq!(last.y, corner.y);
            assert_eq!((last.x - corner.x).abs(), 18.0);
            assert!(bracket.iter().all(|p| rect.expand(0.01).contains(*p)));
        }
        let small = Rect::from_min_size(pos2(0., 0.), vec2(12., 30.));
        let [top_left, ..] = corner_brackets(small);
        assert_eq!(top_left.last().unwrap().x, 4.0);
    }

    #[test]
    fn the_magnifier_follows_the_pointer_and_flips_at_the_edges() {
        let s = screen();
        let r = magnifier_rect(pos2(100., 100.), s);
        assert!(r.left() > 100. && r.top() > 100.);
        let r = magnifier_rect(pos2(590., 390.), s);
        assert!(r.right() < 590. && r.bottom() < 390.);
        assert!(s.contains_rect(r));
    }

    #[test]
    fn the_selection_size_is_shown_once() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![]);
        let sizes: Vec<_> = h.texts.iter().filter(|t| t.contains('×')).collect();
        assert_eq!(sizes, ["80 × 60"]);
    }

    #[test]
    fn the_size_label_sits_above_the_selection_unless_there_is_no_room() {
        let size = vec2(80., 22.);
        let sel = Rect::from_min_max(pos2(100., 200.), pos2(300., 300.));
        let label = size_label_rect(sel, size, screen(), None);
        // Clear of the corner brackets.
        assert_eq!(label.left_bottom(), pos2(100., 188.));
        // Against the top of the screen: inside the corner instead.
        let top = Rect::from_min_max(pos2(100., 10.), pos2(300., 100.));
        let label = size_label_rect(top, size, screen(), None);
        assert!(top.contains_rect(label));
        // Under the mode bar: inside too.
        let bar = mode_bar_area(screen());
        let under = Rect::from_min_max(pos2(bar.center().x, bar.bottom() + 20.), pos2(500., 380.));
        let label = size_label_rect(under, size, screen(), Some(bar));
        assert!(under.contains_rect(label) && !label.intersects(bar));
    }

    #[test]
    fn a_recording_hint_names_what_works_from_any_app() {
        // Keys reach the overlay only while it has the focus, which clicking
        // into the app being recorded takes away; PrintScreen and the bar's
        // buttons always work.
        assert!(RECORDING_HINT.contains("PrintScreen"));
        assert!(!RECORDING_HINT.contains("Esc"));
    }

    #[test]
    fn a_recording_hint_takes_the_mode_bar_row() {
        let bar = mode_bar_area(screen());
        let capturing = hint_top(screen(), false);
        let recording = hint_top(screen(), true);
        assert!(
            capturing > mode_bar(screen())[0].1.bottom(),
            "under the mode bar"
        );
        assert!(recording < capturing);
        assert!(
            (recording - bar.top()).abs() < 0.01,
            "where the mode bar was"
        );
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
                x: -1180,
                y: 120,
                w: 80,
                h: 60
            })
        );
    }

    #[test]
    fn enter_finishes_and_escape_cancels() {
        let mut h = Harness::new();
        assert_eq!(h.frame(vec![key(Key::Enter)]), None);
        select(&mut h);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(OverlayOutcome::Finish(SELECTED, Action::Enter))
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
    fn the_copy_button_copies() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Copy);
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::Finish(SELECTED, Action::Copy))
        );
    }

    #[test]
    fn the_save_button_saves() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Save);
        assert_eq!(
            h.frame(click(c.x, c.y)),
            Some(OverlayOutcome::Finish(SELECTED, Action::Save))
        );
    }

    #[test]
    fn the_cancel_button_cancels() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Cancel);
        assert_eq!(h.frame(click(c.x, c.y)), Some(OverlayOutcome::Cancelled));
    }

    #[test]
    fn the_bar_is_only_on_the_monitor_holding_the_corner() {
        // The selection sits on monitor 0; this window is monitor 1, so
        // clicking where its bar would be does not copy anything.
        let mut h = Harness::on(1, CaptureMode::Area);
        h.desk.pointer_moved(0, Some(pos2(20., 120.)));
        h.desk.press(pos2(20., 120.));
        h.desk.release(pos2(100., 180.));
        let c = bar_button(BarButton::Copy);
        assert_eq!(h.frame(click(c.x, c.y)), None);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn tool_keys_pick_a_tool_and_drags_then_draw() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::R)]);
        assert_eq!(h.desk.tool(), Tool::Rect);
        drag(&mut h, (20., 65.), (40., 85.));
        assert_eq!(h.desk.annotations().iter().count(), 1);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn the_bar_tool_buttons_pick_a_tool() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Tool(Tool::Arrow));
        h.frame(click(c.x, c.y));
        assert_eq!(h.desk.tool(), Tool::Arrow);
    }

    #[test]
    fn the_color_popover_sets_the_color() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Color);
        h.frame(click(c.x, c.y));
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let layout = popover_layout(
            Popover::Color,
            8,
            &edit_bar(sel, screen(), &Toolbar::default()),
            screen(),
            false,
        );
        let swatch = layout.items[4].center();
        h.frame(click(swatch.x, swatch.y));
        assert_eq!(h.desk.style().color, PALETTE[4]);
        // The popover closed: clicking the same spot again does nothing.
        h.desk.set_color(PALETTE[0]);
        h.frame(click(swatch.x, swatch.y));
        assert_eq!(h.desk.style().color, PALETTE[0]);
    }

    #[test]
    fn the_color_popover_offers_the_users_palette() {
        let mut h = Harness::new();
        let (teal, pink) = (
            Color32::from_rgb(20, 184, 166),
            Color32::from_rgb(236, 72, 153),
        );
        h.desk
            .set_palette(Palette::from_rgb(&[[20, 184, 166], [236, 72, 153]]).unwrap());
        select(&mut h);
        let c = bar_button(BarButton::Color);
        h.frame(click(c.x, c.y));
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let layout = popover_layout(
            Popover::Color,
            2,
            &edit_bar(sel, screen(), &Toolbar::default()),
            screen(),
            false,
        );
        assert_eq!(layout.items.len(), 2);
        let second = layout.items[1].center();
        h.frame(click(second.x, second.y));
        assert_eq!(h.desk.style().color, pink);
        assert_ne!(h.desk.style().color, teal);
    }

    #[test]
    fn a_step_just_made_shows_no_edit_hint_until_the_pointer_comes_back() {
        for y in [70., 88.] {
            let mut h = Harness::new();
            select(&mut h);
            h.frame(vec![key(Key::S)]);
            slow_click(&mut h, 20., y);
            h.frame(vec![Event::Text("Here".into())]);
            h.frame(vec![key(Key::Escape)]);
            let t = h.time;
            h.frame_at(t + 1.0, vec![]);
            assert!(!h.texts.iter().any(|s| s.contains("to edit")), "y {y}");
            // Away and back: now it is a real hover.
            h.frame_at(t + 1.1, vec![moved(300., 300.)]);
            h.frame_at(t + 1.2, vec![moved(20., y)]);
            h.frame_at(t + 2.0, vec![]);
            assert!(h.texts.iter().any(|s| s.contains("to edit")), "y {y}");
        }
    }

    #[test]
    fn hovering_a_step_shows_how_to_edit_it_after_a_moment() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::S)]);
        slow_click(&mut h, 20., 70.);
        h.frame(vec![Event::Text("Here".into())]);
        h.frame(vec![key(Key::Escape)]); // the explanation is done
        h.frame(vec![key(Key::P)]);
        h.frame(vec![moved(300., 300.)]);
        let t = h.time;
        h.frame_at(t + 0.05, vec![moved(20., 70.)]);
        assert!(!h.texts.iter().any(|s| s.contains("to edit")), "not yet");
        h.frame_at(t + 1.0, vec![]);
        assert!(h.texts.iter().any(|s| s == "Double-click to edit"));
    }

    #[test]
    fn arrow_keys_nudge_the_selection_shift_by_ten() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::ArrowRight)]);
        h.frame_with(
            Modifiers::SHIFT,
            vec![key_with(Key::ArrowDown, Modifiers::SHIFT)],
        );
        assert_eq!(
            h.desk.confirm(),
            Some(DeskRect {
                x: SELECTED.x + 1,
                y: SELECTED.y + 10,
                ..SELECTED
            })
        );
    }

    fn wheel(up: bool) -> Event {
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, if up { 1.0 } else { -1.0 }),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn the_wheel_changes_the_width_while_drawing() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![moved(30., 75.), wheel(true)]);
        assert_eq!(h.desk.style().width, WIDTHS[1], "not with the move tool");
        h.frame(vec![key(Key::R)]);
        h.frame(vec![moved(30., 75.), wheel(true)]);
        assert_eq!(h.desk.style().width, WIDTHS[2]);
        h.frame(vec![wheel(false)]);
        h.frame(vec![wheel(false)]);
        assert_eq!(h.desk.style().width, WIDTHS[0]);
    }

    #[test]
    fn the_delete_key_removes_the_picked_drawing_but_not_while_typing() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::A)]);
        drag(&mut h, (20., 70.), (45., 70.));
        h.frame(vec![key(Key::V)]);
        h.frame(click(30., 70.));
        assert_eq!(h.desk.picked(), Some(0));
        h.frame(vec![key(Key::Delete)]);
        assert_eq!(h.desk.annotations().iter().count(), 0);
        // While typing, Delete edits the text instead.
        h.frame(vec![key(Key::T)]);
        h.frame(click(20., 70.));
        h.frame(vec![Event::Text("Hi".into())]);
        h.frame(vec![key(Key::Delete)]);
        assert!(h.desk.is_editing_text());
    }

    #[test]
    fn changed_shortcuts_drive_the_capture() {
        use crate::keys::{Command, KeyCombo, Keymap};
        let mut h = Harness::new();
        let mut keys = Keymap::default();
        keys.bind(Command::Tool(Tool::Arrow), Some(KeyCombo::plain(Key::Q)));
        keys.bind(Command::Save, Some(KeyCombo::plain(Key::F2)));
        h.desk.set_keymap(keys);
        select(&mut h);
        h.frame(vec![key(Key::A)]);
        assert_eq!(h.desk.tool(), Tool::Move, "A is free now");
        h.frame(vec![key(Key::Q)]);
        assert_eq!(h.desk.tool(), Tool::Arrow);
        assert_eq!(
            h.frame(vec![key(Key::F2)]),
            Some(OverlayOutcome::Finish(SELECTED, Action::Save))
        );
    }

    fn record(h: &mut Harness, paused: bool, secs: u64) {
        h.desk.set_recording(Some(Recording {
            monitor: 0,
            paused,
            elapsed: std::time::Duration::from_secs(secs),
            format: OutputFormat::Gif,
        }));
    }

    #[test]
    fn a_recording_leaves_the_pace_of_frames_to_the_app() {
        // The app redraws on its recording tick; asking egui for every frame
        // as well kept a screen-sized overlay painting nonstop over what is
        // recorded, and the time lagged behind.
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 3);
        h.frame(vec![]);
        // Once the frame has turned red.
        let t = h.time;
        h.frame_at(t + 2.0, vec![]);
        h.frame_at(t + 4.0, vec![]);
        assert!(!h.repaint_requested);
    }

    #[test]
    fn the_time_stays_while_drawing_on_a_recording() {
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 3);
        h.frame(vec![key(Key::R)]);
        h.frame(vec![
            moved(20., 70.),
            button(20., 70., PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(30., 80.)]);
        assert!(h.desk.annotations().is_drawing());
        assert!(h.texts.iter().any(|t| t == "0:03"), "{:?}", h.texts);
        assert!(h.texts.iter().any(|t| t == RECORDING_HINT), "{:?}", h.texts);
    }

    #[test]
    fn a_saved_recording_closes_on_its_message_alone() {
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, true, 3);
        h.frame(vec![]);
        h.state.hold("Saving…");
        h.frame(vec![]);
        assert_eq!(h.texts, ["Saving…"]);
        // Saved: the message changes, and nothing else comes back.
        h.state.begin_close_with(false, Some("Copied"));
        let t = h.time;
        for dt in [0.0, 0.05, 0.3] {
            h.frame_at(t + dt, vec![]);
            assert_eq!(h.texts, ["Copied"], "at {dt}");
        }
    }

    #[test]
    fn record_reports_and_the_bar_shows_red() {
        let mut h = Harness::new();
        select(&mut h);
        let r = bar_button(BarButton::Record);
        assert_eq!(h.frame(click(r.x, r.y)), Some(OverlayOutcome::Record));
        record(&mut h, false, 3);
        h.frame(vec![]);
        // The dot or pause mark is drawn, not typed: no font has to have it.
        assert!(h.texts.iter().any(|t| t == "0:03"), "{:?}", h.texts);
        record(&mut h, true, 65);
        h.frame(vec![]);
        assert!(h.texts.iter().any(|t| t == "1:05"), "{:?}", h.texts);
    }

    #[test]
    fn the_record_button_says_what_a_click_does() {
        let mut h = Harness::new();
        select(&mut h);
        let tip = |h: &mut Harness, r: Pos2| {
            let t = h.time;
            h.frame_at(t + 0.05, vec![moved(r.x, r.y)]);
            h.frame_at(t + 1.0, vec![]);
            h.texts.iter().find(|t| t.contains("Ctrl+R")).cloned()
        };
        let r = bar_button(BarButton::Record);
        assert_eq!(tip(&mut h, r).as_deref(), Some("Record  Ctrl+R"));
        let r = recording_bar_button(BarButton::Record);
        record(&mut h, false, 1);
        h.frame(vec![moved(0., 0.)]);
        assert_eq!(tip(&mut h, r).as_deref(), Some("Pause  Ctrl+R"));
        record(&mut h, true, 1);
        h.frame(vec![moved(0., 0.)]);
        assert_eq!(tip(&mut h, r).as_deref(), Some("Resume  Ctrl+R"));
    }

    #[test]
    fn the_bar_switches_a_recording_between_gif_and_mp4() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![]);
        assert!(!h.texts.iter().any(|t| t == "GIF"), "only while recording");
        record(&mut h, false, 1);
        h.frame(vec![]);
        assert!(h.texts.iter().any(|t| t == "GIF"), "{:?}", h.texts);
        assert!(h.texts.iter().any(|t| t == "MP4"), "{:?}", h.texts);
        let mp4 = recording_bar_button(BarButton::Format(OutputFormat::Mp4));
        assert_eq!(
            h.frame(click(mp4.x, mp4.y)),
            Some(OverlayOutcome::RecordFormat(OutputFormat::Mp4))
        );
        // The one in use already: nothing to do.
        let gif = recording_bar_button(BarButton::Format(OutputFormat::Gif));
        assert_eq!(h.frame(click(gif.x, gif.y)), None);
    }

    #[test]
    fn save_and_copy_finish_a_recording_without_a_pause() {
        let c = recording_bar_button(BarButton::Copy);
        let s = recording_bar_button(BarButton::Save);
        for paused in [false, true] {
            let mut h = Harness::new();
            select(&mut h);
            record(&mut h, paused, 1);
            assert_eq!(
                h.frame(click(c.x, c.y)),
                Some(OverlayOutcome::Finish(SELECTED, Action::Copy))
            );
            let mut h = Harness::new();
            select(&mut h);
            record(&mut h, paused, 1);
            assert_eq!(
                h.frame(click(s.x, s.y)),
                Some(OverlayOutcome::Finish(SELECTED, Action::Save))
            );
            let mut h = Harness::new();
            select(&mut h);
            record(&mut h, paused, 1);
            assert_eq!(
                h.frame(vec![key(Key::Enter)]),
                Some(OverlayOutcome::Finish(SELECTED, Action::Enter))
            );
        }
    }

    #[test]
    fn escape_discards_a_recording_on_the_second_press() {
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 1);
        assert_eq!(h.frame(vec![key(Key::Escape)]), None);
        h.frame(vec![]);
        assert!(h.texts.iter().any(|t| t == "Press again to discard"));
        assert_eq!(
            h.frame(vec![key(Key::Escape)]),
            Some(OverlayOutcome::Cancelled)
        );
    }

    #[test]
    fn the_mode_bar_is_inert_while_recording() {
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 1);
        let screen_mode = mode_bar(screen())[1].1.center();
        assert_eq!(h.frame(click(screen_mode.x, screen_mode.y)), None);
        assert_eq!(h.frame(vec![key(Key::Num2)]), None);
        assert_eq!(h.desk.mode(), CaptureMode::Area);
    }

    #[test]
    fn a_recording_lets_clicks_through_but_on_the_bar_and_drawings() {
        let mut h = Harness::new();
        select(&mut h);
        let inside = pos2(60.0, 150.0);
        let outside = pos2(500.0, 500.0);
        assert!(!click_through(&h.desk, None, inside), "not recording");
        assert!(!click_through(&h.desk, None, outside), "not recording");
        record(&mut h, false, 1);
        assert!(click_through(&h.desk, None, inside));
        assert!(click_through(&h.desk, None, outside));
        let bar = Rect::from_center_size(inside, vec2(40.0, 40.0));
        assert!(!click_through(&h.desk, Some(bar), inside), "over the bar");
        h.desk.set_tool(Tool::Rect);
        assert!(!click_through(&h.desk, None, inside), "drawing");
        assert!(click_through(&h.desk, None, outside), "nothing to draw on");
    }

    #[test]
    fn a_recording_catches_clicks_on_the_area_only_while_drawing() {
        // A see-through window gets no clicks where nothing is painted, so
        // the area takes a wash too faint to see while a drawing tool is
        // out, and none with the move tool (clicks go to the app there).
        let wash = Color32::from_black_alpha(1);
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 1);
        h.desk.set_tool(Tool::Move);
        let t = h.time;
        h.frame_at(t + 1.0, vec![]);
        assert!(!h.fills.contains(&wash));
        h.desk.set_tool(Tool::Text);
        h.frame_at(t + 2.0, vec![]);
        assert!(h.fills.contains(&wash));
    }

    #[test]
    fn a_recording_leaves_every_screen_live() {
        // The monitor recorded and another one: no frozen capture, no dim,
        // no mode bar.
        for monitor in [0, 1] {
            let mut h = Harness::on(monitor, CaptureMode::Area);
            select(&mut h);
            let t = h.time;
            h.frame_at(t + 1.0, vec![]);
            assert!(h.fills.contains(&DIM), "dimmed while selecting");
            if h.desk.controls_monitor() == monitor {
                assert!(h.texts.iter().any(|t| t == "Screen"), "{:?}", h.texts);
            }
            h.desk.set_recording(Some(Recording {
                monitor,
                paused: false,
                elapsed: std::time::Duration::from_secs(1),
                format: OutputFormat::Gif,
            }));
            // The other monitor's view of a recording on this one.
            let mut other = Harness::on(1 - monitor, CaptureMode::Area);
            other.desk = h.desk.clone();
            for h in [&mut h, &mut other] {
                h.frame_at(t + 2.0, vec![]);
                let capture = h.texture.id();
                assert!(!h.textures.contains(&capture), "monitor {}", h.monitor);
                assert!(!h.fills.contains(&DIM), "monitor {}", h.monitor);
                assert!(!h.texts.iter().any(|t| t == "Screen"), "{:?}", h.texts);
            }
        }
    }

    #[test]
    fn the_selection_stays_put_while_recording() {
        let mut h = Harness::new();
        select(&mut h);
        record(&mut h, false, 1);
        // A drag on the dimmed part with the move tool would start a new
        // selection; while recording it must not.
        drag(&mut h, (200., 200.), (300., 300.));
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn the_recorded_monitor_shows_no_frozen_capture() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![]);
        let capture = h.texture.id();
        assert!(h.textures.contains(&capture));
        record(&mut h, false, 1);
        h.frame(vec![]);
        assert!(!h.textures.contains(&capture));
    }

    #[test]
    fn hidden_tools_leave_the_bar_and_their_keys_stop_working() {
        let mut h = Harness::new();
        let mut toolbar = Toolbar::default();
        toolbar.set_shown(BarButton::Tool(Tool::Rect), false);
        h.desk.set_toolbar(toolbar.clone());
        select(&mut h);
        h.frame(vec![key(Key::R)]);
        assert_eq!(h.desk.tool(), Tool::Move);
        h.frame(vec![key(Key::S)]);
        assert_eq!(h.desk.tool(), Tool::Step);
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        assert!(
            edit_bar(sel, screen(), &toolbar)
                .rect(BarButton::Tool(Tool::Rect))
                .is_none()
        );
    }

    /// A click as it really arrives: press and release in separate frames.
    fn slow_click(h: &mut Harness, x: f32, y: f32) -> Option<OverlayOutcome> {
        h.frame(vec![moved(x, y)]);
        h.frame(vec![button(x, y, PointerButton::Primary, true)]);
        h.frame(vec![button(x, y, PointerButton::Primary, false)])
    }

    fn step_labels(h: &Harness) -> Vec<String> {
        h.desk
            .annotations()
            .iter()
            .map(|a| a.label.clone())
            .collect()
    }

    #[test]
    fn a_new_step_takes_typing_right_away() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::S)]);
        slow_click(&mut h, 20., 70.);
        h.frame(vec![]);
        h.frame(vec![Event::Text("Open it".into())]);
        assert_eq!(step_labels(&h), ["Open it"]);
    }

    #[test]
    fn one_click_below_a_step_ends_it_and_places_the_next() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::S)]);
        slow_click(&mut h, 20., 65.);
        h.frame(vec![Event::Text("First".into())]);
        // Just below the first one's explanation.
        slow_click(&mut h, 30., 85.);
        h.frame(vec![]);
        h.frame(vec![Event::Text("Second".into())]);
        assert_eq!(step_labels(&h), ["First", "Second"]);
    }

    #[test]
    fn steps_are_numbered_and_take_an_explanation() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::S)]);
        h.frame(click(20., 70.));
        assert_eq!(h.desk.editing_label(), Some(0));
        h.frame(vec![Event::Text("Open the menu".into())]);
        // Clear of the first explanation (a click on it would edit it).
        h.frame(click(20., 88.));
        let steps: Vec<_> = h
            .desk
            .annotations()
            .iter()
            .map(|a| (a.shape.clone(), a.label.clone()))
            .collect();
        assert!(matches!(
            steps[..],
            [
                (Drawn::Step { number: 1, .. }, ref first),
                (Drawn::Step { number: 2, .. }, _),
            ] if first == "Open the menu"
        ));
        assert_eq!(h.desk.editing_label(), Some(1), "the next one is open");
    }

    #[test]
    fn clicking_a_steps_explanation_keeps_editing_it() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::S)]);
        slow_click(&mut h, 20., 70.);
        h.frame(vec![Event::Text("Open the menu".into())]);
        h.frame(vec![]);
        let on_text = h.state.text_rect.unwrap().center();
        slow_click(&mut h, on_text.x, on_text.y);
        assert_eq!(h.desk.annotations().iter().count(), 1);
        assert_eq!(h.desk.editing_label(), Some(0));
    }

    #[test]
    fn the_width_popover_sets_the_width() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Width);
        h.frame(click(c.x, c.y));
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let layout = popover_layout(
            Popover::Width,
            8,
            &edit_bar(sel, screen(), &Toolbar::default()),
            screen(),
            false,
        );
        let item = layout.items[2].center();
        h.frame(click(item.x, item.y));
        assert_eq!(h.desk.style().width, WIDTHS[2]);
    }

    /// Opens `kind`'s popover for the usual selection, then its detailed
    /// editor, and returns the popover's layout with the editor open.
    fn open_editor(h: &mut Harness, kind: Popover) -> PopoverLayout {
        let c = bar_button(match kind {
            Popover::Color => BarButton::Color,
            Popover::Width => BarButton::Width,
        });
        h.frame(click(c.x, c.y));
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let bar = edit_bar(sel, screen(), &Toolbar::default());
        let b = popover_layout(kind, 8, &bar, screen(), false)
            .editor_button
            .center();
        h.frame(click(b.x, b.y));
        // Let the popover finish growing.
        let later = h.time + 1.0;
        h.frame_at(later, vec![]);
        popover_layout(kind, 8, &bar, screen(), true)
    }

    #[test]
    fn the_color_picker_makes_one_custom_color_and_leaves_the_palette_alone() {
        let mut h = Harness::new();
        select(&mut h);
        h.desk.set_color(PALETTE[3]);
        let layout = open_editor(&mut h, Popover::Color);
        assert_eq!(h.desk.custom().color, None);
        assert_eq!(h.desk.style().color, PALETTE[3], "opening changes nothing");
        let picker = crate::picker::color_layout(layout.editor.unwrap());
        // Top left of the square is white; dragging down to its bottom is
        // black, and the drawing color follows live.
        let (white, black) = (picker.square.left_top(), picker.square.left_bottom());
        h.frame(vec![
            moved(white.x, white.y),
            button(white.x, white.y, PointerButton::Primary, true),
        ]);
        assert_eq!(h.desk.custom().color, Some(Color32::WHITE));
        h.frame(vec![moved(black.x, black.y)]);
        assert_eq!(h.desk.style().color, Color32::BLACK);
        h.frame(vec![button(
            black.x,
            black.y,
            PointerButton::Primary,
            false,
        )]);
        assert_eq!(h.desk.custom().color, Some(Color32::BLACK));
        assert_eq!(h.desk.confirm(), Some(SELECTED), "the capture stays open");

        // A built-in color, then the custom one again from its button.
        let swatch = layout.items[1].center();
        h.frame(click(swatch.x, swatch.y));
        assert_eq!(h.desk.style().color, PALETTE[1]);
        assert!(h.state.popover.is_none(), "a swatch closes the popover");
        let c = bar_button(BarButton::Color);
        h.frame(click(c.x, c.y));
        let sel = Rect::from_min_max(pos2(10., 60.), pos2(50., 90.));
        let closed = popover_layout(
            Popover::Color,
            8,
            &edit_bar(sel, screen(), &Toolbar::default()),
            screen(),
            false,
        );
        let b = closed.editor_button.center();
        h.frame(click(b.x, b.y));
        assert_eq!(h.desk.style().color, Color32::BLACK);
    }

    #[test]
    fn colors_made_in_the_picker_are_kept_and_reused() {
        let mut h = Harness::new();
        select(&mut h);
        let layout = open_editor(&mut h, Popover::Color);
        let picker = crate::picker::color_layout(layout.editor.unwrap());
        assert_eq!(h.desk.custom().recent_colors().count(), 0);

        // A drag adds only where it ended.
        let (white, black) = (picker.square.left_top(), picker.square.left_bottom());
        h.frame(vec![
            moved(white.x, white.y),
            button(white.x, white.y, PointerButton::Primary, true),
        ]);
        h.frame(vec![moved(black.x, black.y)]);
        assert_eq!(h.desk.custom().recent_colors().count(), 0);
        h.frame(vec![button(
            black.x,
            black.y,
            PointerButton::Primary,
            false,
        )]);
        h.frame(click(white.x, white.y));
        let recent: Vec<_> = h.desk.custom().recent_colors().collect();
        assert_eq!(recent, [Color32::WHITE, Color32::BLACK]);

        // Clicking a recent color makes it the custom color.
        let black = picker.recent[1].center();
        h.frame(click(black.x, black.y));
        assert_eq!(h.desk.custom().color, Some(Color32::BLACK));
        assert_eq!(h.desk.style().color, Color32::BLACK);
        let recent: Vec<_> = h.desk.custom().recent_colors().collect();
        assert_eq!(recent, [Color32::BLACK, Color32::WHITE]);
        // An empty cell does nothing.
        let empty = picker.recent[5].center();
        h.frame(click(empty.x, empty.y));
        assert_eq!(h.desk.style().color, Color32::BLACK);
    }

    #[test]
    fn the_width_slider_makes_one_custom_width() {
        let mut h = Harness::new();
        select(&mut h);
        let layout = open_editor(&mut h, Popover::Width);
        let slider = crate::picker::width_layout(layout.editor.unwrap());
        let end = slider.track.right_center();
        h.frame(click(end.x, end.y));
        let max = crate::annotation::MAX_WIDTH;
        assert_eq!(h.desk.custom().width, Some(max));
        assert_eq!(h.desk.style().width, max);
    }

    #[test]
    fn the_editor_button_closes_the_editor_and_escape_closes_it_first() {
        let mut h = Harness::new();
        select(&mut h);
        let layout = open_editor(&mut h, Popover::Color);
        assert!(h.state.editor.is_some());
        let b = layout.editor_button.center();
        h.frame(click(b.x, b.y));
        assert!(h.state.editor.is_none() && h.state.popover.is_some());

        open_editor(&mut h, Popover::Width);
        assert_eq!(h.frame(vec![key(Key::Escape)]), None, "closes the editor");
        assert!(h.state.editor.is_none() && h.state.popover.is_some());
        assert_eq!(h.frame(vec![key(Key::Escape)]), None, "closes the popover");
        assert!(h.state.popover.is_none());
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn typing_in_the_hex_field_changes_the_color_without_shortcuts() {
        let mut h = Harness::new();
        select(&mut h);
        let layout = open_editor(&mut h, Popover::Color);
        let picker = crate::picker::color_layout(layout.editor.unwrap());
        let field = picker.field.center();
        h.frame(click(field.x, field.y));
        h.frame(vec![key(Key::E), Event::Text("e".into())]);
        assert_eq!(h.desk.tool(), Tool::Move);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
        h.frame(vec![key_with(Key::A, Modifiers::COMMAND)]);
        h.frame(vec![Event::Text("14b8a6".into())]);
        h.frame(vec![]);
        let teal = Color32::from_rgb(0x14, 0xb8, 0xa6);
        assert_eq!(h.desk.style().color, teal);
        assert_eq!(h.desk.custom().color, Some(teal));
        assert_eq!(h.desk.custom().recent_colors().next(), Some(teal));
    }

    #[test]
    fn escape_closes_an_open_popover_before_cancelling() {
        let mut h = Harness::new();
        select(&mut h);
        let c = bar_button(BarButton::Color);
        h.frame(click(c.x, c.y));
        assert_eq!(h.frame(vec![key(Key::Escape)]), None);
        assert_eq!(h.desk.confirm(), Some(SELECTED));
        assert_eq!(
            h.frame(vec![key(Key::Escape)]),
            Some(OverlayOutcome::Cancelled)
        );
    }

    fn last_shape(h: &Harness) -> Drawn {
        h.desk.annotations().iter().last().unwrap().shape.clone()
    }

    #[test]
    fn the_text_tool_types_in_place() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::T)]);
        h.frame(click(20., 70.));
        assert!(h.desk.is_editing_text());
        h.frame(vec![Event::Text("Oi".into())]);
        let Drawn::Text { pos, text, .. } = last_shape(&h) else {
            panic!("expected text");
        };
        assert_eq!((pos, text.as_str()), (pos2(40., 140.), "Oi"));
    }

    #[test]
    fn typing_letters_does_not_trigger_shortcuts() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::T)]);
        h.frame(click(20., 70.));
        h.frame(vec![key(Key::R), Event::Text("r".into()), key(Key::Num2)]);
        assert_eq!(h.desk.tool(), Tool::Text);
        assert_eq!(h.desk.mode(), CaptureMode::Area);
        assert_eq!(h.frame(vec![key(Key::Enter)]), None);
    }

    #[test]
    fn escape_finishes_the_text_then_cancels() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::T)]);
        h.frame(click(20., 70.));
        h.frame(vec![Event::Text("Oi".into())]);
        assert_eq!(h.frame(vec![key(Key::Escape)]), None);
        assert!(!h.desk.is_editing_text());
        assert_eq!(h.desk.annotations().iter().count(), 1);
        assert_eq!(
            h.frame(vec![key(Key::Escape)]),
            Some(OverlayOutcome::Cancelled)
        );
    }

    #[test]
    fn the_move_tool_drags_a_drawing() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::A)]);
        drag(&mut h, (20., 65.), (40., 65.));
        h.frame(vec![key(Key::V)]);
        h.frame(vec![moved(30., 65.)]);
        assert_eq!(h.desk.shape_under_pointer(), Some(0));
        drag(&mut h, (30., 65.), (30., 75.));
        assert_eq!(
            last_shape(&h),
            Drawn::Arrow(pos2(40., 150.), pos2(80., 150.))
        );
        assert_eq!(h.desk.confirm(), Some(SELECTED));
    }

    #[test]
    fn double_clicking_text_with_the_move_tool_edits_it() {
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::T)]);
        h.frame(click(20., 70.));
        h.frame(vec![Event::Text("Oi".into())]);
        h.frame(vec![key(Key::Escape)]);
        h.frame(vec![key(Key::V)]);
        assert!(!h.desk.is_editing_text());
        // Let earlier clicks age out, or egui counts this as a triple click.
        h.time += 1.0;
        h.frame(click(24., 76.));
        h.frame(click(24., 76.));
        assert!(h.desk.is_editing_text());
    }

    /// An arrow from local (20,65) towards (60,65), kept inside the
    /// selection: global (40,130)-(100,130). Then the move tool and a click
    /// that picks it.
    fn picked_arrow(h: &mut Harness) {
        select(h);
        h.frame(vec![key(Key::A)]);
        drag(h, (20., 65.), (60., 65.));
        h.frame(vec![key(Key::V)]);
        h.frame(click(30., 65.));
    }

    #[test]
    fn dragging_an_arrow_handle_moves_its_tip() {
        let mut h = Harness::new();
        picked_arrow(&mut h);
        assert_eq!(h.desk.handles().len(), 3);
        // The tip handle is at local (50,65); move it to (45,85).
        drag(&mut h, (50., 65.), (45., 85.));
        assert_eq!(
            last_shape(&h),
            Drawn::Arrow(pos2(40., 130.), pos2(90., 170.))
        );
    }

    #[test]
    fn double_clicking_an_arrow_types_its_label() {
        let mut h = Harness::new();
        picked_arrow(&mut h);
        h.time += 1.0;
        h.frame(click(30., 65.));
        h.frame(click(30., 65.));
        assert_eq!(h.desk.editing_label(), Some(0));
        h.frame(vec![Event::Text("aqui".into())]);
        h.frame(vec![key(Key::Escape)]);
        assert!(!h.desk.is_editing_text());
        assert_eq!(h.desk.annotations().iter().next().unwrap().label, "aqui");
    }

    #[test]
    fn shift_makes_a_square_while_dragging() {
        let shift = Modifiers::SHIFT;
        let mut h = Harness::new();
        select(&mut h);
        h.frame(vec![key(Key::R)]);
        h.frame(vec![
            moved(20., 65.),
            button(20., 65., PointerButton::Primary, true),
        ]);
        h.frame_with(shift, vec![moved(40., 70.)]);
        h.frame_with(shift, vec![button(40., 70., PointerButton::Primary, false)]);
        assert_eq!(
            last_shape(&h),
            Drawn::Rect(pos2(40., 130.), pos2(80., 170.))
        );
    }

    #[test]
    fn keyboard_shortcuts_finish_and_undo() {
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let mut h = Harness::new();
        select(&mut h);
        assert_eq!(
            h.frame(vec![egui::Event::Copy]),
            Some(OverlayOutcome::Finish(SELECTED, Action::Copy))
        );
        assert_eq!(
            h.frame_with(ctrl, vec![key_with(Key::S, ctrl)]),
            Some(OverlayOutcome::Finish(SELECTED, Action::Save))
        );
        assert_eq!(
            h.frame_with(ctrl_shift, vec![key_with(Key::S, ctrl_shift)]),
            Some(OverlayOutcome::Finish(SELECTED, Action::SaveAs))
        );
        h.frame(vec![key(Key::L)]);
        drag(&mut h, (20., 65.), (40., 85.));
        h.frame_with(ctrl, vec![key_with(Key::Z, ctrl)]);
        assert!(h.desk.annotations().is_empty());
        h.frame_with(ctrl, vec![key_with(Key::Y, ctrl)]);
        assert_eq!(h.desk.annotations().iter().count(), 1);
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
                x: -1200,
                y: 0,
                w: 1200,
                h: 800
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
    fn hints_match_mode_and_selection() {
        assert_eq!(
            hint(CaptureMode::Area, false, EnterAction::Copy),
            "Drag to select an area  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::Screen, false, EnterAction::Copy),
            "Click a screen to select it  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::AllScreens, false, EnterAction::Copy),
            "Click to select all screens  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::Area, true, EnterAction::Copy),
            "Enter to copy  ·  Esc to cancel  ·  Drag to select again"
        );
        assert_eq!(
            hint(CaptureMode::Screen, true, EnterAction::Save),
            "Enter to save  ·  Esc to cancel"
        );
        assert_eq!(
            hint(CaptureMode::Screen, true, EnterAction::CopyAndSave),
            "Enter to copy and save  ·  Esc to cancel"
        );
    }
}
