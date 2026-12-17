//! The editing bar shown with a finished selection: tools, color and width,
//! undo/redo, and the cancel / save / copy actions; plus its color and width
//! popovers. Layout is pure geometry so it can be tested.

pub use crate::annotation::Tool;
use egui::{Pos2, Rect, pos2, vec2};

/// Button size, in points.
pub const BUTTON: f32 = 32.0;
const GAP: f32 = 4.0;
const SEPARATOR: f32 = 14.0;
const PADDING: f32 = 5.0;
const MARGIN: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarButton {
    Tool(Tool),
    Color,
    Width,
    Undo,
    Redo,
    Cancel,
    Save,
    Copy,
}

const GROUPS: [&[BarButton]; 5] = [
    &[BarButton::Tool(Tool::Move)],
    &[
        BarButton::Tool(Tool::Rect),
        BarButton::Tool(Tool::Ellipse),
        BarButton::Tool(Tool::Line),
        BarButton::Tool(Tool::Arrow),
        BarButton::Tool(Tool::Pen),
        BarButton::Tool(Tool::Text),
    ],
    &[BarButton::Color, BarButton::Width],
    &[BarButton::Undo, BarButton::Redo],
    &[BarButton::Cancel, BarButton::Save, BarButton::Copy],
];

/// The bar's panel and every button's rectangle, in window points.
#[derive(Debug, Clone, PartialEq)]
pub struct EditBar {
    pub panel: Rect,
    pub buttons: Vec<(BarButton, Rect)>,
    /// x positions of the thin lines between groups.
    pub separators: Vec<f32>,
}

impl EditBar {
    pub fn hit(&self, p: Pos2) -> Option<BarButton> {
        self.buttons
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(b, _)| *b)
    }

    pub fn rect(&self, button: BarButton) -> Option<Rect> {
        self.buttons
            .iter()
            .find(|(b, _)| *b == button)
            .map(|(_, r)| *r)
    }
}

