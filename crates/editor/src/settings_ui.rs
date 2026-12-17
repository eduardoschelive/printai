//! The settings screen: a title bar, a plain list of sections on the left
//! (the open one framed by capture corners, like a selection), and rows of
//! settings on the right. Every control reports what the user did as a
//! `SettingsAction`; the app applies it and hands back a fresh
//! `SettingsModel`. Independent of windows and GPU so it can be tested
//! headless.

use crate::anim::{Tween, ease_in_out_cubic, progress};
use crate::annotation::{
    Annotation, Custom, MANY_COLORS, MAX_COLORS, Palette, Shape as Drawn, Style, WIDTHS,
};
use crate::fonts::TEXT_FAMILY;
use crate::overlay_ui::CaptureMode;
use crate::picker::{self, Hsv};
use egui::{
    Align2, Color32, CursorIcon, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, Vec2, lerp, pos2, vec2,
};

/// The window's size in points.
pub const WINDOW_SIZE: [f32; 2] = [860.0, 580.0];

// Palette: one dark ground, one surface for controls, purple only where
// something is on or chosen.
const BACKGROUND: Color32 = Color32::from_rgb(18, 16, 20);
const SURFACE: Color32 = Color32::from_rgb(31, 28, 35);
const SURFACE_HOVER: Color32 = Color32::from_rgb(42, 38, 47);
const DIVIDER: Color32 = Color32::from_rgb(33, 30, 37);
const TRACK_OFF: Color32 = Color32::from_rgb(52, 48, 58);
const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
const ACCENT_HOVER: Color32 = Color32::from_rgb(157, 116, 248);
const ACCENT_DEEP: Color32 = Color32::from_rgb(109, 40, 217);
const ICON_TOP: Color32 = Color32::from_rgb(167, 139, 250);
const TEXT: Color32 = Color32::from_rgb(237, 234, 242);
const TEXT_MUTED: Color32 = Color32::from_rgb(143, 137, 154);
const OK: Color32 = Color32::from_rgb(74, 222, 128);
const CLOSE_HOVER: Color32 = Color32::from_rgb(229, 72, 77);
// The mock capture in the drawing preview.
const MOCK_INK: Color32 = Color32::from_rgb(48, 44, 54);
const MOCK_FAINT: Color32 = Color32::from_rgb(39, 36, 44);

// Layout, in points.
const TITLE_HEIGHT: f32 = 44.0;
const TITLE_BUTTON: f32 = 46.0;
const SIDEBAR_WIDTH: f32 = 196.0;
const SIDEBAR_LEFT: f32 = 30.0;
const SIDEBAR_ITEM: f32 = 34.0;
const SIDEBAR_GAP: f32 = 6.0;
const CONTENT_LEFT: f32 = SIDEBAR_WIDTH + 28.0;
const CONTENT_RIGHT: f32 = 44.0;
const CONTENT_TOP: f32 = TITLE_HEIGHT + 92.0;
const ROW_HEIGHT: f32 = 68.0;
const PREVIEW_HEIGHT: f32 = 150.0;
const TEXT_GAP: f32 = 24.0;
const CORNER_ARM: f32 = 7.0;

// Animation, in seconds.
const MARK_TIME: f32 = 0.28;
const CONTENT_TIME: f32 = 0.22;
const HOVER_TIME: f32 = 0.12;
const SWITCH_TIME: f32 = 0.18;
const CHOICE_TIME: f32 = 0.22;

const AUTHOR: &str = env!("CARGO_PKG_AUTHORS");
const AUTHOR_PROFILE: &str = "https://github.com/eduardoschelive";
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The parts of the settings screen, in sidebar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    General,
    Capture,
    Drawing,
    Colors,
    Saving,
    About,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Self::General,
        Self::Capture,
        Self::Drawing,
        Self::Colors,
        Self::Saving,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Drawing => "Drawing",
            Self::Colors => "Colors",
            Self::Saving => "Saving",
            Self::About => "About",
        }
    }
}

/// Everything the screen shows, as the app last read it.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsModel {
    pub autostart: bool,
    /// Snipping Tool also opens on PrintScreen.
    pub snipping_conflict: bool,
    /// The mode a capture opens in; `None` is the last one used.
    pub start_mode: Option<CaptureMode>,
    pub show_hints: bool,
    /// The color and width drawings start with.
    pub style: Style,
    pub remember_style: bool,
    pub save_dir: String,
    pub save_dir_is_default: bool,
    pub copy_on_save: bool,
    pub version: String,
    /// The custom color and width, and the recent colors.
    pub custom: Custom,
    /// The colors offered while drawing.
    pub palette: Palette,
}

/// What the user asked for; the app applies it.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    SetAutostart(bool),
    FixSnipping,
    SetStartMode(Option<CaptureMode>),
    SetShowHints(bool),
    SetColor(Color32),
    SetWidth(f32),
    SetRememberStyle(bool),
    ChooseSaveFolder,
    OpenSaveFolder,
    ResetSaveFolder,
    SetCopyOnSave(bool),
    Close,
    Minimize,
    /// The title bar was pressed: let the system move the window.
    DragWindow,
    /// Open a web page in the browser.
    OpenLink(&'static str),
    /// Change the custom color (and draw with it).
    SetCustomColor(Color32),
    /// Change the custom width (and draw with it).
    SetCustomWidth(f32),
    /// Change palette color `index`.
    SetPaletteColor(usize, Color32),
    /// Add a color at the end of the palette.
    AddPaletteColor(Color32),
    /// Take palette color `index` out.
    RemovePaletteColor(usize),
    /// Back to the built-in palette.
    ResetPalette,
}

/// The on/off settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Autostart,
    ShowHints,
    RememberStyle,
    CopyOnSave,
}

impl Switch {
    fn action(self, on: bool) -> SettingsAction {
        match self {
            Self::Autostart => SettingsAction::SetAutostart(on),
            Self::ShowHints => SettingsAction::SetShowHints(on),
            Self::RememberStyle => SettingsAction::SetRememberStyle(on),
            Self::CopyOnSave => SettingsAction::SetCopyOnSave(on),
        }
    }
}

