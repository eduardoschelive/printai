//! Plain-text settings: `key = value` lines in `config.txt`.

use printai_editor::annotation::{Custom, MAX_WIDTH, MIN_WIDTH, Palette, Tool};
use printai_editor::edit_bar::Toolbar;
use printai_editor::keys::Keymap;
use printai_editor::options::{
    DEFAULT_FILE_NAME, EnterAction, GIF_LIMITS, ImageFormat, RecordFormat, TRAY_DELAYS,
    file_name_problem,
};
use printai_editor::overlay_ui::CaptureMode;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// The user said no to turning off Snipping Tool's PrintScreen option.
    pub snipping_prompt_dismissed: bool,
    /// The last capture mode used; the overlay opens in it.
    pub capture_mode: CaptureMode,
    /// The last drawing color (RGB) and stroke width, reused next time.
    pub draw_color: Option<[u8; 3]>,
    pub draw_width: Option<f32>,
    /// The mode the overlay opens in; `None` means the last one used.
    pub start_mode: Option<CaptureMode>,
    /// Show the hint under the mode bar.
    pub show_hints: bool,
    /// Make the style last used the next default.
    pub remember_style: bool,
    /// Where Save writes; `None` means Pictures\Screenshots.
    pub save_dir: Option<PathBuf>,
    /// Save also copies to the clipboard.
    pub copy_on_save: bool,
    /// The user's own color and width, and the colors last made with the
    /// color picker.
    pub custom: Custom,
    /// The colors offered while drawing.
    pub palette: Palette,
    /// The editing bar's buttons and their order.
    pub toolbar: Toolbar,
    /// The tool a capture starts with.
    pub start_tool: Tool,
    /// What Enter does with the selection.
    pub enter_action: EnterAction,
    /// Seconds to wait before a capture started from the tray.
    pub tray_delay: u32,
    /// Show a magnifier by the cursor while selecting.
    pub magnifier: bool,
    /// The file format Save writes.
    pub format: ImageFormat,
    /// How saved files are named (see `options::DEFAULT_FILE_NAME`).
    pub file_name: String,
    /// The capture's shortcuts.
    pub keymap: Keymap,
    /// What a finished recording becomes.
    pub record_format: RecordFormat,
    /// The longest recording, in seconds, Auto keeps as GIF.
    pub gif_limit: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            snipping_prompt_dismissed: false,
            capture_mode: CaptureMode::default(),
            draw_color: None,
            draw_width: None,
            start_mode: None,
            show_hints: true,
            remember_style: true,
            save_dir: None,
            copy_on_save: false,
            custom: Custom::default(),
            palette: Palette::default(),
            toolbar: Toolbar::default(),
            start_tool: Tool::Move,
            enter_action: EnterAction::Copy,
            tray_delay: 0,
            magnifier: true,
            format: ImageFormat::Png,
            file_name: DEFAULT_FILE_NAME.to_owned(),
            keymap: Keymap::default(),
            record_format: RecordFormat::Auto,
            gif_limit: 10,
        }
    }
}

