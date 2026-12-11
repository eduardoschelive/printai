//! Saving screenshots as PNG files, never overwriting an existing file.

use chrono::NaiveDateTime;
use std::fs::OpenOptions;
use std::io::{BufWriter, ErrorKind};
use std::path::{Path, PathBuf};

/// How many `-N` suffixes to try before giving up on a timestamp.
const MAX_SUFFIX: u32 = 100;

pub fn screenshot_file_name(now: NaiveDateTime, n: u32) -> String {
    let stamp = now.format("%Y-%m-%d_%H-%M-%S");
    if n == 0 {
        format!("screenxoter-{stamp}.png")
    } else {
        format!("screenxoter-{stamp}-{n}.png")
    }
}

/// Writes `img` as PNG into `dir` (created if missing) and returns the path.
/// Files are opened with `create_new`, so an existing file is never touched.
pub fn save_png(
    img: &image::RgbaImage,
    dir: &Path,
    now: NaiveDateTime,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for n in 0..MAX_SUFFIX {
        let path = dir.join(screenshot_file_name(now, n));
        let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        img.write_to(&mut BufWriter::new(file), image::ImageFormat::Png)
            .map_err(std::io::Error::other)?;
        return Ok(path);
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "too many screenshots with the same timestamp",
    ))
}

/// Writes `img` as PNG to `path`, which the user picked in a Save As dialog
/// (Windows' dialog already asked before replacing an existing file).
pub fn save_png_to(img: &image::RgbaImage, path: &Path) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    img.write_to(&mut BufWriter::new(file), image::ImageFormat::Png)
        .map_err(std::io::Error::other)
}

/// Shows the system Save As dialog for a PNG; blocks until it closes.
pub fn ask_save_path(dir: Option<&Path>, file_name: &str) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save screenshot")
        .set_file_name(file_name)
        .add_filter("PNG image", &["png"]);
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file()
}

/// `Pictures\Screenshots` on Windows.
pub fn default_dir() -> Option<PathBuf> {
    dirs::picture_dir().map(|d| d.join("Screenshots"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, s)
            .unwrap()
    }

    fn img() -> image::RgbaImage {
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
    }

    #[test]
    fn name_format() {
        assert_eq!(
            screenshot_file_name(dt(2026, 12, 11, 14, 3, 9), 0),
            "screenxoter-2026-12-11_14-03-09.png"
        );
    }

    #[test]
    fn name_with_suffix() {
        assert_eq!(
            screenshot_file_name(dt(2026, 12, 11, 14, 3, 9), 2),
            "screenxoter-2026-12-11_14-03-09-2.png"
        );
    }

    #[test]
    fn creates_missing_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a/b");
        let path = save_png(&img(), &dir, dt(2026, 12, 11, 14, 3, 9)).unwrap();
        assert!(path.is_file());
        assert_eq!(image::open(&path).unwrap().to_rgba8(), img());
    }

    #[test]
    fn save_as_writes_where_the_user_chose() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("chosen.png");
        save_png_to(&img(), &path).unwrap();
        assert_eq!(image::open(&path).unwrap().to_rgba8(), img());
    }

    #[test]
    fn never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let now = dt(2026, 12, 11, 14, 3, 9);
        let first = tmp.path().join(screenshot_file_name(now, 0));
        std::fs::write(&first, "x").unwrap();
        let path = save_png(&img(), tmp.path(), now).unwrap();
        assert_eq!(path, tmp.path().join(screenshot_file_name(now, 1)));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "x");
    }
}