/// The control on the right of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Switch(Switch, bool),
    /// A call to action, filled with the accent color.
    Button(&'static str, SettingsAction),
    /// Side-by-side buttons; `None` is shown disabled.
    Buttons(Vec<(&'static str, Option<SettingsAction>)>),
    /// A calm "all good" line.
    Status(&'static str),
    StartMode(Option<CaptureMode>),
    /// The chosen color, the custom one, and the palette's.
    Colors(Color32, Option<Color32>, Vec<Color32>),
    /// The palette to edit: a grid of its colors, a tile to add one, and how
    /// many there are (with a warning when that is a lot).
    Palette(Vec<Color32>),
    /// The built-in widths and the custom one; the chosen width.
    Widths(f32, Option<f32>),
    /// A mock capture with a box and an arrow drawn in the given style; the
    /// row has no text and the preview takes its whole width.
    Preview(Style),
    /// A button that opens a web page.
    Link(&'static str, &'static str),
}

/// Space before the button that opens a color or width editor.
const EDITOR_GAP: f32 = 12.0;
/// The Drawing section's colors: cells this wide, at most this many on a
/// line, lines this tall.
const COLOR_CELL: f32 = 26.0;
const COLORS_PER_LINE: usize = 12;
const COLOR_LINE: f32 = 28.0;
/// The Colors section's grid: tiles this big, this far apart, this many on
/// a line; then a line saying how many colors there are.
const TILE: f32 = 40.0;
const TILE_GAP: f32 = 10.0;
const TILE_COLUMNS: usize = 11;
const PALETTE_STATUS: f32 = 44.0;
const WARNING: Color32 = Color32::from_rgb(251, 191, 36);

/// How many colors go on each line of the Drawing section's color row, and
/// how many lines that takes.
fn color_lines(count: usize) -> (usize, usize) {
    let columns = count.clamp(1, COLORS_PER_LINE);
    (columns, count.max(1).div_ceil(columns))
}

/// The tiles of the palette grid, with the add tile while there is room.
fn tile_count(colors: usize) -> usize {
    colors + usize::from(colors < MAX_COLORS)
}

fn palette_height(colors: usize) -> f32 {
    let lines = tile_count(colors).div_ceil(TILE_COLUMNS) as f32;
    lines * TILE + (lines - 1.0) * TILE_GAP + PALETTE_STATUS
}

const START_MODES: [&str; 4] = ["Last used", "Area", "Screen", "All screens"];
const BUTTON_WIDTH: f32 = 88.0;

impl Control {
    fn size(&self, row_width: f32) -> Vec2 {
        match self {
            Self::Switch(..) => vec2(40.0, 22.0),
            Self::Button(..) | Self::Link(..) => vec2(BUTTON_WIDTH, 32.0),
            Self::Buttons(buttons) => vec2(buttons.len() as f32 * BUTTON_WIDTH, 32.0),
            Self::Status(_) => vec2(140.0, 24.0),
            Self::StartMode(_) => vec2(START_MODES.len() as f32 * 84.0, 34.0),
            Self::Colors(_, _, colors) => {
                let (columns, lines) = color_lines(colors.len());
                vec2(
                    columns as f32 * COLOR_CELL + EDITOR_GAP + 30.0,
                    lines as f32 * COLOR_LINE,
                )
            }
            Self::Palette(colors) => vec2(row_width, palette_height(colors.len())),
            Self::Widths(..) => vec2(WIDTHS.len() as f32 * 48.0 + EDITOR_GAP + 40.0, 32.0),
            Self::Preview(_) => vec2(row_width, PREVIEW_HEIGHT - 20.0),
        }
    }

    fn row_height(&self) -> f32 {
        match self {
            Self::Preview(_) => PREVIEW_HEIGHT,
            Self::Palette(colors) => palette_height(colors.len()) + 16.0,
            _ => ROW_HEIGHT,
        }
    }
}

/// One line of a section: what it is, a few words about it, and its control.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: &'static str,
    pub description: String,
    pub control: Control,
}

fn row(title: &'static str, description: impl Into<String>, control: Control) -> Row {
    Row {
        title,
        description: description.into(),
        control,
    }
}

/// The rows of `section`, top to bottom.
pub fn rows(section: Section, model: &SettingsModel) -> Vec<Row> {
    match section {
        Section::General => vec![
            row(
                "Start with Windows",
                "Be in the tray as soon as you sign in.",
                Control::Switch(Switch::Autostart, model.autostart),
            ),
            if model.snipping_conflict {
                row(
                    "PrintScreen key",
                    "Snipping Tool opens on it too.",
                    Control::Button("Fix it", SettingsAction::FixSnipping),
                )
            } else {
                row(
                    "PrintScreen key",
                    "Only printaí opens on it.",
                    Control::Status("No conflict"),
                )
            },
        ],
        Section::Capture => vec![
            row(
                "Open in",
                "The mode a capture starts in.",
                Control::StartMode(model.start_mode),
            ),
            row(
                "Hints",
                "Tips along the bottom while you capture.",
                Control::Switch(Switch::ShowHints, model.show_hints),
            ),
        ],
        Section::Drawing => vec![
            row(
                "Color",
                "Your palette, then a color of your own.",
                Control::Colors(
                    model.style.color,
                    model.custom.color,
                    model.palette.colors().to_vec(),
                ),
            ),
            row(
                "Width",
                "Pick one, or change it with the slider.",
                Control::Widths(model.style.width, model.custom.width),
            ),
            row(
                "Remember last used",
                "Start where your last capture left off.",
                Control::Switch(Switch::RememberStyle, model.remember_style),
            ),
            row("", "", Control::Preview(model.style)),
        ],
        Section::Colors => vec![
            row("", "", Control::Palette(model.palette.colors().to_vec())),
            row(
                "Reset colors",
                "Back to the 8 colors printaí comes with.",
                Control::Buttons(vec![(
                    "Reset",
                    (model.palette != Palette::default()).then_some(SettingsAction::ResetPalette),
                )]),
            ),
        ],
        Section::Saving => vec![
            row(
                "Folder",
                model.save_dir.clone(),
                Control::Buttons(vec![
                    ("Choose…", Some(SettingsAction::ChooseSaveFolder)),
                    ("Open", Some(SettingsAction::OpenSaveFolder)),
                    (
                        "Reset",
                        (!model.save_dir_is_default).then_some(SettingsAction::ResetSaveFolder),
                    ),
                ]),
            ),
            row(
                "Copy when saving",
                "Save also puts the image on the clipboard.",
                Control::Switch(Switch::CopyOnSave, model.copy_on_save),
            ),
        ],
        Section::About => vec![
            row("Made by", AUTHOR, Control::Link("GitHub", AUTHOR_PROFILE)),
            row(
                "Source code",
                REPOSITORY.trim_start_matches("https://"),
                Control::Link("Open", REPOSITORY),
            ),
        ],
    }
}

/// Where a row and its control sit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowLayout {
    pub rect: Rect,
    pub control: Rect,
}

/// Rows stacked under the section heading, controls on the right, centered
/// vertically.
pub fn layout(screen: Rect, rows: &[Row]) -> Vec<RowLayout> {
    let (left, right) = (screen.left() + CONTENT_LEFT, screen.right() - CONTENT_RIGHT);
    let mut top = screen.top() + CONTENT_TOP;
    rows.iter()
        .map(|row| {
            let height = row.control.row_height();
            let rect = Rect::from_min_max(pos2(left, top), pos2(right, top + height));
            top += height;
            let size = row.control.size(rect.width());
            let control = Rect::from_min_size(
                pos2(rect.right() - size.x, rect.center().y - size.y / 2.0),
                size,
            );
            RowLayout { rect, control }
        })
        .collect()
}

/// `rect` cut into `n` equal side-by-side parts.
pub fn segments(rect: Rect, n: usize) -> Vec<Rect> {
    let width = rect.width() / n.max(1) as f32;
    (0..n)
        .map(|i| {
            Rect::from_min_size(
                pos2(rect.left() + i as f32 * width, rect.top()),
                vec2(width, rect.height()),
            )
        })
        .collect()
}

/// The sidebar's items, indexed by `Section as usize`.
pub fn sidebar(screen: Rect) -> [(Section, Rect); 6] {
    Section::ALL.map(|section| {
        // The first label sits level with the section heading.
        let top = screen.top() + TITLE_HEIGHT + 28.0;
        let rect = Rect::from_min_size(
            pos2(
                screen.left() + SIDEBAR_LEFT - 12.0,
                top + section as usize as f32 * (SIDEBAR_ITEM + SIDEBAR_GAP),
            ),
            vec2(SIDEBAR_WIDTH - SIDEBAR_LEFT, SIDEBAR_ITEM),
        );
        (section, rect)
    })
}

/// The custom title bar's parts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TitleBar {
    pub close: Rect,
    pub minimize: Rect,
    /// Everything else: pressing it moves the window.
    pub drag: Rect,
}

pub fn title_bar(screen: Rect) -> TitleBar {
    let button = |n: f32| {
        Rect::from_min_size(
            pos2(screen.right() - n * TITLE_BUTTON, screen.top()),
            vec2(TITLE_BUTTON, TITLE_HEIGHT),
        )
    };
    let minimize = button(2.0);
    TitleBar {
        close: button(1.0),
        minimize,
        drag: Rect::from_min_max(
            screen.min,
            pos2(minimize.left(), screen.top() + TITLE_HEIGHT),
        ),
    }
}

/// What the screen remembers between frames.
#[derive(Debug, Clone)]
pub struct SettingsState {
    section: Section,
    /// The capture corners around the open section, as a (fractional)
    /// section index.
    mark: Tween<f32>,
    /// When the shown section last changed, for its fade-in.
    shown_at: Option<f64>,
    /// The custom color or width being changed, from its button.
    editor: Option<Editor>,
}

/// An open color or width editor.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Editor {
    draft: Draft,
    /// The button that opened it; the editor floats under it.
    button: Rect,
    /// The row of colors or widths and that button: pressing there keeps
    /// it open.
    row: Rect,
}

/// The custom color or width, or a palette color, being changed: what the
/// editor shows until it is applied. `touched` once the user changed it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Draft {
    Color {
        target: ColorTarget,
        hsv: Hsv,
        touched: bool,
    },
    Width {
        width: f32,
        touched: bool,
    },
}

/// Which color the color picker changes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ColorTarget {
    Custom,
    Palette(usize),
}

impl Draft {
    /// `model` as it will be once the draft is applied.
    fn apply(self, model: &SettingsModel) -> SettingsModel {
        let mut model = model.clone();
        match self {
            Self::Color {
                target: ColorTarget::Custom,
                hsv,
                touched: true,
            } => {
                model.custom.set_color(hsv.to_color());
                model.style.color = hsv.to_color();
            }
            Self::Color {
                target: ColorTarget::Palette(index),
                hsv,
                touched: true,
            } => {
                let old = model.palette.colors().get(index).copied();
                model.palette.set(index, hsv.to_color());
                if old == Some(model.style.color) {
                    model.style.color = hsv.to_color();
                }
            }
            Self::Width {
                width,
                touched: true,
            } => {
                model.custom.set_width(width);
                model.style.width = model.custom.width.unwrap_or(width);
            }
            _ => {}
        }
        model
    }
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            section: Section::General,
            mark: Tween::new(0.0).with_easing(ease_in_out_cubic),
            shown_at: None,
            editor: None,
        }
    }
}

