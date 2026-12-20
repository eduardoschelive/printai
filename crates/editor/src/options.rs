//! Choices offered in the settings that both the settings screen and the
//! app need to know about: what Enter does, the image format, the tray
//! delay and the file name pattern.

/// What Enter (and Ctrl+C stays Copy) does with the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnterAction {
    #[default]
    Copy,
    Save,
    CopyAndSave,
}

impl EnterAction {
    pub const ALL: [EnterAction; 3] = [Self::Copy, Self::Save, Self::CopyAndSave];

    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::Save => "Save",
            Self::CopyAndSave => "Both",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Save => "save",
            Self::CopyAndSave => "copy_and_save",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }
}

/// The file format Save writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
}

impl ImageFormat {
    pub const ALL: [ImageFormat; 2] = [Self::Png, Self::Jpeg];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPG",
        }
    }

    /// Its key in the config file, and the file extension.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }

    pub fn from_extension(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            _ => None,
        }
    }
}

/// What a finished recording becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordFormat {
    /// GIF when short, MP4 when long (see `GIF_LIMITS`).
    #[default]
    Auto,
    Gif,
    Mp4,
}

impl RecordFormat {
    pub const ALL: [RecordFormat; 3] = [Self::Auto, Self::Gif, Self::Mp4];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Gif => "GIF",
            Self::Mp4 => "MP4",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gif => "gif",
            Self::Mp4 => "mp4",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == key)
    }
}

/// The longest recordings, in seconds, that Auto keeps as GIF.
pub const GIF_LIMITS: [u32; 4] = [5, 10, 15, 30];

/// The waits offered before a capture started from the tray, in seconds.
pub const TRAY_DELAYS: [u32; 4] = [0, 3, 5, 10];

/// How saved files are named: `{date}` and `{time}` are replaced, a number
/// is added when the name is taken, and the extension follows the format.
pub const DEFAULT_FILE_NAME: &str = "printai-{date}_{time}";

/// Why `pattern` can't name a file, if it can't.
pub fn file_name_problem(pattern: &str) -> Option<&'static str> {
    let name = pattern.trim();
    if name.is_empty() {
        Some("The name can't be empty.")
    } else if name
        .chars()
        .any(|c| "<>:\"/\\|?*".contains(c) || c.is_control())
    {
        Some("Names can't contain < > : \" / \\ | ? *")
    } else if name.ends_with('.') {
        Some("Names can't end with a dot.")
    } else if name.len() > 120 {
        Some("That name is too long.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_round_trip_through_their_keys() {
        for action in EnterAction::ALL {
            assert_eq!(EnterAction::from_key(action.key()), Some(action));
        }
        for format in ImageFormat::ALL {
            assert_eq!(
                ImageFormat::from_extension(format.extension()),
                Some(format)
            );
        }
        assert_eq!(ImageFormat::from_extension("JPEG"), Some(ImageFormat::Jpeg));
        assert_eq!(EnterAction::from_key("print"), None);
    }

    #[test]
    fn file_names_windows_refuses_are_caught() {
        assert_eq!(file_name_problem(DEFAULT_FILE_NAME), None);
        assert_eq!(file_name_problem("Screenshot {date} at {time}"), None);
        for bad in ["", "   ", "a/b", "what?", "name.", "tab\there"] {
            assert!(file_name_problem(bad).is_some(), "{bad:?}");
        }
    }
}
