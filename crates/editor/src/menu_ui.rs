//! The tray menu, drawn in the capture overlay's style (dark glass, purple
//! accent, rounded pills) instead of the system's own menu. Layout, placement
//! and painting only; independent of windows and GPU so it can be tested
//! headless.

use egui::epaint::PathShape;
use egui::{
    Align2, Color32, CursorIcon, FontId, Id, Key, Painter, Pos2, Rect, Sense, Stroke, Vec2, pos2,
    vec2,
};
use std::f32::consts::{PI, TAU};

/// The panel: the overlay's glass tint as it looks over a dimmed desktop.
const PANEL: Color32 = Color32::from_rgb(22, 20, 28);
const HOVER: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);
const PRESSED: Color32 = Color32::from_rgba_premultiplied(139, 92, 246, 255);
const SEPARATOR: Color32 = Color32::from_rgba_premultiplied(23, 23, 23, 23);
const ACCENT_LIGHT: Color32 = Color32::from_rgb(167, 139, 250);
const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
const TEXT: Color32 = Color32::from_rgb(236, 233, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(200, 195, 215);
const TEXT_FAINT: Color32 = Color32::from_rgb(140, 134, 156);

/// Sizes, in points.
const WIDTH: f32 = 232.0;
const PADDING: f32 = 5.0;
const ITEM: f32 = 32.0;
const GAP: f32 = 2.0;
const SEPARATOR_SPACE: f32 = 9.0;
const ITEM_RADIUS: f32 = 8.0;
const ICON_LEFT: f32 = 12.0;
const TEXT_LEFT: f32 = 38.0;
/// How far the menu stays from the tray icon and the cursor, in pixels.
const ANCHOR_GAP: f32 = 8.0;

const HOVER_TIME: f32 = 0.12;

/// An entry of the tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    Take,
    /// Opens a capture to pick the area to record.
    Record,
    Settings,
    /// Only while Snipping Tool also takes PrintScreen.
    FixConflict,
    Quit,
}

impl MenuItem {
    pub fn label(self) -> &'static str {
        match self {
            Self::Take => "Take screenshot",
            Self::Record => "Record screen…",
            Self::Settings => "Settings…",
            Self::FixConflict => "Fix PrintScreen conflict…",
            Self::Quit => "Quit",
        }
    }

    /// The key shown at the right edge, if any.
    fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::Take => Some("PrtSc"),
            _ => None,
        }
    }
}

/// The entries, top to bottom; Quit comes after a separator.
pub fn items(show_fix: bool) -> Vec<MenuItem> {
    let mut items = vec![MenuItem::Take, MenuItem::Record, MenuItem::Settings];
    if show_fix {
        items.push(MenuItem::FixConflict);
    }
    items.push(MenuItem::Quit);
    items
}

/// Where everything is, in points from the window's top left.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuLayout {
    pub size: Vec2,
    pub items: Vec<(MenuItem, Rect)>,
    /// y of the line before Quit.
    pub separator: f32,
}

pub fn menu_layout(items: &[MenuItem]) -> MenuLayout {
    let mut y = PADDING;
    let mut separator = 0.0;
    let mut rects = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        if *item == MenuItem::Quit && i > 0 {
            separator = y - GAP + SEPARATOR_SPACE / 2.0;
            y += SEPARATOR_SPACE - GAP;
        }
        let rect = Rect::from_min_size(pos2(PADDING, y), vec2(WIDTH - 2.0 * PADDING, ITEM));
        rects.push((*item, rect));
        y += ITEM + GAP;
    }
    MenuLayout {
        size: vec2(WIDTH, y - GAP + PADDING),
        items: rects,
        separator,
    }
}

/// The menu's top left on the desktop, in physical pixels: above the tray
/// icon (`icon`) when the taskbar is at the bottom of `monitor`, below it
/// when at the top; starting at the cursor's x and flipped left of it near
/// the right edge; always on `monitor`.
pub fn menu_position(cursor: Pos2, icon: Rect, size: Vec2, monitor: Rect) -> Pos2 {
    let x = if cursor.x + size.x <= monitor.max.x {
        cursor.x
    } else {
        cursor.x - size.x
    };
    let y = if cursor.y >= monitor.center().y {
        cursor.y.min(icon.min.y) - ANCHOR_GAP - size.y
    } else {
        cursor.y.max(icon.max.y) + ANCHOR_GAP
    };
    pos2(
        x.clamp(monitor.min.x, (monitor.max.x - size.x).max(monitor.min.x)),
        y.clamp(monitor.min.y, (monitor.max.y - size.y).max(monitor.min.y)),
    )
}

/// What happened in the menu this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOutcome {
    Chose(MenuItem),
    /// Esc: close without doing anything.
    Close,
}