impl SettingsState {
    pub fn section(&self) -> Section {
        self.section
    }

    fn open(&mut self, section: Section, now: f64) {
        if section != self.section {
            self.section = section;
            self.mark.set(section as usize as f32, now, MARK_TIME);
            self.shown_at = Some(now);
            self.editor = None;
        }
    }
}

fn heading_font() -> FontId {
    FontId::new(28.0, FontFamily::Name(TEXT_FAMILY.into()))
}

/// Draws the settings screen for one frame and returns what the user did.
pub fn settings_ui(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    model: &SettingsModel,
    now: f64,
) -> Vec<SettingsAction> {
    let screen = ui.max_rect();
    let painter = ui.painter().clone();
    let mut actions = Vec::new();

    painter.rect_filled(screen, 0.0, BACKGROUND);
    title_bar_ui(ui, &painter, screen, &mut actions);
    sidebar_ui(ui, &painter, screen, state, now);

    let fade = state
        .shown_at
        .map_or(1.0, |at| progress(at, now, CONTENT_TIME));
    let mut content = painter.clone();
    content.multiply_opacity(fade);
    let shift = vec2(0.0, (1.0 - fade) * 8.0);
    if state.section == Section::About {
        about_heading(&content, screen, model, shift);
    } else {
        content.text(
            pos2(
                screen.left() + CONTENT_LEFT,
                screen.top() + TITLE_HEIGHT + 30.0,
            ) + shift,
            Align2::LEFT_TOP,
            state.section.label(),
            heading_font(),
            TEXT,
        );
    }

    // While the custom color or width is being changed, everything shows
    // the draft.
    let model = &state
        .editor
        .map_or_else(|| model.clone(), |editor| editor.draft.apply(model));
    let rows = rows(state.section, model);
    let layouts = layout(screen, &rows);
    for (i, (row, at)) in rows.iter().zip(&layouts).enumerate() {
        if i > 0 {
            let y = at.rect.top() + shift.y;
            content.line_segment(
                [pos2(at.rect.left(), y), pos2(at.rect.right(), y)],
                Stroke::new(1.0, DIVIDER),
            );
        }
        let id = Id::unique(("settings", state.section as usize, i));
        paint_row_text(&content, row, at, shift);
        if let Some(action) = control_ui(
            ui,
            &content,
            id,
            &row.control,
            at.control,
            shift,
            now,
            &mut state.editor,
        ) {
            actions.push(action);
        }
    }
    if state.section == Section::About {
        content.text(
            pos2(
                screen.left() + CONTENT_LEFT,
                screen.bottom() - CONTENT_RIGHT,
            ) + shift,
            Align2::LEFT_BOTTOM,
            "Text drawings use the Inter typeface, under the SIL Open Font License.",
            FontId::proportional(12.0),
            TEXT_MUTED,
        );
    }

    actions.extend(custom_editor_ui(ui, state, screen, model));

    if fade < 1.0 || state.mark.is_animating(now) {
        ui.ctx().request_repaint();
    }
    actions
}

/// The color picker or width slider over the drawing section, opened by the
/// button after the built-in ones; it changes the custom one. Changes show at once
/// and are applied when the pointer lets go (or a valid hex code is typed).
/// A press outside it and its row, or Esc, closes it.
fn custom_editor_ui(
    ui: &mut egui::Ui,
    state: &mut SettingsState,
    screen: Rect,
    model: &SettingsModel,
) -> Option<SettingsAction> {
    let ink = model.style.color;
    let editor = state.editor?;
    let height = match editor.draft {
        Draft::Color { .. } => picker::COLOR_HEIGHT,
        Draft::Width { .. } => picker::WIDTH_HEIGHT,
    };
    let (panel, area) = picker::floating(editor.button, height, screen);
    let pressed_outside = ui.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !panel.contains(p) && !editor.row.contains(p))
    });
    if pressed_outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.editor = None;
        return None;
    }

    let painter = ui.painter().clone();
    painter.add(
        egui::epaint::Shadow {
            offset: [0, 10],
            blur: 30,
            spread: 0,
            color: Color32::from_black_alpha(140),
        }
        .as_shape(panel, 12),
    );
    painter.rect(
        panel,
        12.0,
        SURFACE,
        Stroke::new(1.0, SURFACE_HOVER),
        egui::StrokeKind::Inside,
    );
    // Swallows clicks on the panel, so nothing under it reacts.
    ui.interact(panel, Id::unique("custom-panel"), Sense::click());

    let grab = |ui: &egui::Ui, rect: Rect, key: &str| {
        let response = ui
            .interact(rect, Id::unique(("custom", key)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let at = (response.is_pointer_button_down_on() || response.clicked())
            .then(|| response.interact_pointer_pos())
            .flatten();
        (at, response.clicked() || response.drag_stopped())
    };
    let reopen = |draft| Some(Editor { draft, ..editor });
    match editor.draft {
        Draft::Color {
            target,
            mut hsv,
            touched,
        } => {
            let layout = picker::color_layout(area);
            let (on_square, done_square) = grab(ui, layout.square, "square");
            let (on_hue, done_hue) = grab(ui, layout.hue.expand(4.0), "hue");
            if let Some(p) = on_square {
                (hsv.s, hsv.v) = picker::sv_at(layout.square, p);
            }
            if let Some(p) = on_hue {
                hsv.h = picker::hue_at(layout.hue, p);
            }
            // A recent color, clicked, is used as it is.
            let mut hovered = None;
            let mut picked_recent = false;
            for (i, (cell, color)) in layout.recent.iter().zip(model.custom.recent).enumerate() {
                let Some(color) = color else { continue };
                let response = clickable(ui, Id::unique(("custom-recent", i)), *cell);
                if response.hovered() {
                    hovered = Some(i);
                }
                if response.clicked() {
                    hsv = Hsv::from_color(color);
                    picked_recent = true;
                }
            }
            let recent = picker::RecentView {
                colors: model.custom.recent,
                hovered,
            };
            picker::paint_color(&painter, &layout, hsv, recent, 1.0);
            let mut apply = done_square || done_hue || picked_recent;
            if let Some(color) = picker::hex_field(
                ui,
                layout.field,
                Id::unique("settings-hex"),
                hsv.to_color(),
                1.0,
            ) {
                hsv = Hsv::from_color(color);
                apply = true;
            }
            let touched = touched || apply || on_square.is_some() || on_hue.is_some();
            state.editor = reopen(Draft::Color {
                target,
                hsv,
                touched,
            });
            let color = hsv.to_color();
            apply.then_some(match target {
                ColorTarget::Custom => SettingsAction::SetCustomColor(color),
                ColorTarget::Palette(index) => SettingsAction::SetPaletteColor(index, color),
            })
        }
        Draft::Width { mut width, touched } => {
            let layout = picker::width_layout(area);
            let (on_track, done) = grab(ui, layout.track.expand2(vec2(8.0, 4.0)), "track");
            if let Some(p) = on_track {
                width = picker::width_at(layout.track, p);
            }
            picker::paint_width(
                &painter,
                &layout,
                width,
                ink,
                ui.ctx().pixels_per_point(),
                1.0,
            );
            let touched = touched || done || on_track.is_some();
            state.editor = reopen(Draft::Width { width, touched });
            done.then_some(SettingsAction::SetCustomWidth(width))
        }
    }
}

/// The Drawing section's color row: `count` cells in lines of up to
/// `COLORS_PER_LINE`, then the custom color's button, centered on the right.
pub fn color_cells(rect: Rect, count: usize) -> (Vec<Rect>, Rect) {
    let (columns, _) = color_lines(count);
    let button =
        Rect::from_center_size(pos2(rect.right() - 15.0, rect.center().y), vec2(30.0, 30.0));
    let cells = (0..count)
        .map(|i| {
            let (line, column) = (i / columns, i % columns);
            Rect::from_min_size(
                pos2(
                    rect.left() + column as f32 * COLOR_CELL,
                    rect.top() + line as f32 * COLOR_LINE,
                ),
                vec2(COLOR_CELL, COLOR_LINE),
            )
        })
        .collect();
    (cells, button)
}

/// The Colors section's grid: a tile per color, then the add tile while
/// there is room, `TILE_COLUMNS` to a line; and the line under them.
pub struct PaletteGrid {
    pub tiles: Vec<Rect>,
    pub add: Option<Rect>,
    pub status: Rect,
}

pub fn palette_grid(rect: Rect, colors: usize) -> PaletteGrid {
    let tile = |i: usize| {
        let (line, column) = (i / TILE_COLUMNS, i % TILE_COLUMNS);
        Rect::from_min_size(
            pos2(
                rect.left() + column as f32 * (TILE + TILE_GAP),
                rect.top() + line as f32 * (TILE + TILE_GAP),
            ),
            vec2(TILE, TILE),
        )
    };
    let tiles: Vec<Rect> = (0..colors).map(tile).collect();
    let add = (colors < MAX_COLORS).then(|| tile(colors));
    let status = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - PALETTE_STATUS + 12.0),
        rect.max,
    );
    PaletteGrid { tiles, add, status }
}

