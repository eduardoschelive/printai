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

/// A popover's panel and its items (swatches or widths), in window points.
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverLayout {
    pub panel: Rect,
    pub items: Vec<Rect>,
}

/// Places a popover centered on its button, below the bar when it fits,
/// else above; kept on screen.
pub fn popover_layout(kind: Popover, bar: &EditBar, screen: Rect) -> PopoverLayout {
    let (count, item, gap, pad) = match kind {
        Popover::Color => (8, vec2(26.0, 26.0), 6.0, 8.0),
        Popover::Width => (3, vec2(40.0, 30.0), 6.0, 8.0),
    };
    let size = vec2(
        count as f32 * item.x + (count - 1) as f32 * gap + 2.0 * pad,
        item.y + 2.0 * pad,
    );
    let anchor = match kind {
        Popover::Color => bar.rect(BarButton::Color),
        Popover::Width => bar.rect(BarButton::Width),
    }
    .unwrap_or(bar.panel);
    let left = (anchor.center().x - size.x / 2.0)
        .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    let top = if bar.panel.max.y + 8.0 + size.y <= screen.max.y {
        bar.panel.max.y + 8.0
    } else {
        (bar.panel.min.y - 8.0 - size.y).max(screen.min.y)
    };
    let panel = Rect::from_min_size(pos2(left, top), size);
    let items = (0..count)
        .map(|i| {
            let x = panel.min.x + pad + i as f32 * (item.x + gap);
            Rect::from_min_size(pos2(x, panel.min.y + pad), item)
        })
        .collect();
    PopoverLayout { panel, items }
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
        let colors = popover_layout(Popover::Color, &bar, screen());
        assert_eq!(colors.items.len(), 8);
        assert!(screen().contains_rect(colors.panel));
        assert!(!colors.panel.intersects(bar.panel));
        let widths = popover_layout(Popover::Width, &bar, screen());
        assert_eq!(widths.items.len(), 3);
        for item in &widths.items {
            assert!(widths.panel.contains_rect(*item));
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
