//! The overlay's UI for one frame: frozen capture, dimming, the capture-mode
//! bar, the selection, hints, and the confirm/cancel toolbar. Independent of
//! windows and GPU so it can be tested headless.

use crate::geometry::{PxRect, points_to_image_px, selection_rect};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Key, PointerButton, Pos2, Rect, Stroke,
    StrokeKind, TextureHandle, pos2, vec2,
};

const DIM: Color32 = Color32::from_black_alpha(120);
const BORDER: Stroke = Stroke {
    width: 1.0,
    color: Color32::WHITE,
};
const SCREEN_BORDER: Stroke = Stroke {
    width: 2.0,
    color: Color32::from_rgb(45, 127, 249),
};
const PANEL: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 230);
const PANEL_HOVER: Color32 = Color32::from_rgba_premultiplied(60, 60, 60, 240);
const ACTIVE: Color32 = Color32::from_rgb(45, 127, 249);
const CONFIRM: Color32 = Color32::from_rgb(80, 200, 120);
const CANCEL: Color32 = Color32::from_rgb(235, 90, 90);
const BUTTON: f32 = 32.0;
const GAP: f32 = 6.0;
const MARGIN: f32 = 8.0;
const MODE_BAR_TOP: f32 = 16.0;
const MODE_BUTTON_WIDTH: f32 = 104.0;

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
    /// Copy this rectangle of this monitor's capture.
    Selected(PxRect),
    /// Copy every monitor in one image.
    SelectedAll,
    Cancelled,
    /// The user picked another mode; applies to every overlay.
    ModeChanged(CaptureMode),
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

/// The selection in progress, in window points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionState {
    drag_start: Option<Pos2>,
    drag_now: Option<Pos2>,
    /// The finished selection waiting for confirm.
    selected: Option<Selection>,
    /// The button the current press started on.
    pressed: Option<Pressed>,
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

    fn outcome(&self) -> Option<OverlayOutcome> {
        match self.selected? {
            Selection::Region(_, px) => Some(OverlayOutcome::Selected(px)),
            Selection::All => Some(OverlayOutcome::SelectedAll),
        }
    }
}

/// Draws one overlay frame and reports what the user did.
///
/// The window shows the top-left `view_px` pixels of the `image_size` capture
/// at 1:1 (the window may be slightly smaller than the monitor).
///
/// - Area: left drag selects; a stray click keeps the previous selection.
/// - Screen: a click selects this whole monitor.
/// - All screens: a click selects every monitor.
///
/// A selection waits for confirm: the ✓ button or Enter returns `Selected` /
/// `SelectedAll`; ✕, Esc or right click returns `Cancelled`. The mode bar or
/// keys 1/2/3 return `ModeChanged`.
pub fn overlay_ui(
    ui: &mut egui::Ui,
    state: &mut SelectionState,
    background: &TextureHandle,
    image_size: [u32; 2],
    view_px: [u32; 2],
    mode: CaptureMode,
) -> Option<OverlayOutcome> {
    let screen = ui.ctx().content_rect();
    let input = ui.ctx().input(|i| Input {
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
    });

    if let Some(outcome) = handle_input(state, &input, screen, image_size, view_px, mode) {
        return Some(outcome);
    }

    paint(
        ui, state, &input, screen, background, image_size, view_px, mode,
    );
    None
}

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

/// Points → capture pixels through the 1:1 view.
fn to_px(p: Pos2, screen: Rect, view_px: [u32; 2]) -> [f32; 2] {
    points_to_image_px((p - screen.min).to_pos2(), screen.size(), view_px)
}