/// A new color for the palette: hues spread out by the golden ratio, so
/// colors added one after another differ.
fn new_palette_color(count: usize) -> Hsv {
    Hsv {
        h: (count as f32 * 0.618_034).fract(),
        s: 0.7,
        v: 0.95,
    }
}

/// The palette editor: clicking a tile opens the color picker on it, its
/// corner badge takes it out, the last tile adds a color.
fn palette_ui(
    ui: &egui::Ui,
    painter: &Painter,
    id: Id,
    colors: &[Color32],
    rect: Rect,
    shift: Vec2,
    editor: &mut Option<Editor>,
) -> Option<SettingsAction> {
    let grid = palette_grid(rect, colors.len());
    let editing = match editor {
        Some(Editor {
            draft:
                Draft::Color {
                    target: ColorTarget::Palette(index),
                    ..
                },
            ..
        }) => Some(*index),
        _ => None,
    };
    let can_remove = colors.len() > 1;
    let mut action = None;
    for (i, (color, tile)) in colors.iter().zip(&grid.tiles).enumerate() {
        let id = id.with(i);
        let response = clickable(ui, id, *tile);
        let badge = Rect::from_center_size(tile.right_top() + vec2(-3.0, 3.0), vec2(18.0, 18.0));
        let remove = can_remove.then(|| clickable(ui, id.with("remove"), badge));
        let over_badge = remove.as_ref().is_some_and(Response::hovered);
        let t = hover(ui, id, &response).max(f32::from(u8::from(over_badge)));
        let drawn = tile.translate(shift).expand(1.5 * t);
        if editing == Some(i) {
            painter.rect_stroke(
                drawn.expand(3.0),
                12.0,
                Stroke::new(2.0, ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        painter.rect_filled(drawn, 10.0, *color);
        painter.rect_stroke(
            drawn,
            10.0,
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            egui::StrokeKind::Inside,
        );
        if let Some(remove) = remove {
            if t > 0.0 {
                let c = badge.center() + shift;
                let fill = if over_badge {
                    CLOSE_HOVER
                } else {
                    SURFACE_HOVER
                };
                painter.circle_filled(c, 9.0, fill.gamma_multiply(t));
                let ink = Stroke::new(1.5, TEXT.gamma_multiply(t));
                let arm = 3.5;
                painter.line_segment([c - vec2(arm, arm), c + vec2(arm, arm)], ink);
                painter.line_segment([c + vec2(-arm, arm), c + vec2(arm, -arm)], ink);
            }
            if remove.clicked() {
                action = Some(SettingsAction::RemovePaletteColor(i));
                *editor = None;
                continue;
            }
        }
        if response.clicked() {
            *editor = (editing != Some(i)).then(|| Editor {
                draft: Draft::Color {
                    target: ColorTarget::Palette(i),
                    hsv: Hsv::from_color(*color),
                    touched: false,
                },
                button: *tile,
                row: rect,
            });
        }
    }
    if let Some(add) = grid.add {
        let id = id.with("add");
        let response = clickable(ui, id, add);
        let t = hover(ui, id, &response);
        let drawn = add.translate(shift);
        painter.rect(
            drawn,
            10.0,
            lerp_color(BACKGROUND, SURFACE_HOVER, t),
            Stroke::new(1.5, lerp_color(SURFACE_HOVER, TEXT_MUTED, t)),
            egui::StrokeKind::Inside,
        );
        let ink = Stroke::new(2.0, lerp_color(TEXT_MUTED, TEXT, t));
        let c = drawn.center();
        painter.line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], ink);
        painter.line_segment([c - vec2(0.0, 7.0), c + vec2(0.0, 7.0)], ink);
        if response.clicked() {
            let hsv = new_palette_color(colors.len());
            action = Some(SettingsAction::AddPaletteColor(hsv.to_color()));
            *editor = Some(Editor {
                draft: Draft::Color {
                    target: ColorTarget::Palette(colors.len()),
                    hsv,
                    touched: false,
                },
                button: add,
                row: rect,
            });
        }
    }

    // How many there are; a warning once that crowds the capture's menu.
    let status = grid.status.translate(shift);
    let (text, color) = if colors.len() > MANY_COLORS {
        (
            format!(
                "{} colors. More than {MANY_COLORS} make the color menu so wide it may not fit \
                 beside small selections or on small screens.",
                colors.len()
            ),
            WARNING,
        )
    } else {
        (
            format!(
                "{} of up to {MAX_COLORS} colors. Click one to change it.",
                colors.len()
            ),
            TEXT_MUTED,
        )
    };
    let galley = painter.layout(text, FontId::proportional(12.5), color, status.width());
    painter.galley(status.left_top(), galley, color);
    action
}

/// Splits a row of colors or widths into `count` equal cells and, after a
/// gap, a button
/// `button_width` wide.
pub fn preset_cells(rect: Rect, count: usize, button_width: f32) -> (Vec<Rect>, Rect) {
    let button = Rect::from_min_max(pos2(rect.right() - button_width, rect.top()), rect.max);
    let cells = Rect::from_min_max(rect.min, pos2(button.left() - EDITOR_GAP, rect.bottom()));
    (segments(cells, count), button)
}

/// The button that opens a color or width editor: a rounded square with
/// `icon` drawn at its center, accent-filled while its editor is open.
#[allow(clippy::too_many_arguments)]
fn editor_button(
    ui: &egui::Ui,
    painter: &Painter,
    id: Id,
    rect: Rect,
    shift: Vec2,
    open: bool,
    icon: impl FnOnce(&Painter, Pos2, Color32),
) -> Response {
    let response = clickable(ui, id, rect);
    let t = hover(ui, id, &response);
    let on = ui
        .ctx()
        .animate_bool_with_time(id.with("open"), open, CHOICE_TIME);
    let drawn = rect.translate(shift);
    let rest = lerp_color(SURFACE, SURFACE_HOVER, t);
    painter.rect_filled(drawn, 8.0, lerp_color(rest, ACCENT, on));
    let ink = lerp_color(TEXT_MUTED, Color32::WHITE, on.max(t));
    icon(painter, drawn.center(), ink);
    response
}

fn clickable(ui: &egui::Ui, id: Id, rect: Rect) -> Response {
    ui.interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn hover(ui: &egui::Ui, id: Id, response: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(id.with("hover"), response.hovered(), HOVER_TIME)
}

fn title_bar_ui(ui: &egui::Ui, painter: &Painter, screen: Rect, actions: &mut Vec<SettingsAction>) {
    let bar = title_bar(screen);
    let drag = ui.interact(bar.drag, Id::unique("settings-drag"), Sense::click());
    if drag.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
        actions.push(SettingsAction::DragWindow);
    }

    let icon = Rect::from_center_size(
        pos2(screen.left() + SIDEBAR_LEFT + 7.0, bar.drag.center().y),
        vec2(14.0, 14.0),
    );
    paint_app_icon(painter, icon);
    painter.text(
        pos2(icon.right() + 9.0, icon.center().y),
        Align2::LEFT_CENTER,
        "printaí",
        FontId::proportional(13.0),
        TEXT_MUTED,
    );

    for (rect, key, action) in [
        (bar.minimize, "settings-minimize", SettingsAction::Minimize),
        (bar.close, "settings-close", SettingsAction::Close),
    ] {
        let id = Id::unique(key);
        let response = ui.interact(rect, id, Sense::click());
        let t = hover(ui, id, &response);
        let is_close = action == SettingsAction::Close;
        let fill = if is_close { CLOSE_HOVER } else { SURFACE_HOVER };
        painter.rect_filled(rect, 0.0, fill.gamma_multiply(t));
        let glyph = Stroke::new(1.2, lerp_color(TEXT_MUTED, TEXT, t));
        let c = rect.center();
        if is_close {
            let d = 5.0;
            painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], glyph);
            painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], glyph);
        } else {
            painter.line_segment([c + vec2(-5.5, 0.0), c + vec2(5.5, 0.0)], glyph);
        }
        if response.clicked() {
            actions.push(action);
        }
    }
}

