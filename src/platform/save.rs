//! Saving screenshots as PNG or JPG files, never overwriting an existing
//! file.

use chrono::NaiveDateTime;
use image::buffer::ConvertBuffer;
use printai_editor::options::ImageFormat;
use std::fs::OpenOptions;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// How many `-N` suffixes to try before giving up on a name.
const MAX_SUFFIX: u32 = 100;
/// JPG quality: screenshots are mostly flat color and text, which lower
/// settings smear.
const JPEG_QUALITY: u8 = 92;

/// The file name for a screenshot taken at `now`: `pattern` with `{date}`
/// (2026-12-11) and `{time}` (14-03-09) filled in, `-n` added when `n` > 0,
/// and `format`'s extension.
pub fn screenshot_file_name(
    pattern: &str,
    now: NaiveDateTime,
    n: u32,
    format: ImageFormat,
) -> String {
    file_name(pattern, now, n, format.extension())
}

/// `pattern` filled in for `now`, with `-n` when `n` > 0 and `.ext`.
pub fn file_name(pattern: &str, now: NaiveDateTime, n: u32, ext: &str) -> String {
    let base = pattern
        .trim()
        .replace("{date}", &now.format("%Y-%m-%d").to_string())
        .replace("{time}", &now.format("%H-%M-%S").to_string());
    if n == 0 {
        format!("{base}.{ext}")
    } else {
        format!("{base}-{n}.{ext}")
    }
}

/// Writes `img` into `dir` (created if missing), named after `pattern`, and
/// returns the path. Files are opened with `create_new`, so an existing
/// file is never touched.
pub fn save_image(
    img: &image::RgbaImage,
    dir: &Path,
    pattern: &str,
    format: ImageFormat,
    now: NaiveDateTime,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for n in 0..MAX_SUFFIX {
        let path = dir.join(screenshot_file_name(pattern, now, n, format));
        let file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        write_image(img, BufWriter::new(file), format)?;
        return Ok(path);
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "too many screenshots with the same name",
    ))
}

/// Reserves a new, empty file in `dir` (created if missing) named after
/// `pattern` with extension `ext`, for a recording to be written into.
/// Existing files are never touched.
pub fn new_file(
    dir: &Path,
    pattern: &str,
    ext: &str,
    now: NaiveDateTime,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    for n in 0..MAX_SUFFIX {
        let path = dir.join(file_name(pattern, now, n, ext));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        ErrorKind::AlreadyExists,
        "too many files with the same name",
    ))
}

/// Shows the system Save As dialog for a recording (`ext` is `gif` or
/// `mp4`); blocks until it closes.
pub fn ask_recording_path(dir: Option<&Path>, file_name: &str, ext: &str) -> Option<PathBuf> {
    let label = format!("{} file", ext.to_ascii_uppercase());
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save recording")
        .set_file_name(file_name)
        .add_filter(label, &[ext]);
    if let Some(dir) = dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file()
}

/// Writes `img` to `path`, which the user picked in a Save As dialog
/// (Windows' dialog already asked before replacing an existing file). The
/// extension picks the format; PNG when it is neither.
pub fn save_image_to(img: &image::RgbaImage, path: &Path) -> std::io::Result<()> {
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(ImageFormat::from_extension)
        .unwrap_or_default();
    let file = std::fs::File::create(path)?;
    write_image(img, BufWriter::new(file), format)
}

fn write_image(
    img: &image::RgbaImage,
    mut out: impl Write + std::io::Seek,
    format: ImageFormat,
) -> std::io::Result<()> {
    match format {
        ImageFormat::Png => img.write_to(&mut out, image::ImageFormat::Png),
        ImageFormat::Jpeg => {
            // JPG has no transparency.
            let rgb: image::RgbImage = img.convert();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
                .encode_image(&rgb)
        }
    }
    .map_err(std::io::Error::other)?;
    out.flush()
}

