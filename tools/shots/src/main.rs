//! Renders the README's pictures from printaí's own UI code, headless: the
//! capture overlay over a made-up desktop, the color picker, two settings
//! screens and the tray menu. Run from the repository root:
//!
//!     cargo run -p printai-shots --release
//!
//! The UI font is Segoe UI, as on Windows, read from `C:\Windows\Fonts`
//! through WSL (or `PRINTAI_UI_FONT`); without it egui's own font is used.

mod raster;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use printai_editor::annotation::{Custom, PALETTE, Palette, Style, Tool};
use printai_editor::desktop::Desktop;
use printai_editor::edit_bar::{Popover, Toolbar, edit_bar, popover_layout};
use printai_editor::keys::Keymap;
use printai_editor::menu_ui::{MenuState, items, menu_layout, menu_ui};
use printai_editor::options::{EnterAction, ImageFormat};
use printai_editor::overlay_ui::{CaptureMode, OverlayState, OverlayView, overlay_ui};
use printai_editor::settings_ui::{
    Section, SettingsModel, SettingsState, WINDOW_SIZE, settings_ui, sidebar,
};
use printai_editor::toast_ui::{Notice, ToastState, text_width, toast_size, toast_ui};
use raster::{Canvas, Renderer};
use std::path::{Path, PathBuf};

/// The made-up screen, in points, and how many pixels a point is.
const SCREEN: egui::Vec2 = egui::vec2(1280.0, 800.0);
const PPP: f32 = 1.5;