/// Plain labels; the open one is white and framed by capture corners that
/// slide over when another is picked.
fn sidebar_ui(ui: &egui::Ui, painter: &Painter, screen: Rect, state: &mut SettingsState, now: f64) {
    let font = FontId::proportional(15.0);
    let items = sidebar(screen);
    // The frame around each label's text, for the corners to sit on.
    let frames = items.map(|(section, rect)| {
        let width = painter
            .layout_no_wrap(section.label().to_owned(), font.clone(), TEXT)
            .size()
            .x;
        Rect::from_min_max(
            pos2(screen.left() + SIDEBAR_LEFT - 10.0, rect.top()),
            pos2(screen.left() + SIDEBAR_LEFT + width + 10.0, rect.bottom()),
        )
    });
    let at = state.mark.value(now);
    let below = (at.floor() as usize).min(frames.len() - 1);
    let above = (below + 1).min(frames.len() - 1);
    let mark = Rect::from_min_max(
        frames[below].min.lerp(frames[above].min, at.fract()),
        frames[below].max.lerp(frames[above].max, at.fract()),
    );
    paint_corners(painter, mark, CORNER_ARM, Stroke::new(1.5, ACCENT_HOVER));

    for (section, rect) in items {
        let id = Id::unique(("settings-section", section as usize));
        let response = clickable(ui, id, rect);
        let t = hover(ui, id, &response);
        let nearness = 1.0 - (at - section as usize as f32).abs().min(1.0);
        let color = lerp_color(lerp_color(TEXT_MUTED, TEXT, t * 0.6), TEXT, nearness);
        painter.text(
            pos2(screen.left() + SIDEBAR_LEFT, rect.center().y),
            Align2::LEFT_CENTER,
            section.label(),
            font.clone(),
            color,
        );
        if response.clicked() {
            state.open(section, now);
        }
    }
}

/// The four L-shaped corners of a selection frame.
fn paint_corners(painter: &Painter, rect: Rect, arm: f32, stroke: Stroke) {
    for (corner, dx, dy) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.right_bottom(), -1.0, -1.0),
        (rect.left_bottom(), 1.0, -1.0),
    ] {
        painter.add(Shape::line(
            vec![
                corner + vec2(dx * arm, 0.0),
                corner,
                corner + vec2(0.0, dy * arm),
            ],
            stroke,
        ));
    }
}

fn about_heading(painter: &Painter, screen: Rect, model: &SettingsModel, shift: Vec2) {
    let icon = Rect::from_min_size(
        pos2(
            screen.left() + CONTENT_LEFT,
            screen.top() + TITLE_HEIGHT + 26.0,
        ) + shift,
        vec2(44.0, 44.0),
    );
    paint_app_icon(painter, icon);
    let name = painter.text(
        pos2(icon.right() + 14.0, icon.top() - 2.0),
        Align2::LEFT_TOP,
        "printaí",
        heading_font(),
        TEXT,
    );
    painter.text(
        pos2(name.right() + 10.0, name.bottom() - 6.0),
        Align2::LEFT_BOTTOM,
        format!("Version {}", model.version),
        FontId::proportional(12.5),
        TEXT_MUTED,
    );
}

fn paint_row_text(painter: &Painter, row: &Row, at: &RowLayout, shift: Vec2) {
    if row.title.is_empty() {
        return;
    }
    let left = at.rect.left();
    let width = (at.control.left() - TEXT_GAP - left).max(40.0);
    let title = painter.layout_no_wrap(row.title.to_owned(), FontId::proportional(14.5), TEXT);
    let small = FontId::proportional(12.5);
    let description = if row.description.is_empty() {
        None
    } else if matches!(row.control, Control::Buttons(_)) {
        // A path: keep its end, where the folder's own name is.
        let text = elide_start(painter, &row.description, small.clone(), width);
        Some(painter.layout_no_wrap(text, small, TEXT_MUTED))
    } else {
        Some(painter.layout(row.description.clone(), small, TEXT_MUTED, width))
    };
    let gap = 3.0;
    let height = title.size().y + description.as_ref().map_or(0.0, |d| gap + d.size().y);
    let top = at.rect.center().y - height / 2.0 + shift.y;
    let title_height = title.size().y;
    painter.galley(pos2(left, top), title, TEXT);
    if let Some(description) = description {
        painter.galley(
            pos2(left, top + title_height + gap),
            description,
            TEXT_MUTED,
        );
    }
}

/// `text` shortened from the start with "…" until it fits in `width`.
fn elide_start(painter: &Painter, text: &str, font: FontId, width: f32) -> String {
    let fits = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), TEXT_MUTED)
            .size()
            .x
            <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len())
        .map(|skip| format!("…{}", chars[skip..].iter().collect::<String>()))
        .find(|s| fits(s))
        .unwrap_or_else(|| "…".to_owned())
}

/// A flat button: `fill` at rest, lighter on hover.
fn paint_button(painter: &Painter, rect: Rect, label: &str, fill: Color32, hover: f32) {
    let lighter = if fill == ACCENT {
        ACCENT_HOVER
    } else {
        SURFACE_HOVER
    };
    painter.rect_filled(rect, 8.0, lerp_color(fill, lighter, hover));
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.5),
        TEXT,
    );
}