/// Parses `key = value` lines. Blank lines, `#` comments, unknown keys and
/// invalid values are ignored, so a damaged file falls back to defaults.
pub fn parse(text: &str) -> Config {
    let mut config = Config::default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "snipping_prompt_dismissed" => {
                if let Ok(on) = value.parse() {
                    config.snipping_prompt_dismissed = on;
                }
            }
            "draw_color" => {
                if let Some(rgb) = parse_hex_rgb(value) {
                    config.draw_color = Some(rgb);
                }
            }
            "draw_width" => {
                if let Ok(width) = value.parse::<f32>()
                    && width.is_finite()
                    && width > 0.0
                {
                    config.draw_width = Some(width);
                }
            }
            "capture_mode" => {
                if let Some(mode) = CaptureMode::from_key(value) {
                    config.capture_mode = mode;
                }
            }
            "start_mode" => {
                if value == "last" {
                    config.start_mode = None;
                } else if let Some(mode) = CaptureMode::from_key(value) {
                    config.start_mode = Some(mode);
                }
            }
            "show_hints" => {
                if let Ok(on) = value.parse() {
                    config.show_hints = on;
                }
            }
            "remember_style" => {
                if let Ok(on) = value.parse() {
                    config.remember_style = on;
                }
            }
            "save_dir" => {
                if !value.is_empty() {
                    config.save_dir = Some(PathBuf::from(value));
                }
            }
            "copy_on_save" => {
                if let Ok(on) = value.parse() {
                    config.copy_on_save = on;
                }
            }
            "colors" => {
                let colors: Option<Vec<[u8; 3]>> = value.split(',').map(parse_hex_rgb).collect();
                if let Some(palette) = colors.as_deref().and_then(Palette::from_rgb) {
                    config.palette = palette;
                }
            }
            "custom_color" => {
                if let Some(rgb) = parse_hex_rgb(value) {
                    config.custom.set_color_rgb(rgb);
                }
            }
            "custom_width" => {
                if let Ok(width) = value.parse::<f32>()
                    && (MIN_WIDTH..=MAX_WIDTH).contains(&width)
                {
                    config.custom.set_width(width);
                }
            }
            "toolbar" => config.toolbar = Toolbar::from_config(value),
            "keys" => config.keymap = Keymap::from_config(value),
            "record_format" => {
                if let Some(format) = RecordFormat::from_key(value) {
                    config.record_format = format;
                }
            }
            "gif_limit" => {
                if let Ok(seconds) = value.parse()
                    && GIF_LIMITS.contains(&seconds)
                {
                    config.gif_limit = seconds;
                }
            }
            "start_tool" => {
                if let Some(tool) = Tool::from_key(value) {
                    config.start_tool = tool;
                }
            }
            "enter_action" => {
                if let Some(action) = EnterAction::from_key(value) {
                    config.enter_action = action;
                }
            }
            "tray_delay" => {
                if let Ok(seconds) = value.parse()
                    && TRAY_DELAYS.contains(&seconds)
                {
                    config.tray_delay = seconds;
                }
            }
            "magnifier" => {
                if let Ok(on) = value.parse() {
                    config.magnifier = on;
                }
            }
            "format" => {
                if let Some(format) = ImageFormat::from_extension(value) {
                    config.format = format;
                }
            }
            "file_name" => {
                if file_name_problem(value).is_none() {
                    config.file_name = value.to_owned();
                }
            }
            "recent_colors" => {
                let colors: Option<Vec<[u8; 3]>> = value
                    .split(',')
                    .filter(|c| !c.trim().is_empty())
                    .map(parse_hex_rgb)
                    .collect();
                if let Some(colors) = colors {
                    config.custom.set_recent_parts(&colors);
                }
            }
            _ => {}
        }
    }
    config
}

pub fn render(config: &Config) -> String {
    let mut out = format!(
        "snipping_prompt_dismissed = {}\ncapture_mode = {}\n",
        config.snipping_prompt_dismissed,
        config.capture_mode.key()
    );
    if let Some([r, g, b]) = config.draw_color {
        out += &format!("draw_color = {r:02x}{g:02x}{b:02x}\n");
    }
    if let Some(width) = config.draw_width {
        out += &format!("draw_width = {width}\n");
    }
    let start = config.start_mode.map_or("last", CaptureMode::key);
    out += &format!(
        "start_mode = {start}\nshow_hints = {}\nremember_style = {}\ncopy_on_save = {}\n",
        config.show_hints, config.remember_style, config.copy_on_save
    );
    if let Some(dir) = &config.save_dir {
        out += &format!("save_dir = {}\n", dir.display());
    }
    if config.palette != Palette::default() {
        let colors: Vec<String> = config
            .palette
            .to_rgb()
            .iter()
            .map(|[r, g, b]| format!("{r:02x}{g:02x}{b:02x}"))
            .collect();
        out += &format!("colors = {}\n", colors.join(","));
    }
    if let Some([r, g, b]) = config.custom.color_rgb() {
        out += &format!("custom_color = {r:02x}{g:02x}{b:02x}\n");
    }
    if let Some(width) = config.custom.width {
        out += &format!("custom_width = {width}\n");
    }
    let recent: Vec<String> = config
        .custom
        .recent_parts()
        .iter()
        .map(|[r, g, b]| format!("{r:02x}{g:02x}{b:02x}"))
        .collect();
    if !recent.is_empty() {
        out += &format!("recent_colors = {}\n", recent.join(","));
    }
    out += &format!(
        "toolbar = {}\nstart_tool = {}\nenter_action = {}\ntray_delay = {}\nmagnifier = {}\n\
         format = {}\nfile_name = {}\nkeys = {}\nrecord_format = {}\ngif_limit = {}\n",
        config.toolbar.to_config(),
        config.start_tool.key(),
        config.enter_action.key(),
        config.tray_delay,
        config.magnifier,
        config.format.extension(),
        config.file_name.trim(),
        config.keymap.to_config(),
        config.record_format.key(),
        config.gif_limit,
    );
    out
}

