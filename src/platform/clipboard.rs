//! Putting an image on the system clipboard.

use image::RgbaImage;
use std::borrow::Cow;

pub fn copy_image(img: &RgbaImage) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("opening clipboard: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: img.width() as usize,
            height: img.height() as usize,
            bytes: Cow::Borrowed(img.as_raw()),
        })
        .map_err(|e| format!("writing image to clipboard: {e}"))
}

/// Puts the file at `path` on the clipboard, to paste as a file (into
/// Explorer, a chat, an email).
pub fn copy_file(path: &std::path::Path) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("opening clipboard: {e}"))?;
    clipboard
        .set()
        .file_list(&[path])
        .map_err(|e| format!("copying {} to the clipboard: {e}", path.display()))
}