/// Draws one control and handles its clicks; `rect` is where it is hit, the
/// drawing is moved by `shift` while the section fades in. The button after
/// the built-in colors or widths holds the custom one and opens or closes
/// its `editor`.
#[allow(clippy::too_many_arguments)]
fn control_ui(
    ui: &egui::Ui,
    painter: &Painter,
    id: Id,
    control: &Control,
    rect: Rect,
    shift: Vec2,
    now: f64,
    editor: &mut Option<Editor>,
) -> Option<SettingsAction> {
    let drawn = rect.translate(shift);
    match control {
        Control::Switch(kind, on) => {
            let response = clickable(ui, id, rect);
            let t = ease_in_out_cubic(ui.ctx().animate_bool_with_time(
                id.with("on"),
                *on,
                SWITCH_TIME,
            ));
            let h = hover(ui, id, &response);
            let off = lerp_color(TRACK_OFF, SURFACE_HOVER.gamma_multiply(1.5), h * 0.6);
            let on_color = lerp_color(ACCENT, ACCENT_HOVER, h);
            painter.rect_filled(drawn, drawn.height() / 2.0, lerp_color(off, on_color, t));
            let r = drawn.height() / 2.0 - 3.0;
            let x = lerp((drawn.left() + 3.0 + r)..=(drawn.right() - 3.0 - r), t);
            painter.circle_filled(pos2(x, drawn.center().y), r, Color32::WHITE);
            response.clicked().then(|| kind.action(!on))
        }
        Control::Button(label, action) => {
            let response = clickable(ui, id, rect);
            let t = hover(ui, id, &response);
            paint_button(painter, drawn, label, ACCENT, t);
            response.clicked().then(|| action.clone())
        }
        Control::Link(label, url) => {
            let response = clickable(ui, id, rect);
            let t = hover(ui, id, &response);
            painter.rect_filled(drawn, 8.0, lerp_color(SURFACE, SURFACE_HOVER, t));
            let text =
                painter.layout_no_wrap((*label).to_owned(), FontId::proportional(13.5), TEXT);
            let arrow = 6.0;
            let width = text.size().x + 7.0 + arrow;
            let text_pos = pos2(
                drawn.center().x - width / 2.0,
                drawn.center().y - text.size().y / 2.0,
            );
            let corner = pos2(
                text_pos.x + text.size().x + 7.0 + arrow,
                drawn.center().y - arrow / 2.0,
            );
            painter.galley(text_pos, text, TEXT);
            // An "opens elsewhere" arrow, up and to the right.
            let stroke = Stroke::new(1.3, lerp_color(TEXT_MUTED, TEXT, t));
            painter.line_segment([corner + vec2(-arrow, arrow), corner], stroke);
            painter.add(Shape::line(
                vec![
                    corner - vec2(arrow * 0.7, 0.0),
                    corner,
                    corner + vec2(0.0, arrow * 0.7),
                ],
                stroke,
            ));
            response.clicked().then_some(SettingsAction::OpenLink(url))
        }
        Control::Buttons(buttons) => {
            let mut clicked = None;
            for (i, ((label, action), cell)) in buttons
                .iter()
                .zip(segments(rect, buttons.len()))
                .enumerate()
            {
                let button = cell.shrink2(vec2(3.0, 0.0));
                let drawn = button.translate(shift);
                let Some(action) = action else {
                    painter.rect_filled(drawn, 8.0, SURFACE.gamma_multiply(0.5));
                    painter.text(
                        drawn.center(),
                        Align2::CENTER_CENTER,
                        *label,
                        FontId::proportional(13.5),
                        TEXT_MUTED.gamma_multiply(0.45),
                    );
                    continue;
                };
                let id = id.with(i);
                let response = clickable(ui, id, button);
                let t = hover(ui, id, &response);
                paint_button(painter, drawn, label, SURFACE, t);
                if response.clicked() {
                    clicked = Some(action.clone());
                }
            }
            clicked
        }
        Control::Status(text) => {
            let label = painter.text(
                drawn.right_center(),
                Align2::RIGHT_CENTER,
                *text,
                FontId::proportional(13.5),
                TEXT_MUTED,
            );
            painter.circle_filled(pos2(label.left() - 10.0, drawn.center().y), 3.5, OK);
            None
        }
        Control::StartMode(mode) => {
            let selected = match mode {
                None => 0,
                Some(mode) => 1 + CaptureMode::ALL.iter().position(|m| m == mode).unwrap_or(0),
            };
            let cells = segments(rect, START_MODES.len());
            painter.rect_filled(drawn, 9.0, SURFACE);
            let at = tween(ui, id.with("pill"), selected as f32, now, CHOICE_TIME);
            let last = cells.len() - 1;
            let pill = Rect::from_min_size(
                pos2(
                    lerp(cells[0].left()..=cells[last].left(), at / last as f32),
                    rect.top(),
                ),
                cells[0].size(),
            )
            .shrink(3.0)
            .translate(shift);
            painter.rect_filled(pill, 6.0, ACCENT);
            let mut clicked = None;
            for (i, (label, cell)) in START_MODES.iter().zip(&cells).enumerate() {
                let id = id.with(i);
                let response = clickable(ui, id, *cell);
                let t = hover(ui, id, &response);
                let near = 1.0 - (at - i as f32).abs().min(1.0);
                let color = lerp_color(lerp_color(TEXT_MUTED, TEXT, t), Color32::WHITE, near);
                painter.text(
                    cell.center() + shift,
                    Align2::CENTER_CENTER,
                    *label,
                    FontId::proportional(13.0),
                    color,
                );
                if response.clicked() {
                    let mode = i.checked_sub(1).map(|m| CaptureMode::ALL[m]);
                    clicked = Some(SettingsAction::SetStartMode(mode));
                }
            }
            clicked
        }
        Control::Colors(current, custom, colors) => {
            let (cells, button) = color_cells(rect, colors.len());
            let mut clicked = None;
            for (i, (color, cell)) in colors.iter().zip(cells).enumerate() {
                let id = id.with(i);
                let response = clickable(ui, id, cell);
                let t = hover(ui, id, &response);
                let chosen = ui.ctx().animate_bool_with_time(
                    id.with("chosen"),
                    color == current,
                    CHOICE_TIME,
                );
                let c = cell.center() + shift;
                if chosen > 0.0 {
                    painter.circle_stroke(c, 12.0, Stroke::new(1.5, TEXT.gamma_multiply(chosen)));
                }
                let r = 8.5 + 1.0 * t - 1.0 * chosen;
                painter.circle_filled(c, r, *color);
                // A faint rim, so dark swatches don't vanish into the ground.
                painter.circle_stroke(c, r, Stroke::new(1.0, Color32::from_white_alpha(28)));
                if response.clicked() {
                    clicked = Some(SettingsAction::SetColor(*color));
                    *editor = None;
                }
            }
            let open = matches!(
                editor,
                Some(Editor {
                    draft: Draft::Color {
                        target: ColorTarget::Custom,
                        ..
                    },
                    ..
                })
            );
            let in_use = *custom == Some(*current) && !colors.contains(current);
            let response = editor_button(
                ui,
                painter,
                id.with("editor"),
                button,
                shift,
                open || in_use,
                |p, c, _| picker::paint_hue_ring(p, c, 8.0, *custom, 1.0),
            );
            if response.clicked() {
                *editor = (!open).then(|| Editor {
                    draft: Draft::Color {
                        target: ColorTarget::Custom,
                        hsv: Hsv::from_color(custom.unwrap_or(*current)),
                        touched: false,
                    },
                    button,
                    row: rect,
                });
                // Opening it draws with the custom color, if there is one.
                if !open && let Some(color) = custom {
                    clicked = Some(SettingsAction::SetColor(*color));
                }
            }
            clicked
        }
        Control::Palette(colors) => palette_ui(ui, painter, id, colors, rect, shift, editor),
        Control::Widths(current, custom) => {
            let ppp = ui.ctx().pixels_per_point();
            let (cells, button) = preset_cells(rect, WIDTHS.len(), 40.0);
            let mut clicked = None;
            for (i, (width, cell)) in WIDTHS.iter().zip(cells).enumerate() {
                let id = id.with(i);
                let button = cell.shrink2(vec2(3.0, 0.0));
                let response = clickable(ui, id, button);
                let t = hover(ui, id, &response);
                let chosen = ui.ctx().animate_bool_with_time(
                    id.with("chosen"),
                    width == current,
                    CHOICE_TIME,
                );
                let drawn = button.translate(shift);
                let rest = lerp_color(SURFACE, SURFACE_HOVER, t);
                painter.rect_filled(drawn, 8.0, lerp_color(rest, ACCENT, chosen));
                let stroke = Stroke::new(
                    (width / ppp).clamp(1.0, 14.0),
                    lerp_color(TEXT_MUTED, Color32::WHITE, chosen.max(t)),
                );
                let half = 10.0;
                painter.line_segment(
                    [
                        drawn.center() - vec2(half, 0.0),
                        drawn.center() + vec2(half, 0.0),
                    ],
                    stroke,
                );
                if response.clicked() {
                    clicked = Some(SettingsAction::SetWidth(*width));
                    *editor = None;
                }
            }
            let open = matches!(
                editor,
                Some(Editor {
                    draft: Draft::Width { .. },
                    ..
                })
            );
            let in_use = *custom == Some(*current) && !WIDTHS.contains(current);
            let response = editor_button(
                ui,
                painter,
                id.with("editor"),
                button,
                shift,
                open || in_use,
                |p, c, ink| picker::paint_slider_icon(p, c, 1.0, ink),
            );
            if response.clicked() {
                *editor = (!open).then(|| Editor {
                    draft: Draft::Width {
                        width: custom.unwrap_or(*current),
                        touched: false,
                    },
                    button,
                    row: rect,
                });
                if !open && let Some(width) = custom {
                    clicked = Some(SettingsAction::SetWidth(*width));
                }
            }
            clicked
        }
        Control::Preview(style) => {
            paint_preview(painter, ui.ctx().pixels_per_point(), drawn, *style);
            None
        }
    }
}

/// A value that eases towards `target`, kept in egui's memory under `id`.
fn tween(ui: &egui::Ui, id: Id, target: f32, now: f64, duration: f32) -> f32 {
    let (value, busy) = ui.data_mut(|d| {
        let tween = d.get_temp_mut_or_insert_with(id, || Tween::new(target));
        if tween.target() != target {
            tween.set(target, now, duration);
        }
        (tween.value(now), tween.is_animating(now))
    });
    if busy {
        ui.ctx().request_repaint();
    }
    value
}