/// The highlighted entry (hovered, or picked with the arrow keys).
#[derive(Debug, Default)]
pub struct MenuState {
    selected: Option<usize>,
    /// Where the pointer last was, to tell a real move from a repaint.
    pointer: Option<Pos2>,
}

impl MenuState {
    /// Forgets the highlight, for the next time the menu opens.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Draws the menu filling the window and handles its clicks and keys.
pub fn menu_ui(
    ui: &mut egui::Ui,
    state: &mut MenuState,
    items: &[MenuItem],
) -> Option<MenuOutcome> {
    let layout = menu_layout(items);
    let painter = ui.painter().clone();
    painter.rect_filled(ui.ctx().content_rect(), 0.0, PANEL);

    let (escape, enter, up, down, pointer) = ui.input(|i| {
        (
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
            i.key_pressed(Key::ArrowUp),
            i.key_pressed(Key::ArrowDown),
            i.pointer.hover_pos(),
        )
    });
    if escape {
        return Some(MenuOutcome::Close);
    }
    let count = items.len();
    if count > 0 && (up || down) {
        state.selected = Some(match (state.selected, down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
        });
    }
    if pointer != state.pointer {
        state.pointer = pointer;
        if let Some(p) = pointer {
            state.selected = layout.items.iter().position(|(_, r)| r.contains(p));
        }
    }

    let mut outcome = enter
        .then(|| state.selected.and_then(|i| items.get(i)))
        .flatten()
        .map(|item| MenuOutcome::Chose(*item));
    for (i, (item, rect)) in layout.items.iter().enumerate() {
        let id = Id::unique(("tray-menu", i));
        let response = ui
            .interact(*rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            outcome = Some(MenuOutcome::Chose(*item));
        }
        let lit = ui
            .ctx()
            .animate_bool_with_time(id, state.selected == Some(i), HOVER_TIME);
        let down = response.is_pointer_button_down_on();
        paint_item(&painter, *item, *rect, lit, down);
    }
    if layout.separator > 0.0 {
        painter.hline(
            PADDING + 8.0..=WIDTH - PADDING - 8.0,
            layout.separator,
            Stroke::new(1.0, SEPARATOR),
        );
    }
    outcome
}

fn paint_item(painter: &Painter, item: MenuItem, rect: Rect, lit: f32, down: bool) {
    if down {
        painter.rect_filled(rect, ITEM_RADIUS, PRESSED.gamma_multiply(0.55));
    } else if lit > 0.0 {
        painter.rect_filled(rect, ITEM_RADIUS, HOVER.gamma_multiply(lit));
    }
    let ink = lerp_color(TEXT_MUTED, TEXT, lit.max(f32::from(u8::from(down))));
    let icon = pos2(rect.left() + ICON_LEFT + 7.0, rect.center().y);
    paint_icon(painter, item, icon, ink);
    painter.text(
        pos2(rect.left() + TEXT_LEFT, rect.center().y),
        Align2::LEFT_CENTER,
        item.label(),
        FontId::proportional(13.5),
        ink,
    );
    if let Some(key) = item.shortcut() {
        painter.text(
            pos2(rect.right() - 10.0, rect.center().y),
            Align2::RIGHT_CENTER,
            key,
            FontId::proportional(12.0),
            TEXT_FAINT,
        );
    }
}

/// A 14-point line icon centered on `c`.
fn paint_icon(painter: &Painter, item: MenuItem, c: Pos2, ink: Color32) {
    let stroke = Stroke::new(1.6, ink);
    match item {
        // A record button: a red dot in a ring.
        MenuItem::Record => {
            painter.circle_stroke(c, 6.5, stroke);
            painter.circle_filled(c, 3.5, Color32::from_rgb(239, 68, 68));
        }
        // The selection's corner marks.
        MenuItem::Take => {
            let (h, arm) = (6.5, 4.0);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = c + vec2(sx * h, sy * h);
                painter.line(
                    vec![
                        corner - vec2(0.0, sy * arm),
                        corner,
                        corner - vec2(sx * arm, 0.0),
                    ],
                    stroke,
                );
            }
            painter.circle_filled(c, 1.8, ACCENT_LIGHT);
        }
        // A gear: a ring with eight teeth and a hub.
        MenuItem::Settings => {
            painter.circle_stroke(c, 4.6, stroke);
            painter.circle_stroke(c, 1.7, stroke);
            for i in 0..8 {
                let a = i as f32 * TAU / 8.0;
                let dir = vec2(a.cos(), a.sin());
                painter.line_segment([c + dir * 5.0, c + dir * 7.2], Stroke::new(2.4, ink));
            }
        }
        // A warning sign.
        MenuItem::FixConflict => {
            let points = vec![c + vec2(0.0, -6.5), c + vec2(7.0, 6.0), c + vec2(-7.0, 6.0)];
            painter.add(PathShape::closed_line(points, Stroke::new(1.6, WARNING)));
            painter.line_segment(
                [c + vec2(0.0, -2.0), c + vec2(0.0, 1.8)],
                Stroke::new(1.6, WARNING),
            );
            painter.circle_filled(c + vec2(0.0, 3.9), 0.9, WARNING);
        }
        // The power symbol.
        MenuItem::Quit => {
            let r = 6.0;
            let (from, to) = (-PI / 2.0 + 0.7, 3.0 * PI / 2.0 - 0.7);
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let a = from + (to - from) * i as f32 / 24.0;
                    c + vec2(a.cos(), a.sin()) * r
                })
                .collect();
            painter.line(points, stroke);
            painter.line_segment([c + vec2(0.0, -7.5), c + vec2(0.0, -1.0)], stroke);
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| egui::lerp(f32::from(x)..=f32::from(y), t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    #[test]
    fn the_fix_entry_shows_only_with_a_conflict() {
        assert_eq!(
            items(false),
            [
                MenuItem::Take,
                MenuItem::Record,
                MenuItem::Settings,
                MenuItem::Quit
            ]
        );
        assert_eq!(
            items(true),
            [
                MenuItem::Take,
                MenuItem::Record,
                MenuItem::Settings,
                MenuItem::FixConflict,
                MenuItem::Quit
            ]
        );
    }

    #[test]
    fn quit_sits_below_a_separator() {
        let layout = menu_layout(&items(false));
        let (_, settings) = layout.items[2];
        let (_, quit) = layout.items[3];
        assert!(settings.bottom() < layout.separator && layout.separator < quit.top());
        assert_eq!(layout.size.y, quit.bottom() + PADDING);
        assert!(menu_layout(&items(true)).size.y > layout.size.y);
    }

    fn monitor() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))
    }

    #[test]
    fn it_opens_above_a_bottom_taskbar_and_below_a_top_one() {
        let size = vec2(232.0, 120.0);
        let icon = Rect::from_min_size(pos2(1700.0, 1048.0), vec2(24.0, 24.0));
        let p = menu_position(pos2(1710.0, 1060.0), icon, size, monitor());
        assert_eq!(p, pos2(1710.0 - 232.0, 1048.0 - ANCHOR_GAP - 120.0));

        let icon = Rect::from_min_size(pos2(300.0, 4.0), vec2(24.0, 24.0));
        let p = menu_position(pos2(310.0, 14.0), icon, size, monitor());
        assert_eq!(p, pos2(310.0, 28.0 + ANCHOR_GAP));
    }

    #[test]
    fn it_stays_on_its_monitor() {
        let size = vec2(232.0, 120.0);
        let second = Rect::from_min_size(pos2(1920.0, 0.0), vec2(1280.0, 720.0));
        let icon = Rect::from_min_size(pos2(1925.0, 700.0), vec2(16.0, 16.0));
        let p = menu_position(pos2(1921.0, 719.0), icon, size, second);
        assert!(second.contains_rect(Rect::from_min_size(p, size)), "{p:?}");
    }

    struct Harness {
        ctx: egui::Context,
        state: MenuState,
        items: Vec<MenuItem>,
        time: f64,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                state: MenuState::default(),
                items: items(true),
                time: 1.0,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Option<MenuOutcome> {
            self.time += 0.5;
            let size = menu_layout(&self.items).size;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut outcome = None;
            self.ctx
                .run_ui(input, |ui| {
                    outcome = menu_ui(ui, &mut self.state, &self.items);
                })
                .drop_without_applying_deltas();
            outcome
        }

        fn click(&mut self, at: Pos2) -> Option<MenuOutcome> {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)])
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

    #[test]
    fn clicking_an_entry_chooses_it() {
        let mut h = Harness::new();
        let layout = menu_layout(&h.items);
        for (item, rect) in layout.items {
            assert_eq!(h.click(rect.center()), Some(MenuOutcome::Chose(item)));
        }
    }

    #[test]
    fn arrow_keys_and_enter_choose_and_escape_closes() {
        let mut h = Harness::new();
        assert_eq!(h.frame(vec![key(Key::ArrowDown)]), None);
        assert_eq!(h.frame(vec![key(Key::ArrowDown)]), None);
        assert_eq!(h.frame(vec![key(Key::ArrowDown)]), None);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(MenuOutcome::Chose(MenuItem::Settings))
        );
        assert_eq!(h.frame(vec![key(Key::ArrowUp)]), None);
        assert_eq!(
            h.frame(vec![key(Key::Enter)]),
            Some(MenuOutcome::Chose(MenuItem::Record))
        );
        assert_eq!(h.frame(vec![key(Key::Escape)]), Some(MenuOutcome::Close));
    }
}