fn toolbar_for(state: &SelectionState, screen: Rect) -> Option<Toolbar> {
    if state.drag_start.is_some() {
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
    image_size: [u32; 2],
    view_px: [u32; 2],
    mode: CaptureMode,
) -> Option<OverlayOutcome> {
    if input.escape || input.right_click {
        *state = SelectionState::default();
        return Some(OverlayOutcome::Cancelled);
    }
    if let Some(new_mode) = input.mode_key {
        *state = SelectionState::default();
        return Some(OverlayOutcome::ModeChanged(new_mode));
    }
    if input.enter
        && let Some(outcome) = state.outcome()
    {
        *state = SelectionState::default();
        return Some(outcome);
    }

    let bar = toolbar_for(state, screen);
    if input.pressed
        && let Some(p) = input.pos
    {
        state.pressed = mode_bar_hit(screen, p)
            .map(Pressed::Mode)
            .or_else(|| bar.and_then(|b| b.hit(p)).map(Pressed::Toolbar));
        if state.pressed.is_none() {
            state.drag_start = Some(p);
            state.drag_now = Some(p);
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
                *state = SelectionState::default();
                return Some(OverlayOutcome::ModeChanged(m));
            }
        }
        Some(Pressed::Toolbar(button)) => {
            if bar.zip(input.pos).and_then(|(b, p)| b.hit(p)) == Some(button) {
                let outcome = match button {
                    ToolbarButton::Confirm => state.outcome(),
                    ToolbarButton::Cancel => Some(OverlayOutcome::Cancelled),
                };
                *state = SelectionState::default();
                return outcome;
            }
        }
        None => match mode {
            CaptureMode::Area => {
                if let (Some(a), Some(b)) = (start, end)
                    && let Some(px) = selection_rect(
                        to_px(a, screen, view_px),
                        to_px(b, screen, view_px),
                        image_size,
                    )
                {
                    state.selected = Some(Selection::Region(Rect::from_two_pos(a, b), px));
                }
            }
            CaptureMode::Screen if start.is_some() => {
                let full = PxRect {
                    x: 0,
                    y: 0,
                    w: image_size[0],
                    h: image_size[1],
                };
                state.selected = Some(Selection::Region(screen, full));
            }
            CaptureMode::AllScreens if start.is_some() => state.selected = Some(Selection::All),
            _ => {}
        },
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn paint(
    ui: &egui::Ui,
    state: &SelectionState,
    input: &Input,
    screen: Rect,
    background: &TextureHandle,
    image_size: [u32; 2],
    view_px: [u32; 2],
    mode: CaptureMode,
) {
    let painter = ui.painter();
    let uv = Rect::from_min_max(
        pos2(0.0, 0.0),
        pos2(
            view_px[0] as f32 / image_size[0] as f32,
            view_px[1] as f32 / image_size[1] as f32,
        ),
    );
    painter.image(background.id(), screen, uv, Color32::WHITE);

    let dragging = state.drag_start.is_some() && state.pressed.is_none();
    match mode {
        CaptureMode::Area => {
            // While dragging show the drag; otherwise the selection waiting for confirm.
            let shown = match (state.drag_start, state.drag_now) {
                (Some(a), Some(b)) if dragging => Some((
                    Rect::from_two_pos(a, b),
                    selection_rect(
                        to_px(a, screen, view_px),
                        to_px(b, screen, view_px),
                        image_size,
                    ),
                )),
                _ => match state.selected {
                    Some(Selection::Region(rect, px)) => Some((rect, Some(px))),
                    _ => None,
                },
            };
            paint_region(painter, screen, shown);
        }
        CaptureMode::Screen => {
            let highlighted = state.selected.is_some() || input.hover.is_some();
            paint_whole_screen(painter, screen, highlighted);
        }
        CaptureMode::AllScreens => paint_whole_screen(painter, screen, true),
    }

    let bar = toolbar_for(state, screen);
    let hovered_tool = bar.zip(input.hover).and_then(|(b, p)| b.hit(p));
    let hovered_mode = input.hover.and_then(|p| mode_bar_hit(screen, p));
    ui.ctx()
        .set_cursor_icon(if hovered_tool.is_some() || hovered_mode.is_some() {
            CursorIcon::PointingHand
        } else if mode == CaptureMode::Area {
            CursorIcon::Crosshair
        } else {
            CursorIcon::Default
        });

    paint_mode_bar(painter, screen, mode, hovered_mode);
    if let Some(bar) = bar {
        paint_toolbar(painter, bar, hovered_tool);
    }
    if !dragging {
        paint_hint(painter, screen, hint(mode, state.has_selection()));
    }
}

fn paint_region(painter: &egui::Painter, screen: Rect, selection: Option<(Rect, Option<PxRect>)>) {
    let Some((sel, px)) = selection else {
        painter.rect_filled(screen, 0.0, DIM);
        return;
    };
    // Dim everything around the selection with four bands.
    let bands = [
        Rect::from_min_max(screen.min, pos2(screen.max.x, sel.min.y)),
        Rect::from_min_max(pos2(screen.min.x, sel.max.y), screen.max),
        Rect::from_min_max(pos2(screen.min.x, sel.min.y), pos2(sel.min.x, sel.max.y)),
        Rect::from_min_max(pos2(sel.max.x, sel.min.y), pos2(screen.max.x, sel.max.y)),
    ];
    for band in bands {
        painter.rect_filled(band, 0.0, DIM);
    }
    painter.rect_stroke(sel, 0.0, BORDER, StrokeKind::Outside);

    if let Some(px) = px {
        let label = format!("{} × {}", px.w, px.h);
        // Above the selection, or inside it when there is no room on top.
        let (anchor, at) = if sel.min.y - screen.min.y > 20.0 {
            (Align2::LEFT_BOTTOM, sel.left_top() + vec2(0.0, -4.0))
        } else {
            (Align2::LEFT_TOP, sel.left_top() + vec2(4.0, 4.0))
        };
        painter.text(
            at,
            anchor,
            label,
            FontId::proportional(13.0),
            Color32::WHITE,
        );
    }
}

fn paint_whole_screen(painter: &egui::Painter, screen: Rect, highlighted: bool) {
    if highlighted {
        painter.rect_stroke(screen, 0.0, SCREEN_BORDER, StrokeKind::Inside);
    } else {
        painter.rect_filled(screen, 0.0, DIM);
    }
}

fn paint_mode_bar(
    painter: &egui::Painter,
    screen: Rect,
    current: CaptureMode,
    hovered: Option<CaptureMode>,
) {
    let buttons = mode_bar(screen);
    let whole = buttons[0].1.union(buttons[2].1).expand(3.0);
    painter.rect_filled(whole, CornerRadius::same(9), PANEL);
    for (mode, rect) in buttons {
        let fill = if mode == current {
            ACTIVE
        } else if hovered == Some(mode) {
            PANEL_HOVER
        } else {
            Color32::TRANSPARENT
        };
        painter.rect_filled(rect, CornerRadius::same(6), fill);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            mode.label(),
            FontId::proportional(14.0),
            Color32::WHITE,
        );
    }
}

fn paint_toolbar(painter: &egui::Painter, bar: Toolbar, hovered: Option<ToolbarButton>) {
    for (rect, button) in [
        (bar.cancel, ToolbarButton::Cancel),
        (bar.confirm, ToolbarButton::Confirm),
    ] {
        let fill = if hovered == Some(button) {
            PANEL_HOVER
        } else {
            PANEL
        };
        painter.rect_filled(rect, CornerRadius::same(6), fill);
        let c = rect.center();
        let r = BUTTON * 0.22;
        match button {
            ToolbarButton::Cancel => {
                let stroke = Stroke::new(2.5, CANCEL);
                painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
                painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], stroke);
            }
            ToolbarButton::Confirm => {
                let stroke = Stroke::new(2.5, CONFIRM);
                let corner = c + vec2(-r * 0.25, r * 0.75);
                painter.line_segment([c + vec2(-r, 0.0), corner], stroke);
                painter.line_segment([corner, c + vec2(r, -r * 0.8)], stroke);
            }
        }
    }
}

/// A small pill under the mode bar explaining what to do next.
fn paint_hint(painter: &egui::Painter, screen: Rect, text: &str) {
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(14.0), Color32::WHITE);
    let top = screen.min.y + MODE_BAR_TOP + BUTTON + 12.0;
    let size = galley.size() + vec2(24.0, 12.0);
    let pill = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, top), size);
    painter.rect_filled(pill, CornerRadius::same(255), PANEL);
    painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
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
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<OverlayOutcome> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), self.screen)),
                events,
                ..Default::default()
            };
            let mut outcome = None;
            self.ctx
                .run_ui(input, |ui| {
                    outcome = overlay_ui(
                        ui,
                        &mut self.state,
                        &self.texture,
                        IMAGE,
                        self.view,
                        self.mode,
                    );
                })
                .drop_without_applying_deltas();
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