/// A made-up capture (a heading, lines of text, a picture), framed like a
/// selection, with a box around its heading and an arrow pointing at it,
/// drawn the way the overlay draws drawings.
fn paint_preview(painter: &Painter, ppp: f32, rect: Rect, style: Style) {
    painter.rect_filled(rect, 10.0, SURFACE);
    let inner = rect.shrink2(vec2(28.0, 24.0));

    let heading = Rect::from_min_size(inner.min + vec2(0.0, 4.0), vec2(inner.width() * 0.34, 12.0));
    painter.rect_filled(heading, 3.0, MOCK_INK);
    for (i, share) in [0.52, 0.46, 0.5, 0.3].iter().enumerate() {
        let line = Rect::from_min_size(
            pos2(inner.left(), heading.bottom() + 16.0 + i as f32 * 15.0),
            vec2(inner.width() * share, 7.0),
        );
        painter.rect_filled(line, 3.0, MOCK_FAINT);
    }
    let picture = Rect::from_min_max(
        pos2(inner.left() + inner.width() * 0.62, inner.top()),
        inner.right_bottom(),
    );
    painter.rect_filled(picture, 6.0, MOCK_FAINT);
    painter.add(Shape::convex_polygon(
        vec![
            picture.left_bottom() + vec2(10.0, -10.0),
            picture.center_bottom() + vec2(-6.0, -40.0),
            picture.center_bottom() + vec2(18.0, -10.0),
        ],
        MOCK_INK,
        Stroke::NONE,
    ));
    painter.circle_filled(picture.right_top() + vec2(-24.0, 22.0), 8.0, MOCK_INK);
    paint_corners(
        painter,
        rect.shrink(8.0),
        12.0,
        Stroke::new(1.5, TEXT.gamma_multiply(0.35)),
    );

    // The drawings live in physical pixels; build them there, draw in points.
    let width = style.width / ppp;
    let stroke = Stroke::new(width, style.color);
    painter.rect_stroke(
        heading.expand2(vec2(8.0, 7.0)),
        2.0,
        stroke,
        egui::StrokeKind::Middle,
    );
    let to_px = |p: Pos2| pos2(p.x * ppp, p.y * ppp);
    let to_pt = |p: Pos2| pos2(p.x / ppp, p.y / ppp);
    let tip = heading.right_center() + vec2(16.0, 2.0);
    let tail = pos2(picture.left() - 22.0, inner.bottom() - 4.0);
    let mut arrow = Annotation::new(Drawn::Arrow(to_px(tail), to_px(tip)), style);
    arrow.bend = Some(to_px(pos2(
        lerp(tip.x..=tail.x, 0.15),
        lerp(tip.y..=tail.y, 0.8),
    )));
    let shaft: Vec<Pos2> = arrow.shaft().into_iter().map(to_pt).collect();
    painter.add(Shape::line(shaft, stroke));
    if let Some(head) = arrow.head() {
        painter.add(Shape::convex_polygon(
            head.map(to_pt).to_vec(),
            style.color,
            Stroke::new(width * 0.5, style.color),
        ));
    }
}