/// Shows the system Save As dialog, offering `format` first; blocks until
/// it closes.
pub fn ask_save_path(dir: Option<&Path>, file_name: &str, format: ImageFormat) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("Save screenshot")
        .set_file_name(file_name);
    let others = ImageFormat::ALL.into_iter().filter(|f| *f != format);
    for f in std::iter::once(format).chain(others) {
        let name = format!("{} image", f.label());
        dialog = match f {
            ImageFormat::Png => dialog.add_filter(name, &["png"]),
            ImageFormat::Jpeg => dialog.add_filter(name, &["jpg", "jpeg"]),
        };
    }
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
    use printai_editor::options::DEFAULT_FILE_NAME;

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, s)
            .unwrap()
    }

    fn img() -> image::RgbaImage {
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
    }

    fn name(n: u32) -> String {
        screenshot_file_name(
            DEFAULT_FILE_NAME,
            dt(2026, 12, 11, 14, 3, 9),
            n,
            ImageFormat::Png,
        )
    }

    #[test]
    fn name_format() {
        assert_eq!(name(0), "printai-2026-12-11_14-03-09.png");
    }

    #[test]
    fn name_with_suffix() {
        assert_eq!(name(2), "printai-2026-12-11_14-03-09-2.png");
    }

    #[test]
    fn names_follow_the_pattern_and_format() {
        let now = dt(2026, 12, 11, 14, 3, 9);
        assert_eq!(
            screenshot_file_name(" Shot {time} on {date} ", now, 0, ImageFormat::Jpeg),
            "Shot 14-03-09 on 2026-12-11.jpg"
        );
        assert_eq!(
            screenshot_file_name("bug-report", now, 3, ImageFormat::Png),
            "bug-report-3.png"
        );
    }

    #[test]
    fn new_files_never_replace_old_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let now = dt(2026, 12, 18, 9, 0, 0);
        let first = new_file(tmp.path(), "rec", "gif", now).unwrap();
        std::fs::write(&first, "kept").unwrap();
        let second = new_file(tmp.path(), "rec", "gif", now).unwrap();
        assert_eq!(first.file_name().unwrap(), "rec.gif");
        assert_eq!(second.file_name().unwrap(), "rec-1.gif");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "kept");
    }

    #[test]
    fn creates_missing_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a/b");
        let now = dt(2026, 12, 11, 14, 3, 9);
        let path = save_image(&img(), &dir, DEFAULT_FILE_NAME, ImageFormat::Png, now).unwrap();
        assert!(path.is_file());
        assert_eq!(image::open(&path).unwrap().to_rgba8(), img());
    }

    #[test]
    fn jpgs_are_written_as_jpg() {
        let tmp = tempfile::tempdir().unwrap();
        let now = dt(2026, 12, 11, 14, 3, 9);
        let big = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 30, 255]));
        let path = save_image(&big, tmp.path(), "x", ImageFormat::Jpeg, now).unwrap();
        assert_eq!(path.extension().unwrap(), "jpg");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..2], [0xFF, 0xD8], "a JPEG starts with SOI");
        let back = image::open(&path).unwrap().to_rgb8();
        let p = back.get_pixel(32, 32).0;
        assert!(p[0].abs_diff(200) < 8 && p[1].abs_diff(30) < 8, "{p:?}");
    }

    #[test]
    fn save_as_writes_where_the_user_chose_in_its_format() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("chosen.png");
        save_image_to(&img(), &path).unwrap();
        assert_eq!(image::open(&path).unwrap().to_rgba8(), img());
        let jpg = tmp.path().join("chosen.JPG");
        save_image_to(&img(), &jpg).unwrap();
        assert_eq!(&std::fs::read(&jpg).unwrap()[..2], [0xFF, 0xD8]);
    }

    #[test]
    fn never_overwrites() {
        let tmp = tempfile::tempdir().unwrap();
        let now = dt(2026, 12, 11, 14, 3, 9);
        let first = tmp.path().join(name(0));
        std::fs::write(&first, "x").unwrap();
        let path =
            save_image(&img(), tmp.path(), DEFAULT_FILE_NAME, ImageFormat::Png, now).unwrap();
        assert_eq!(path, tmp.path().join(name(1)));
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "x");
    }
}