/// `rrggbb` (optionally with a leading `#`) as RGB.
fn parse_hex_rgb(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// Reads the config; a missing file means defaults, an unreadable one is logged.
pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => {
            log::warn!("could not read config {}: {e}", path.display());
            Config::default()
        }
    }
}

pub fn store(path: &Path, config: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, render(config))
}

/// `%APPDATA%\printai` on Windows; also holds the log file.
pub fn default_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("printai"))
}

/// Where settings lived when the app was called screenxoter.
pub fn old_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("screenxoter"))
}

/// Brings `config.txt` over from the old folder, once: only if the new
/// folder has none yet.
pub fn migrate_settings(old: &Path, new: &Path) {
    let (from, to) = (old.join("config.txt"), new.join("config.txt"));
    if to.exists() || !from.exists() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(new).and_then(|()| std::fs::copy(&from, &to).map(drop))
    {
        log::warn!("bringing settings over from {}: {e}", old.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_snipping_prompt_dismissed() {
        assert!(parse("snipping_prompt_dismissed = true").snipping_prompt_dismissed);
    }

    #[test]
    fn parse_capture_mode() {
        assert_eq!(
            parse("capture_mode = all_screens").capture_mode,
            CaptureMode::AllScreens
        );
        assert_eq!(
            parse("capture_mode = bogus").capture_mode,
            CaptureMode::Area
        );
    }

    #[test]
    fn parse_drawing_style() {
        let config = parse("draw_color = 22c55e\ndraw_width = 10");
        assert_eq!(config.draw_color, Some([34, 197, 94]));
        assert_eq!(config.draw_width, Some(10.0));
        assert_eq!(
            parse("draw_color = purple\ndraw_width = wide"),
            Config::default()
        );
    }

    #[test]
    fn defaults_show_hints_and_remember_the_style() {
        let config = Config::default();
        assert!(config.show_hints && config.remember_style);
        assert!(!config.copy_on_save);
        assert_eq!((config.start_mode, config.save_dir.clone()), (None, None));
        assert_eq!(parse(""), config);
    }

    #[test]
    fn parse_settings_screen_options() {
        let config = parse(
            "start_mode = screen\nshow_hints = false\nremember_style = false\n\
             save_dir = D:\\Prints\\Jogo\ncopy_on_save = true",
        );
        assert_eq!(config.start_mode, Some(CaptureMode::Screen));
        assert!(!config.show_hints && !config.remember_style && config.copy_on_save);
        assert_eq!(config.save_dir, Some(PathBuf::from("D:\\Prints\\Jogo")));
        assert_eq!(parse("start_mode = last").start_mode, None);
    }

    #[test]
    fn render_roundtrips_every_field() {
        let config = Config {
            snipping_prompt_dismissed: true,
            capture_mode: CaptureMode::Screen,
            draw_color: Some([139, 92, 246]),
            draw_width: Some(3.0),
            start_mode: Some(CaptureMode::AllScreens),
            show_hints: false,
            remember_style: false,
            save_dir: Some(PathBuf::from("D:\\Prints")),
            copy_on_save: true,
            custom: {
                let mut custom = Custom::default();
                custom.set_color_rgb([20, 184, 166]);
                custom.set_width(12.0);
                custom.set_recent_parts(&[[250, 128, 0], [1, 2, 3]]);
                custom
            },
            palette: Palette::from_rgb(&[[20, 184, 166], [236, 72, 153]]).unwrap_or_default(),
            toolbar: Toolbar::from_config("step,-move,rect"),
            start_tool: Tool::Arrow,
            enter_action: EnterAction::CopyAndSave,
            tray_delay: 5,
            magnifier: false,
            format: ImageFormat::Jpeg,
            file_name: "Shot {date} {time}".to_owned(),
            keymap: Keymap::from_config("rect:Ctrl+Z,step:,save_as:F12"),
            record_format: RecordFormat::Gif,
            gif_limit: 15,
        };
        assert_eq!(parse(&render(&config)), config);
    }

    #[test]
    fn recording_options_round_trip() {
        let config = Config {
            record_format: RecordFormat::Mp4,
            gif_limit: 30,
            ..Config::default()
        };
        assert_eq!(parse(&render(&config)), config);
        for text in ["gif_limit = 7", "record_format = webm"] {
            assert_eq!(parse(text), Config::default(), "{text}");
        }
        let defaults = Config::default();
        assert_eq!(
            (defaults.record_format, defaults.gif_limit),
            (RecordFormat::Auto, 10)
        );
    }

    #[test]
    fn unusable_new_settings_fall_back_to_defaults() {
        for text in [
            "start_tool = laser",
            "enter_action = print",
            "tray_delay = 7",
            "format = gif",
            "file_name = a/b",
            "file_name = ",
        ] {
            assert_eq!(parse(text), Config::default(), "{text}");
        }
    }

    #[test]
    fn recent_colors_are_read_newest_first_and_damage_is_ignored() {
        let config = parse("recent_colors = 14b8a6, ef4444");
        assert_eq!(
            config.custom.recent_parts(),
            [[20, 184, 166], [239, 68, 68]]
        );
        assert_eq!(
            parse("recent_colors = 14b8a6,nope").custom,
            Custom::default()
        );
        assert!(!render(&Config::default()).contains("recent_colors"));
    }

    #[test]
    fn parse_the_custom_color_and_width() {
        let config = parse("custom_color = #14B8A6\ncustom_width = 12");
        assert_eq!(config.custom.color_rgb(), Some([20, 184, 166]));
        assert_eq!(config.custom.width, Some(12.0));
    }

    #[test]
    fn the_palette_is_read_and_a_damaged_one_ignored() {
        let config = parse("colors = 14b8a6, #EC4899");
        assert_eq!(config.palette.to_rgb(), [[20, 184, 166], [236, 72, 153]]);
        let too_many = vec!["111111"; 25].join(",");
        for text in [
            "colors = ".to_owned(),
            "colors = 14b8a6,nope".to_owned(),
            format!("colors = {too_many}"),
        ] {
            assert_eq!(parse(&text).palette, Palette::default(), "{text}");
        }
        assert!(!render(&Config::default()).contains("colors ="));
    }

    #[test]
    fn a_damaged_custom_style_is_ignored() {
        for text in [
            "custom_color = 14b8a",
            "custom_color = zzzzzz",
            "custom_width = banana",
            "custom_width = 0",
            "custom_width = 400",
        ] {
            assert_eq!(parse(text).custom, Custom::default(), "{text}");
        }
    }

    #[test]
    fn the_retired_save_to_file_key_is_ignored() {
        assert_eq!(parse("save_to_file = true"), Config::default());
    }

    #[test]
    fn parse_ignores_junk() {
        assert_eq!(
            parse("# x\n\nfoo = 1\nsnipping_prompt_dismissed = banana"),
            Config::default()
        );
    }

    #[test]
    fn roundtrip_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/config.txt");
        let config = Config {
            snipping_prompt_dismissed: true,
            ..Config::default()
        };
        store(&path, &config).unwrap();
        assert_eq!(load(&path), config);
    }

    #[test]
    fn settings_from_the_old_name_are_brought_over_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("screenxoter"), tmp.path().join("printai"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("config.txt"), "capture_mode = screen\n").unwrap();
        migrate_settings(&old, &new);
        assert_eq!(
            load(&new.join("config.txt")).capture_mode,
            CaptureMode::Screen
        );
        // Later changes in the new folder are never overwritten.
        std::fs::write(new.join("config.txt"), "capture_mode = area\n").unwrap();
        migrate_settings(&old, &new);
        assert_eq!(
            load(&new.join("config.txt")).capture_mode,
            CaptureMode::Area
        );
    }

    #[test]
    fn missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("nope.txt")), Config::default());
    }
}