/// The app icon, drawn: a purple tile with white capture corners and a spark.
fn paint_app_icon(painter: &Painter, rect: Rect) {
    let s = rect.width();
    let radius = s * 0.24;
    // A top-to-bottom gradient: the tile drawn once per pixel row, clipped to
    // that row, so the rounded corners keep their smooth edges.
    let ppp = painter.pixels_per_point();
    let (first, last) = (
        (rect.top() * ppp).floor() as i32,
        (rect.bottom() * ppp).ceil() as i32,
    );
    for y in first..last {
        let band = Rect::from_x_y_ranges(
            (rect.left() - 1.0)..=(rect.right() + 1.0),
            (y as f32 / ppp)..=((y + 1) as f32 / ppp),
        );
        let t = (((y as f32 + 0.5) / ppp - rect.top()) / s).clamp(0.0, 1.0);
        let color = if t < 0.5 {
            lerp_color(ICON_TOP, ACCENT, t * 2.0)
        } else {
            lerp_color(ACCENT, ACCENT_DEEP, t * 2.0 - 1.0)
        };
        painter
            .with_clip_rect(band.intersect(painter.clip_rect()))
            .rect_filled(rect, radius, color);
    }
    let stroke = Stroke::new((s * 0.075).max(1.4), Color32::WHITE);
    let inset = s * 0.24;
    let arm = s * 0.17;
    let box_ = rect.shrink(inset);
    for (corner, dx, dy) in [
        (box_.left_top(), 1.0, 1.0),
        (box_.right_top(), -1.0, 1.0),
        (box_.right_bottom(), -1.0, -1.0),
        (box_.left_bottom(), 1.0, -1.0),
    ] {
        painter.add(Shape::line(
            vec![
                corner + vec2(dx * arm, 0.0),
                corner,
                corner + vec2(0.0, dy * arm),
            ],
            stroke,
        ));
    }
    if s >= 32.0 {
        let c = rect.center();
        let (long, short) = (s * 0.11, s * 0.03);
        painter.add(Shape::convex_polygon(
            vec![
                c + vec2(0.0, -long),
                c + vec2(short, -short),
                c + vec2(long, 0.0),
                c + vec2(short, short),
                c + vec2(0.0, long),
                c + vec2(-short, short),
                c + vec2(-long, 0.0),
                c + vec2(-short, -short),
            ],
            Color32::WHITE,
            Stroke::NONE,
        ));
    } else {
        painter.circle_filled(rect.center(), s * 0.07, Color32::WHITE);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotation::{Custom, MAX_WIDTH, PALETTE, Style, WIDTHS};
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    fn model() -> SettingsModel {
        SettingsModel {
            autostart: false,
            snipping_conflict: true,
            start_mode: None,
            show_hints: true,
            style: Style::default(),
            remember_style: true,
            save_dir: r"C:\Users\me\Pictures\Screenshots".into(),
            save_dir_is_default: true,
            copy_on_save: false,
            version: "1.2.3".into(),
            custom: Custom::default(),
            palette: Palette::default(),
        }
    }

    struct Harness {
        ctx: egui::Context,
        state: SettingsState,
        model: SettingsModel,
        time: f64,
        /// The texts drawn in the last frame.
        texts: Vec<String>,
    }

    impl Harness {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::fonts::font_definitions(None));
            Self {
                ctx,
                state: SettingsState::default(),
                model: model(),
                time: 1.0,
                texts: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> Vec<SettingsAction> {
            self.time += 0.5;
            let input = RawInput {
                screen_rect: Some(screen()),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let (state, model, now) = (&mut self.state, &self.model, self.time);
            let output = self
                .ctx
                .run_ui(input, |ui| actions = settings_ui(ui, state, model, now));
            self.texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect();
            output.drop_without_applying_deltas();
            actions
        }

        fn click(&mut self, at: Pos2) -> Vec<SettingsAction> {
            self.frame(vec![Event::PointerMoved(at)]);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let mut actions = self.frame(vec![button(true)]);
            actions.extend(self.frame(vec![button(false)]));
            actions
        }

        fn right_click(&mut self, at: Pos2) -> Vec<SettingsAction> {
            self.frame(vec![Event::PointerMoved(at)]);
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let mut actions = self.frame(vec![button(true)]);
            actions.extend(self.frame(vec![button(false)]));
            actions
        }

        fn open(&mut self, section: Section) {
            self.click(sidebar(screen())[section as usize].1.center());
            assert_eq!(self.state.section(), section);
        }

        /// Where control `n` of the open section is.
        fn control(&self, n: usize) -> Rect {
            layout(screen(), &rows(self.state.section(), &self.model))[n].control
        }
    }

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0., 0.), vec2(WINDOW_SIZE[0], WINDOW_SIZE[1]))
    }

    #[test]
    fn it_opens_on_general() {
        assert_eq!(SettingsState::default().section(), Section::General);
    }

    #[test]
    fn the_sidebar_switches_sections() {
        let mut h = Harness::new();
        h.open(Section::Saving);
        h.open(Section::About);
    }

    #[test]
    fn the_autostart_switch_flips() {
        let mut h = Harness::new();
        let at = h.control(0).center();
        assert_eq!(h.click(at), vec![SettingsAction::SetAutostart(true)]);
    }

    #[test]
    fn the_snipping_conflict_can_be_fixed_and_is_hidden_once_fixed() {
        let mut h = Harness::new();
        let at = h.control(1).center();
        assert_eq!(h.click(at), vec![SettingsAction::FixSnipping]);
        h.model.snipping_conflict = false;
        let row = &rows(Section::General, &h.model)[1];
        assert!(matches!(row.control, Control::Status(_)));
    }

    #[test]
    fn the_start_mode_is_a_segmented_choice() {
        let mut h = Harness::new();
        h.open(Section::Capture);
        let seg = segments(h.control(0), 4);
        assert_eq!(
            h.click(seg[2].center()),
            vec![SettingsAction::SetStartMode(Some(CaptureMode::Screen))]
        );
        assert_eq!(
            h.click(seg[0].center()),
            vec![SettingsAction::SetStartMode(None)]
        );
    }

    #[test]
    fn drawing_defaults_pick_a_color_and_a_width() {
        let mut h = Harness::new();
        h.open(Section::Drawing);
        let (colors, _) = color_cells(h.control(0), PALETTE.len());
        assert_eq!(
            h.click(colors[4].center()),
            vec![SettingsAction::SetColor(PALETTE[4])]
        );
        let (widths, _) = preset_cells(h.control(1), WIDTHS.len(), 40.0);
        assert_eq!(
            h.click(widths[2].center()),
            vec![SettingsAction::SetWidth(WIDTHS[2])]
        );
    }

    fn color_picker(h: &Harness) -> (Rect, crate::picker::ColorLayout) {
        let (_, button) = color_cells(h.control(0), PALETTE.len());
        let (_, area) = crate::picker::floating(button, crate::picker::COLOR_HEIGHT, screen());
        (button, crate::picker::color_layout(area))
    }

    #[test]
    fn the_color_picker_button_makes_the_custom_color() {
        let mut h = Harness::new();
        h.open(Section::Drawing);
        let (button, picker) = color_picker(&h);
        // No custom color yet: opening changes nothing.
        assert_eq!(h.click(button.center()), vec![]);
        assert_eq!(
            h.click(picker.square.left_top()),
            vec![SettingsAction::SetCustomColor(egui::Color32::WHITE)]
        );
        // The button again, or a click away, closes it.
        assert_eq!(h.click(button.center()), vec![]);
        assert_eq!(h.click(picker.square.left_top()), vec![]);
        h.click(button.center());
        assert_eq!(h.click(pos2(300., 560.)), vec![]);
        assert_eq!(h.click(picker.square.left_top()), vec![]);
    }

    #[test]
    fn the_custom_color_button_draws_with_it_and_swatches_stay_built_in() {
        let mut h = Harness::new();
        let teal = egui::Color32::from_rgb(20, 184, 166);
        h.model.custom.set_color(teal);
        h.open(Section::Drawing);
        let (button, _) = color_picker(&h);
        assert_eq!(
            h.click(button.center()),
            vec![SettingsAction::SetColor(teal)]
        );
        let (swatches, _) = color_cells(h.control(0), PALETTE.len());
        assert_eq!(
            h.click(swatches[5].center()),
            vec![SettingsAction::SetColor(PALETTE[5])]
        );
    }

    #[test]
    fn a_recent_color_in_the_picker_becomes_the_custom_color() {
        let mut h = Harness::new();
        let teal = egui::Color32::from_rgb(20, 184, 166);
        h.model.custom.remember(teal);
        h.open(Section::Drawing);
        let (button, picker) = color_picker(&h);
        h.click(button.center());
        assert_eq!(
            h.click(picker.recent[0].center()),
            vec![SettingsAction::SetCustomColor(teal)]
        );
        assert_eq!(h.click(picker.recent[1].center()), vec![]);
    }

    fn palette_picker(tile: Rect) -> crate::picker::ColorLayout {
        let (_, area) = crate::picker::floating(tile, crate::picker::COLOR_HEIGHT, screen());
        crate::picker::color_layout(area)
    }

    #[test]
    fn the_drawing_colors_follow_the_palette() {
        let mut h = Harness::new();
        let pink = egui::Color32::from_rgb(236, 72, 153);
        h.model.palette = Palette::from_rgb(&[[20, 184, 166], [236, 72, 153]]).unwrap();
        h.open(Section::Drawing);
        let (cells, _) = color_cells(h.control(0), 2);
        assert_eq!(
            h.click(cells[1].center()),
            vec![SettingsAction::SetColor(pink)]
        );
        // Many colors go on two lines, still beside the row's text.
        h.model.palette = Palette::from_rgb(&[[9, 9, 9]; 20]).unwrap();
        let control = h.control(0);
        let (cells, button) = color_cells(control, 20);
        assert_eq!(cells[12].top(), cells[0].bottom());
        assert!(control.contains_rect(cells[19]) && control.contains(button.center()));
    }

    #[test]
    fn a_palette_color_is_changed_with_the_picker() {
        let mut h = Harness::new();
        h.open(Section::Colors);
        let grid = palette_grid(h.control(0), PALETTE.len());
        assert_eq!(h.click(grid.tiles[2].center()), vec![]);
        let picker = palette_picker(grid.tiles[2]);
        assert_eq!(
            h.click(picker.square.left_top()),
            vec![SettingsAction::SetPaletteColor(2, egui::Color32::WHITE)]
        );
    }

    #[test]
    fn palette_colors_are_added_and_removed() {
        let mut h = Harness::new();
        h.open(Section::Colors);
        let grid = palette_grid(h.control(0), PALETTE.len());
        let added = h.click(grid.add.unwrap().center());
        assert!(matches!(added[..], [SettingsAction::AddPaletteColor(_)]));
        // The badge shows on hover, in the tile's corner.
        let badge = grid.tiles[4].right_top() + vec2(-3.0, 3.0);
        assert_eq!(h.click(badge), vec![SettingsAction::RemovePaletteColor(4)]);
        // The last color can't go.
        h.model.palette = Palette::from_rgb(&[[1, 2, 3]]).unwrap();
        let grid = palette_grid(h.control(0), 1);
        let badge = grid.tiles[0].right_top() + vec2(-3.0, 3.0);
        assert!(
            !h.click(badge)
                .contains(&SettingsAction::RemovePaletteColor(0))
        );
    }

    #[test]
    fn a_full_palette_has_no_add_tile_and_warns_when_crowded() {
        let mut h = Harness::new();
        h.open(Section::Colors);
        h.frame(vec![]);
        assert!(h.texts.iter().any(|t| t.starts_with("8 of up to 24")));
        h.model.palette = Palette::from_rgb(&[[9, 9, 9]; 13]).unwrap();
        h.frame(vec![]);
        assert!(h.texts.iter().any(|t| t.contains("may not fit")));
        assert!(palette_grid(h.control(0), 24).add.is_none());
        assert!(palette_grid(h.control(0), 23).add.is_some());
    }

    #[test]
    fn the_palette_resets_only_when_changed() {
        let mut h = Harness::new();
        h.open(Section::Colors);
        let reset = segments(h.control(1), 1)[0].center();
        assert_eq!(h.click(reset), vec![]);
        h.model.palette = Palette::from_rgb(&[[1, 2, 3]]).unwrap();
        let reset = segments(h.control(1), 1)[0].center();
        assert_eq!(h.click(reset), vec![SettingsAction::ResetPalette]);
    }

    #[test]
    fn the_width_slider_button_makes_the_custom_width() {
        let mut h = Harness::new();
        h.open(Section::Drawing);
        let (_, button) = preset_cells(h.control(1), WIDTHS.len(), 40.0);
        h.click(button.center());
        let (_, area) = crate::picker::floating(button, crate::picker::WIDTH_HEIGHT, screen());
        let slider = crate::picker::width_layout(area);
        assert_eq!(
            h.click(slider.track.right_center()),
            vec![SettingsAction::SetCustomWidth(MAX_WIDTH)]
        );
    }

    #[test]
    fn right_clicking_a_color_does_nothing() {
        let mut h = Harness::new();
        h.open(Section::Drawing);
        let (swatches, _) = color_cells(h.control(0), PALETTE.len());
        assert_eq!(h.right_click(swatches[3].center()), vec![]);
        assert_eq!(h.state.editor, None);
    }

    #[test]
    fn saving_has_folder_buttons_and_the_copy_switch() {
        let mut h = Harness::new();
        h.open(Section::Saving);
        let buttons = segments(h.control(0), 3);
        assert_eq!(
            h.click(buttons[0].center()),
            vec![SettingsAction::ChooseSaveFolder]
        );
        assert_eq!(
            h.click(buttons[1].center()),
            vec![SettingsAction::OpenSaveFolder]
        );
        let at = h.control(1).center();
        assert_eq!(h.click(at), vec![SettingsAction::SetCopyOnSave(true)]);
    }

    #[test]
    fn the_title_bar_closes_minimizes_and_drags() {
        let mut h = Harness::new();
        let bar = title_bar(screen());
        assert_eq!(h.click(bar.close.center()), vec![SettingsAction::Close]);
        assert_eq!(
            h.click(bar.minimize.center()),
            vec![SettingsAction::Minimize]
        );
        let at = bar.drag.center();
        h.frame(vec![Event::PointerMoved(at)]);
        let press = Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(h.frame(vec![press]), vec![SettingsAction::DragWindow]);
    }

    #[test]
    fn about_links_to_the_author_and_the_code() {
        let mut h = Harness::new();
        h.open(Section::About);
        let (profile, code) = (h.control(0).center(), h.control(1).center());
        assert_eq!(
            h.click(profile),
            vec![SettingsAction::OpenLink(
                "https://github.com/eduardoschelive"
            )]
        );
        assert_eq!(
            h.click(code),
            vec![SettingsAction::OpenLink(
                "https://github.com/eduardoschelive/printai"
            )]
        );
    }

    #[test]
    fn every_control_fits_in_the_window() {
        let model = model();
        for section in Section::ALL {
            for row in layout(screen(), &rows(section, &model)) {
                assert!(
                    screen().contains_rect(row.rect),
                    "{section:?} row off screen"
                );
                assert!(
                    row.rect.contains_rect(row.control),
                    "{section:?} control outside its row"
                );
            }
        }
    }
}