fn main() {
    let out = PathBuf::from("assets/readme");
    if let Err(e) = std::fs::create_dir_all(&out)
        .map_err(|e| e.to_string())
        .and_then(|()| run(&out))
    {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run(out: &Path) -> Result<(), String> {
    let font = ui_font();
    let font = font.as_deref();
    let desktop = mock_desktop(font);

    capture_scene(&desktop, font, Shot::Capture)?.save(&out.join("capture.png"))?;
    for (shot, name) in [
        (Shot::Recording { paused: false }, "recording.png"),
        (Shot::Recording { paused: true }, "recording-paused.png"),
    ] {
        let canvas = capture_scene(&desktop, font, shot)?;
        if let Some(dir) = std::env::var_os("PRINTAI_SHOTS_FULL") {
            canvas.save(&PathBuf::from(dir).join(name))?;
        }
        canvas.crop(bar_crop()).save(&out.join(name))?;
    }
    let (picker, crop) = (capture_scene(&desktop, font, Shot::Picker)?, picker_crop());
    picker.crop(crop).save(&out.join("color-picker.png"))?;
    settings_scene(font, Section::Toolbar)?.save(&out.join("settings-toolbar.png"))?;
    settings_scene(font, Section::Colors)?.save(&out.join("settings-colors.png"))?;
    menu_scene(font).save(&out.join("tray-menu.png"))?;
    if let Some(dir) = std::env::var_os("PRINTAI_SHOTS_FULL") {
        let notices = [
            ("copied", Notice::Copied),
            (
                "saved",
                Notice::Saved {
                    file: "printai-2026-12-23_08-40-00.png".into(),
                    copied: false,
                },
            ),
            ("failed", Notice::Failed("Couldn't save the screenshot")),
        ];
        for (name, notice) in notices {
            toast_scene(font, notice)
                .save(&PathBuf::from(&dir).join(format!("toast-{name}.png")))?;
        }
        for section in Section::ALL {
            let name = format!("settings-{section:?}.png").to_lowercase();
            settings_scene(font, section)?.save(&PathBuf::from(&dir).join(name))?;
        }
    }
    println!("pictures written to {}", out.display());
    Ok(())
}

fn ui_font() -> Option<Vec<u8>> {
    let path = std::env::var_os("PRINTAI_UI_FONT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/mnt/c/Windows/Fonts/segoeui.ttf"));
    std::fs::read(&path).ok()
}

// ---------------------------------------------------------------------------
// The made-up desktop: a wallpaper and a project app with a launch checklist.

const INK: Color32 = Color32::from_rgb(15, 23, 42);
const MUTED: Color32 = Color32::from_rgb(100, 116, 139);
const LINE: Color32 = Color32::from_rgb(226, 232, 240);
const SOFT: Color32 = Color32::from_rgb(248, 250, 252);
const BLUE: Color32 = Color32::from_rgb(37, 99, 235);

/// The app's window, its task rows and its buttons, in points.
const WINDOW: Rect = Rect {
    min: pos2(150.0, 64.0),
    max: pos2(1130.0, 716.0),
};
const ROWS_TOP: f32 = 204.0;
const ROW: f32 = 56.0;
const TASKS: [(&str, &str, &str); 5] = [
    ("Write the release notes", "Done", "AM"),
    ("Update the screenshots", "In review", "JR"),
    ("Run the smoke tests", "In review", "LS"),
    ("Tag version 2.4", "To do", "AM"),
    ("Announce it in the newsletter", "To do", "TK"),
];

fn row_y(i: usize) -> f32 {
    ROWS_TOP + i as f32 * ROW + ROW / 2.0
}

fn mock_desktop(font: Option<&[u8]>) -> Canvas {
    let mut r = Renderer::new(SCREEN, PPP, font);
    let mut paint = |ui: &mut egui::Ui| {
        let p = ui.painter();
        wallpaper(p, Rect::from_min_size(Pos2::ZERO, SCREEN));
        app_window(p);
    };
    r.frame(0.0, vec![], &mut paint);
    let output = r.frame(0.1, vec![], &mut paint);
    r.paint(output)
}

fn wallpaper(p: &egui::Painter, rect: Rect) {
    let mut mesh = egui::epaint::Mesh::default();
    let corners = [
        (rect.left_top(), Color32::from_rgb(49, 46, 129)),
        (rect.right_top(), Color32::from_rgb(76, 29, 149)),
        (rect.right_bottom(), Color32::from_rgb(14, 116, 144)),
        (rect.left_bottom(), Color32::from_rgb(30, 58, 138)),
    ];
    for (pos, color) in corners {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

fn text(p: &egui::Painter, at: Pos2, align: Align2, s: &str, size: f32, color: Color32) -> Rect {
    p.text(at, align, s, FontId::proportional(size), color)
}

fn app_window(p: &egui::Painter) {
    let w = WINDOW;
    p.add(
        egui::epaint::Shadow {
            offset: [0, 18],
            blur: 48,
            spread: 0,
            color: Color32::from_black_alpha(110),
        }
        .as_shape(w, 10),
    );
    p.rect_filled(w, 10.0, Color32::WHITE);

    // Title bar.
    let title = Rect::from_min_size(w.min, vec2(w.width(), 44.0));
    p.rect_filled(
        title,
        CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        },
        SOFT,
    );
    p.hline(w.x_range(), title.bottom(), Stroke::new(1.0, LINE));
    p.circle_filled(pos2(w.left() + 22.0, title.center().y), 7.0, BLUE);
    text(
        p,
        pos2(w.left() + 38.0, title.center().y),
        Align2::LEFT_CENTER,
        "Northwind",
        14.0,
        INK,
    );
    let glyph = Stroke::new(1.2, MUTED);
    let cy = title.center().y;
    let x = w.right() - 110.0;
    p.hline(x..=x + 10.0, cy, glyph);
    p.rect_stroke(
        Rect::from_center_size(pos2(x + 46.0, cy), vec2(10.0, 10.0)),
        1.0,
        glyph,
        StrokeKind::Inside,
    );
    let c = pos2(x + 86.0, cy);
    p.line_segment([c - vec2(5.0, 5.0), c + vec2(5.0, 5.0)], glyph);
    p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], glyph);

    // Sidebar.
    let side = Rect::from_min_max(
        pos2(w.left(), title.bottom()),
        pos2(w.left() + 210.0, w.bottom()),
    );
    p.rect_filled(
        side,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 0,
        },
        SOFT,
    );
    p.vline(side.right(), side.y_range(), Stroke::new(1.0, LINE));
    for (i, name) in ["Overview", "Launch", "Tasks", "Team", "Settings"]
        .iter()
        .enumerate()
    {
        let item = Rect::from_min_size(
            pos2(side.left() + 12.0, side.top() + 16.0 + i as f32 * 40.0),
            vec2(side.width() - 24.0, 34.0),
        );
        let on = i == 1;
        if on {
            p.rect_filled(item, 8.0, Color32::from_rgb(219, 234, 254));
        }
        let ink = if on { BLUE } else { MUTED };
        p.rect_stroke(
            Rect::from_center_size(pos2(item.left() + 20.0, item.center().y), vec2(14.0, 14.0)),
            3.0,
            Stroke::new(1.6, ink),
            StrokeKind::Inside,
        );
        text(
            p,
            pos2(item.left() + 38.0, item.center().y),
            Align2::LEFT_CENTER,
            name,
            14.0,
            if on { BLUE } else { INK },
        );
    }

    // Heading and search.
    let left = side.right() + 26.0;
    let right = w.right() - 26.0;
    text(
        p,
        pos2(left, 122.0),
        Align2::LEFT_TOP,
        "Launch checklist",
        26.0,
        INK,
    );
    text(
        p,
        pos2(left, 160.0),
        Align2::LEFT_TOP,
        "Version 2.4  ·  due Friday",
        14.0,
        MUTED,
    );
    let search = Rect::from_min_max(pos2(right - 220.0, 124.0), pos2(right, 158.0));
    p.rect(
        search,
        8.0,
        Color32::WHITE,
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    p.circle_stroke(
        pos2(search.left() + 18.0, search.center().y - 1.0),
        5.0,
        Stroke::new(1.4, MUTED),
    );
    text(
        p,
        pos2(search.left() + 32.0, search.center().y),
        Align2::LEFT_CENTER,
        "Search tasks",
        14.0,
        Color32::from_rgb(148, 163, 184),
    );

    // Tasks.
    for (i, (name, status, who)) in TASKS.iter().enumerate() {
        let y = row_y(i);
        p.hline(left..=right, y - ROW / 2.0, Stroke::new(1.0, LINE));
        let done = *status == "Done";
        let check = Rect::from_center_size(pos2(left + 10.0, y), vec2(18.0, 18.0));
        if done {
            p.rect_filled(check, 4.0, BLUE);
            let s = Stroke::new(2.0, Color32::WHITE);
            p.line_segment(
                [
                    check.center() + vec2(-4.5, 0.0),
                    check.center() + vec2(-1.0, 3.5),
                ],
                s,
            );
            p.line_segment(
                [
                    check.center() + vec2(-1.0, 3.5),
                    check.center() + vec2(5.0, -3.5),
                ],
                s,
            );
        } else {
            p.rect_stroke(
                check,
                4.0,
                Stroke::new(1.5, Color32::from_rgb(148, 163, 184)),
                StrokeKind::Inside,
            );
        }
        text(
            p,
            pos2(left + 32.0, y),
            Align2::LEFT_CENTER,
            name,
            15.0,
            if done { MUTED } else { INK },
        );
        let (fill, ink) = match *status {
            "Done" => (
                Color32::from_rgb(220, 252, 231),
                Color32::from_rgb(22, 101, 52),
            ),
            "In review" => (
                Color32::from_rgb(254, 243, 199),
                Color32::from_rgb(146, 64, 14),
            ),
            _ => (
                Color32::from_rgb(241, 245, 249),
                Color32::from_rgb(71, 85, 105),
            ),
        };
        let pill = Rect::from_center_size(pos2(right - 50.0, y), vec2(88.0, 26.0));
        p.rect_filled(pill, 13.0, fill);
        text(p, pill.center(), Align2::CENTER_CENTER, status, 13.0, ink);
        let avatar = pos2(right - 130.0, y);
        p.circle_filled(avatar, 14.0, Color32::from_rgb(224, 231, 255));
        text(
            p,
            avatar,
            Align2::CENTER_CENTER,
            who,
            11.5,
            Color32::from_rgb(55, 48, 163),
        );
    }
    p.hline(
        left..=right,
        row_y(TASKS.len() - 1) + ROW / 2.0,
        Stroke::new(1.0, LINE),
    );

    // Buttons.
    let publish = Rect::from_min_max(pos2(right - 136.0, 626.0), pos2(right, 662.0));
    let draft = Rect::from_min_max(
        pos2(publish.left() - 116.0, 626.0),
        pos2(publish.left() - 10.0, 662.0),
    );
    p.rect(
        draft,
        8.0,
        Color32::WHITE,
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    text(
        p,
        draft.center(),
        Align2::CENTER_CENTER,
        "Save draft",
        14.0,
        INK,
    );
    p.rect_filled(publish, 8.0, BLUE);
    text(
        p,
        publish.center(),
        Align2::CENTER_CENTER,
        "Publish release",
        14.0,
        Color32::WHITE,
    );
}

// ---------------------------------------------------------------------------
// The capture overlay.

/// The selection, in points.
fn selection() -> Rect {
    Rect::from_min_max(pos2(372.0, 104.0), pos2(1118.0, 690.0))
}

fn px(p: Pos2) -> Pos2 {
    (p.to_vec2() * PPP).to_pos2()
}

/// Draws the README's annotations: three numbered steps and a box.
fn annotate(desk: &mut Desktop) {
    let move_to = |desk: &mut Desktop, p: Pos2| desk.pointer_moved(0, Some(px(p)));
    let sel = selection();
    move_to(desk, sel.min);
    desk.press(px(sel.min));
    move_to(desk, sel.max);
    desk.release(px(sel.max));

    // The box around the two tasks in review.
    let right = WINDOW.right() - 26.0;
    desk.set_tool(Tool::Rect);
    desk.set_style(Style {
        color: PALETTE[1],
        width: 4.0,
    });
    let (a, b) = (
        pos2(right - 100.0, row_y(1) - 20.0),
        pos2(right + 6.0, row_y(2) + 20.0),
    );
    move_to(desk, a);
    desk.press(px(a));
    move_to(desk, b);
    desk.release(px(b));

    desk.set_tool(Tool::Step);
    desk.set_style(Style {
        color: PALETTE[0],
        width: 6.0,
    });
    let steps = [
        (pos2(640.0, row_y(1)), "Wait for these two"),
        (pos2(640.0, row_y(3)), "Then tag the version"),
        (pos2(640.0, 644.0), "And ship it"),
    ];
    for (at, explanation) in steps {
        move_to(desk, at);
        desk.press(px(at));
        desk.release(px(at));
        if let Some(text) = desk.editing_text_mut() {
            text.push_str(explanation);
        }
    }
    desk.commit_text();
    desk.pointer_moved(0, None);
}

/// Which capture picture to draw.
#[derive(Clone, Copy, PartialEq)]
enum Shot {
    Capture,
    /// With the color popover and its picker open.
    Picker,
    /// While recording (the bar and the timer).
    Recording {
        paused: bool,
    },
}

fn capture_scene(desktop: &Canvas, font: Option<&[u8]>, shot: Shot) -> Result<Canvas, String> {
    let picker = shot == Shot::Picker;
    let mut r = Renderer::new(SCREEN, PPP, font);
    let (w, h) = (desktop.width, desktop.height);
    let rgba = desktop.to_rgba();
    let image =
        image::RgbaImage::from_raw(w as u32, h as u32, rgba.clone()).ok_or("bad desktop")?;
    let blurred = printai_editor::blur::blurred_thumbnail(&image, 16);
    let capture = r.ctx.load_texture(
        "capture",
        egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba),
        egui::TextureOptions::NEAREST,
    );
    let blurred = r.ctx.load_texture(
        "blurred",
        egui::ColorImage::from_rgba_unmultiplied(
            [blurred.width() as usize, blurred.height() as usize],
            blurred.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    );

    let monitor = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
    let mut desk = Desktop::new(vec![monitor], CaptureMode::Area, None);
    desk.set_show_hints(true);
    desk.set_palette(Palette::default());
    desk.set_toolbar(Toolbar::default());
    annotate(&mut desk);
    if let Shot::Recording { paused } = shot {
        desk.set_recording(Some(printai_editor::desktop::Recording {
            monitor: 0,
            paused,
            elapsed: std::time::Duration::from_secs(7),
            format: printai_editor::recording::compose::OutputFormat::Gif,
        }));
        desk.set_tool(Tool::Move);
    }
    if picker {
        let mut custom = Custom::default();
        custom.set_recent_parts(&[
            [20, 184, 166],
            [236, 72, 153],
            [245, 158, 11],
            [99, 102, 241],
            [14, 165, 233],
        ]);
        custom.set_color(Color32::from_rgb(20, 184, 166));
        desk.set_custom(custom);
        desk.set_color(Color32::from_rgb(20, 184, 166));
    }

    let view = OverlayView {
        capture: capture.id(),
        blurred: blurred.id(),
        image_size: [w as u32, h as u32],
        view_px: [w as u32, h as u32],
        monitor: 0,
        origin: Pos2::ZERO,
    };
    let mut state = OverlayState::default();
    let mut frame = |r: &mut Renderer, dt: f64, events: Vec<egui::Event>| {
        let now = r.time + dt;
        r.frame(dt, events, |ui| {
            overlay_ui(ui, &mut state, &mut desk, &view, now);
        })
    };
    for _ in 0..4 {
        frame(&mut r, 0.1, vec![]);
    }
    if picker {
        let bar = edit_bar(selection(), r.screen, &Toolbar::default());
        let color = bar
            .rect(printai_editor::edit_bar::BarButton::Color)
            .ok_or("no color button")?
            .center();
        click(&mut r, &mut frame, color);
        let popover = popover_layout(Popover::Color, PALETTE.len(), &bar, r.screen, false);
        click(&mut r, &mut frame, popover.editor_button.center());
        let rest = popover_layout(Popover::Color, PALETTE.len(), &bar, r.screen, true).panel;
        frame(
            &mut r,
            0.05,
            vec![egui::Event::PointerMoved(
                rest.right_bottom() + vec2(30.0, 30.0),
            )],
        );
    }
    for _ in 0..3 {
        frame(&mut r, 0.5, vec![]);
    }
    let output = frame(&mut r, 1.0, vec![]);
    Ok(r.paint(output))
}

fn click(
    r: &mut Renderer,
    frame: &mut impl FnMut(&mut Renderer, f64, Vec<egui::Event>) -> egui::FullOutput,
    at: Pos2,
) {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(r, 0.05, vec![egui::Event::PointerMoved(at)]);
    frame(r, 0.05, vec![button(true)]);
    frame(r, 0.05, vec![button(false)]);
}

/// The recording bar and the area's bottom.
fn bar_crop() -> [usize; 4] {
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    let bar = printai_editor::edit_bar::recording_bar(selection(), screen, &Toolbar::default());
    let area = bar.panel.expand2(vec2(24.0, 18.0)).intersect(screen);
    let at = |v: f32| (v * PPP).round().max(0.0) as usize;
    [
        at(area.left()),
        at(area.top()),
        at(area.width()),
        at(area.height()),
    ]
}

/// The part of the picker scene the README shows: the color popover with
/// its picker, and the bar under the selection.
fn picker_crop() -> [usize; 4] {
    let screen = Rect::from_min_size(Pos2::ZERO, SCREEN);
    let bar = edit_bar(selection(), screen, &Toolbar::default());
    let popover = popover_layout(Popover::Color, PALETTE.len(), &bar, screen, true).panel;
    let area = popover.union(bar.panel).expand(28.0).intersect(screen);
    let at = |v: f32| (v * PPP).round().max(0.0) as usize;
    [
        at(area.left()),
        at(area.top()),
        at(area.width()),
        at(area.height()),
    ]
}

// ---------------------------------------------------------------------------
// Settings and the tray menu.

fn model() -> SettingsModel {
    SettingsModel {
        autostart: true,
        snipping_conflict: false,
        start_mode: None,
        show_hints: true,
        style: Style::default(),
        remember_style: true,
        save_dir: "C:\\Users\\you\\Pictures\\Screenshots".into(),
        save_dir_is_default: true,
        copy_on_save: false,
        version: env!("CARGO_PKG_VERSION").into(),
        custom: Custom::default(),
        palette: Palette::from_rgb(&[
            [139, 92, 246],
            [239, 68, 68],
            [249, 115, 22],
            [250, 204, 21],
            [34, 197, 94],
            [20, 184, 166],
            [59, 130, 246],
            [236, 72, 153],
            [255, 255, 255],
            [17, 17, 17],
        ])
        .unwrap_or_default(),
        toolbar: {
            let mut toolbar = Toolbar::default();
            toolbar.set_shown(printai_editor::edit_bar::BarButton::Tool(Tool::Pen), false);
            toolbar.move_item(7, 1);
            toolbar
        },
        start_tool: Tool::Arrow,
        enter_action: EnterAction::Copy,
        tray_delay: 0,
        magnifier: true,
        format: ImageFormat::Png,
        file_name: printai_editor::options::DEFAULT_FILE_NAME.into(),
        file_name_example: "printai-2026-12-17_09-30-00.png".into(),
        keymap: Keymap::default(),
        record_format: printai_editor::options::RecordFormat::Auto,
        gif_limit: 10,
    }
}

fn settings_scene(font: Option<&[u8]>, section: Section) -> Result<Canvas, String> {
    let size = vec2(WINDOW_SIZE[0], WINDOW_SIZE[1]);
    let mut r = Renderer::new(size, PPP, font);
    let model = model();
    let mut state = SettingsState::default();
    let mut frame = |r: &mut Renderer, dt: f64, events: Vec<egui::Event>| {
        let now = r.time + dt;
        r.frame(dt, events, |ui| {
            settings_ui(ui, &mut state, &model, now);
        })
    };
    frame(&mut r, 0.1, vec![]);
    let item = sidebar(r.screen)[section as usize].1.center();
    click(&mut r, &mut frame, item);
    frame(&mut r, 0.05, vec![egui::Event::PointerGone]);
    for _ in 0..3 {
        frame(&mut r, 0.5, vec![]);
    }
    let output = frame(&mut r, 1.0, vec![]);
    let mut canvas = r.paint(output);
    canvas.round_corners(8.0 * PPP);
    Ok(canvas)
}

/// The note that a copy or save is done, fully shown.
fn toast_scene(font: Option<&[u8]>, notice: Notice) -> Canvas {
    let mut measure = Renderer::new(vec2(400.0, 60.0), PPP, font);
    let mut width = 0.0;
    measure.frame(0.1, vec![], |ui| width = text_width(ui.painter(), &notice));
    let size = toast_size(width);
    let mut r = Renderer::new(size, PPP, font);
    let mut state = ToastState::default();
    state.show(notice, 0.0);
    // egui settles the screen's size on the first frame.
    let mut frame = |r: &mut Renderer| {
        r.frame(0.5, vec![], |ui| {
            let _ = toast_ui(ui, &mut state, 1.0);
        })
    };
    frame(&mut r);
    let output = frame(&mut r);
    r.paint(output)
}

fn menu_scene(font: Option<&[u8]>) -> Canvas {
    let entries = items(false);
    let size = menu_layout(&entries).size;
    let mut r = Renderer::new(size, PPP, font);
    let mut state = MenuState::default();
    let hover = menu_layout(&entries).items[1].1.center();
    let mut frame = |r: &mut Renderer, dt: f64, events: Vec<egui::Event>| {
        r.frame(dt, events, |ui| {
            menu_ui(ui, &mut state, &entries);
        })
    };
    frame(&mut r, 0.1, vec![egui::Event::PointerMoved(hover)]);
    frame(&mut r, 0.5, vec![]);
    let output = frame(&mut r, 1.0, vec![]);
    let mut canvas = r.paint(output);
    canvas.round_corners(8.0 * PPP);
    canvas
}