/// Lays the bar out right-aligned below the selection `sel`; above it when
/// there is no room below; inside its bottom edge when neither fits. Always
/// kept on `screen`.
pub fn edit_bar(sel: Rect, screen: Rect) -> EditBar {
    let count: usize = GROUPS.iter().map(|g| g.len()).sum();
    let gaps: usize = GROUPS.iter().map(|g| g.len() - 1).sum();
    let width = count as f32 * BUTTON
        + gaps as f32 * GAP
        + (GROUPS.len() - 1) as f32 * SEPARATOR
        + 2.0 * PADDING;
    let height = BUTTON + 2.0 * PADDING;

    let top = if sel.max.y + MARGIN + height <= screen.max.y {
        sel.max.y + MARGIN
    } else if sel.min.y - MARGIN - height >= screen.min.y {
        sel.min.y - MARGIN - height
    } else {
        sel.max.y - MARGIN - height
    };
    let top = top.clamp(screen.min.y, (screen.max.y - height).max(screen.min.y));
    let right = sel
        .max
        .x
        .clamp(screen.min.x + width, screen.max.x.max(screen.min.x + width));
    let panel = Rect::from_min_size(pos2(right - width, top), vec2(width, height));

    let mut buttons = Vec::with_capacity(count);
    let mut separators = Vec::with_capacity(GROUPS.len() - 1);
    let mut x = panel.min.x + PADDING;
    for (g, group) in GROUPS.iter().enumerate() {
        if g > 0 {
            separators.push(x - GAP + SEPARATOR / 2.0);
            x += SEPARATOR - GAP;
        }
        for button in *group {
            buttons.push((
                *button,
                Rect::from_min_size(pos2(x, top + PADDING), vec2(BUTTON, BUTTON)),
            ));
            x += BUTTON + GAP;
        }
    }
    EditBar {
        panel,
        buttons,
        separators,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Popover {
    Color,
    Width,
}

/// A popover's panel, its items (swatches or widths), and the button that
/// opens the detailed editor (color picker or width slider) inside it, in
/// window points.
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLayout {
    pub panel: Rect,
    pub items: Vec<Rect>,
    /// The editor button, after the items.
    pub editor_button: Rect,
    /// x of the thin line between the items and the editor button.
    pub divider: f32,
    /// Where the editor goes, when open: on the side of the items away from
    /// the bar.
    pub editor: Option<Rect>,
}

/// Places a popover centered on its button, below the bar when it fits,
/// else above; kept on screen. The color popover holds `colors` swatches.
/// With `editor_open` it is taller and holds the detailed editor too.
pub fn popover_layout(
    kind: Popover,
    colors: usize,
    bar: &EditBar,
    screen: Rect,
    editor_open: bool,
) -> PopoverLayout {
    const PAD: f32 = 8.0;
    const GAP: f32 = 6.0;
    const DIVIDER: f32 = 14.0;
    const EDITOR_GAP: f32 = 12.0;
    // The color picker needs some room, however few the colors.
    const COLOR_EDITOR_WIDTH: f32 = 220.0;
    let (count, item, button, editor_height) = match kind {
        Popover::Color => (
            colors.max(1),
            vec2(26.0, 26.0),
            vec2(26.0, 26.0),
            crate::picker::COLOR_HEIGHT,
        ),
        Popover::Width => (
            3,
            vec2(40.0, 30.0),
            vec2(30.0, 30.0),
            crate::picker::WIDTH_HEIGHT,
        ),
    };
    let row_width = count as f32 * item.x + (count - 1) as f32 * GAP + DIVIDER + button.x;
    let inner_width = match kind {
        Popover::Color => row_width.max(COLOR_EDITOR_WIDTH),
        Popover::Width => row_width,
    };
    let row_height = item.y;
    let extra = if editor_open {
        EDITOR_GAP + editor_height
    } else {
        0.0
    };
    let size = vec2(inner_width + 2.0 * PAD, row_height + extra + 2.0 * PAD);
    let anchor = match kind {
        Popover::Color => bar.rect(BarButton::Color),
        Popover::Width => bar.rect(BarButton::Width),
    }
    .unwrap_or(bar.panel);
    let left = (anchor.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    // Which side of the bar is chosen for the popover with its editor open,
    // so opening and closing the editor never moves the items.
    let full_height = row_height + EDITOR_GAP + editor_height + 2.0 * PAD;
    let below = bar.panel.max.y + 8.0 + full_height <= screen.max.y;
    let top = if below {
        bar.panel.max.y + 8.0
    } else {
        (bar.panel.min.y - 8.0 - size.y).max(screen.min.y)
    };
    let panel = Rect::from_min_size(pos2(left, top), size);
    // The items stay next to the bar; the editor opens on the far side.
    let row_top = if below {
        panel.min.y + PAD
    } else {
        panel.max.y - PAD - row_height
    };
    // The row is centered when the panel is wider than it.
    let row_left = panel.min.x + PAD + (inner_width - row_width) / 2.0;
    let items = (0..count)
        .map(|i| {
            let x = row_left + i as f32 * (item.x + GAP);
            Rect::from_min_size(pos2(x, row_top), item)
        })
        .collect();
    let divider = row_left + count as f32 * item.x + (count - 1) as f32 * GAP + DIVIDER / 2.0;
    let editor_button = Rect::from_min_size(
        pos2(
            row_left + row_width - button.x,
            row_top + (row_height - button.y) / 2.0,
        ),
        button,
    );
    let editor = editor_open.then(|| {
        let top = if below {
            row_top + row_height + EDITOR_GAP
        } else {
            panel.min.y + PAD
        };
        Rect::from_min_size(
            pos2(panel.min.x + PAD, top),
            vec2(inner_width, editor_height),
        )
    });
    PopoverLayout {
        panel,
        items,
        editor_button,
        divider,
        editor,
    }
}

/// The hover label for a button, with its shortcut.
pub fn tooltip(button: BarButton) -> &'static str {
    match button {
        BarButton::Tool(Tool::Move) => "Move  V  (drawings or the selection)",
        BarButton::Tool(Tool::Rect) => "Rectangle  R  (Shift: square)",
        BarButton::Tool(Tool::Ellipse) => "Ellipse  E  (Shift: circle)",
        BarButton::Tool(Tool::Line) => "Line  L  (Shift: straight)",
        BarButton::Tool(Tool::Arrow) => "Arrow  A  (Shift: straight)",
        BarButton::Tool(Tool::Pen) => "Pen  P",
        BarButton::Tool(Tool::Text) => "Text  T",
        BarButton::Color => "Color",
        BarButton::Width => "Width",
        BarButton::Undo => "Undo  Ctrl+Z",
        BarButton::Redo => "Redo  Ctrl+Y",
        BarButton::Cancel => "Cancel  Esc",
        BarButton::Save => "Save  Ctrl+S",
        BarButton::Copy => "Copy  Enter",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(1920., 1080.))
    }

    #[test]
    fn the_bar_has_every_button_in_order() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
        );
        let order: Vec<_> = bar.buttons.iter().map(|(b, _)| *b).collect();
        assert_eq!(
            order,
            vec![
                BarButton::Tool(Tool::Move),
                BarButton::Tool(Tool::Rect),
                BarButton::Tool(Tool::Ellipse),
                BarButton::Tool(Tool::Line),
                BarButton::Tool(Tool::Arrow),
                BarButton::Tool(Tool::Pen),
                BarButton::Tool(Tool::Text),
                BarButton::Color,
                BarButton::Width,
                BarButton::Undo,
                BarButton::Redo,
                BarButton::Cancel,
                BarButton::Save,
                BarButton::Copy,
            ]
        );
        for pair in bar.buttons.windows(2) {
            assert!(pair[0].1.max.x <= pair[1].1.min.x);
        }
    }

    #[test]
    fn the_bar_sits_below_the_selection_right_aligned() {
        let sel = Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.));
        let bar = edit_bar(sel, screen());
        assert!(bar.panel.min.y > sel.max.y);
        assert!((bar.panel.max.x - sel.max.x).abs() < 0.01);
    }

    #[test]
    fn the_bar_goes_above_when_there_is_no_room_below() {
        let sel = Rect::from_min_max(pos2(400., 600.), pos2(1400., 1070.));
        let bar = edit_bar(sel, screen());
        assert!(bar.panel.max.y < sel.min.y);
    }

    #[test]
    fn the_bar_always_stays_on_screen() {
        for sel in [
            screen(),
            Rect::from_min_max(pos2(0., 0.), pos2(30., 30.)),
            Rect::from_min_max(pos2(1890., 1050.), pos2(1920., 1080.)),
        ] {
            let bar = edit_bar(sel, screen());
            assert!(
                screen().contains_rect(bar.panel),
                "{sel:?} -> {:?}",
                bar.panel
            );
        }
    }

    #[test]
    fn hits_find_the_button_under_the_pointer() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
        );
        let copy = bar.rect(BarButton::Copy).unwrap();
        assert_eq!(bar.hit(copy.center()), Some(BarButton::Copy));
        assert_eq!(bar.hit(pos2(0., 0.)), None);
    }

    #[test]
    fn popovers_open_next_to_their_button_on_screen() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
        );
        let colors = popover_layout(Popover::Color, 8, &bar, screen(), false);
        assert_eq!(colors.items.len(), 8);
        assert!(screen().contains_rect(colors.panel));
        assert!(!colors.panel.intersects(bar.panel));
        assert_eq!(colors.editor, None);
        let widths = popover_layout(Popover::Width, 8, &bar, screen(), false);
        assert_eq!(widths.items.len(), 3);
        for item in widths.items.iter().chain([&widths.editor_button]) {
            assert!(widths.panel.contains_rect(*item));
        }
        assert!(widths.items[2].right() < widths.divider);
        assert!(widths.divider < widths.editor_button.left());
    }

    #[test]
    fn the_color_popover_fits_any_number_of_colors() {
        let bar = edit_bar(
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 700.)),
            screen(),
        );
        let few = popover_layout(Popover::Color, 2, &bar, screen(), true);
        assert_eq!(few.items.len(), 2);
        // Room for the picker; the row centered in it.
        let editor = few.editor.unwrap();
        assert!(editor.width() >= 220.0);
        let row = few.items[0].union(few.editor_button);
        assert!((row.center().x - editor.center().x).abs() < 0.01);
        let many = popover_layout(Popover::Color, 24, &bar, screen(), false);
        assert_eq!(many.items.len(), 24);
        assert!(screen().contains_rect(many.panel));
        assert!(many.items[23].right() < many.editor_button.left());
    }

    #[test]
    fn the_editor_opens_away_from_the_bar_and_keeps_the_items_in_place() {
        for sel in [
            // Room below: the popover hangs below the bar.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 500.)),
            // No room below: it sits above the bar.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 1040.)),
            // Room below only while the editor is closed: above too.
            Rect::from_min_max(pos2(400., 200.), pos2(1400., 800.)),
        ] {
            let bar = edit_bar(sel, screen());
            for kind in [Popover::Color, Popover::Width] {
                let closed = popover_layout(kind, 8, &bar, screen(), false);
                let open = popover_layout(kind, 8, &bar, screen(), true);
                assert_eq!(open.items, closed.items, "{kind:?} {sel:?}");
                let editor = open.editor.unwrap();
                assert!(open.panel.contains_rect(editor));
                assert!(!open.panel.intersects(bar.panel));
                let away = if open.panel.top() > bar.panel.bottom() {
                    editor.top() > open.items[0].bottom()
                } else {
                    editor.bottom() < open.items[0].top()
                };
                assert!(away, "{kind:?} {sel:?}");
            }
        }
    }

    #[test]
    fn tooltips_name_the_shortcut() {
        assert_eq!(
            tooltip(BarButton::Tool(Tool::Rect)),
            "Rectangle  R  (Shift: square)"
        );
        assert_eq!(tooltip(BarButton::Copy), "Copy  Enter");
        assert_eq!(
            tooltip(BarButton::Tool(Tool::Ellipse)),
            "Ellipse  E  (Shift: circle)"
        );
        assert_eq!(tooltip(BarButton::Tool(Tool::Text)), "Text  T");
        assert_eq!(tooltip(BarButton::Save), "Save  Ctrl+S");
    }
}
