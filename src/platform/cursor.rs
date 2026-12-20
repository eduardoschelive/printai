//! The mouse cursor as a picture, for recordings: the screen recorder
//! leaves it out, so it is drawn into each frame from here.

use printai_editor::recording::compose::CursorImage;

/// The cursor's picture and where it points (global pixels), or `None`
/// while it is hidden.
#[cfg(target_os = "windows")]
pub fn cursor_now() -> Option<(CursorImage, (i32, i32))> {
    use std::cell::RefCell;
    use windows::Win32::UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo};

    thread_local! {
        /// The last cursor drawn, by handle: most frames show the same one.
        static CACHE: RefCell<Option<(isize, CursorImage)>> = const { RefCell::new(None) };
    }

    let mut info = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid CURSORINFO with `cbSize` set, as required.
    unsafe { GetCursorInfo(&mut info) }.ok()?;
    if info.flags.0 & CURSOR_SHOWING.0 == 0 || info.hCursor.is_invalid() {
        return None;
    }
    let pos = (info.ptScreenPos.x, info.ptScreenPos.y);
    let handle = info.hCursor.0 as isize;
    let cached = CACHE.with_borrow(|c| {
        c.as_ref()
            .filter(|(h, _)| *h == handle)
            .map(|(_, image)| image.clone())
    });
    let image = match cached {
        Some(image) => image,
        None => {
            let image = draw(windows::Win32::UI::WindowsAndMessaging::HICON(
                info.hCursor.0,
            ))?;
            CACHE.set(Some((handle, image.clone())));
            image
        }
    };
    Some((image, pos))
}

#[cfg(not(target_os = "windows"))]
pub fn cursor_now() -> Option<(CursorImage, (i32, i32))> {
    None
}

/// Draws `icon` over black and over white; the difference gives each
/// pixel's coverage, which also covers old monochrome cursors.
#[cfg(target_os = "windows")]
fn draw(icon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<CursorImage> {
    use image::{Rgba, RgbaImage};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetObjectW, HGDIOBJ, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, GetIconInfo, ICONINFO};

    let mut info = ICONINFO::default();
    // SAFETY: `icon` is the live cursor handle from GetCursorInfo; `info` is
    // a valid out-pointer. The bitmaps it returns are deleted below.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let mut mask = BITMAP::default();
    // SAFETY: `hbmMask` is a bitmap GetIconInfo just created; the buffer is
    // a BITMAP of the size passed.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(info.hbmMask.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&raw mut mask).cast()),
        )
    };
    let monochrome = info.hbmColor.is_invalid();
    // SAFETY: both handles came from GetIconInfo and are ours to delete.
    unsafe {
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        if !monochrome {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
    }
    if got == 0 {
        return None;
    }
    let width = mask.bmWidth;
    // A monochrome cursor's mask holds the AND and XOR halves stacked.
    let height = if monochrome {
        mask.bmHeight / 2
    } else {
        mask.bmHeight
    };
    if width <= 0 || height <= 0 {
        return None;
    }
    let header = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        // Negative: rows top to bottom.
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let bmi = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let len = (width * height * 4) as usize;
    let over = |fill: u8| -> Option<Vec<u8>> {
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: a memory DC and a 32-bit top-down DIB of `width`×`height`;
        // `bits` points at its `len` bytes until the bitmap is deleted, and
        // everything created here is deleted before returning.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let dib = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
            let out = dib.and_then(|dib| {
                let old = SelectObject(dc, HGDIOBJ(dib.0));
                std::ptr::write_bytes(bits.cast::<u8>(), fill, len);
                let drawn = DrawIconEx(dc, 0, 0, icon, width, height, 0, None, DI_NORMAL);
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec();
                SelectObject(dc, old);
                let _ = DeleteObject(HGDIOBJ(dib.0));
                drawn.ok().map(|()| pixels)
            });
            let _ = DeleteDC(dc);
            out
        }
    };
    let (black, white) = (over(0)?, over(255)?);
    let mut image = RgbaImage::new(width as u32, height as u32);
    for (i, pixel) in image.pixels_mut().enumerate() {
        let (b, w) = (&black[i * 4..i * 4 + 3], &white[i * 4..i * 4 + 3]);
        // On black a pixel shows `a·c`; on white `a·c + (1 − a)·255`.
        let coverage = (0..3)
            .map(|c| 255 - (i32::from(w[c]) - i32::from(b[c])))
            .max()
            .unwrap_or(0)
            .clamp(0, 255);
        let straight = |c: usize| {
            if coverage == 0 {
                0
            } else {
                (i32::from(b[c]) * 255 / coverage).clamp(0, 255) as u8
            }
        };
        // DIB bytes are BGRA.
        *pixel = Rgba([straight(2), straight(1), straight(0), coverage as u8]);
    }
    Some(CursorImage {
        image,
        hotspot: (info.xHotspot as i32, info.yHotspot as i32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The system arrow, drawn: opaque pixels, and its hotspot (the tip) at
    /// the top left.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_arrow_cursor_is_drawn() {
        use windows::Win32::UI::WindowsAndMessaging::{HICON, IDC_ARROW, LoadCursorW};
        // SAFETY: loading a shared system cursor; nothing to free.
        let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap();
        let cursor = draw(HICON(arrow.0)).expect("the arrow draws");
        assert!(cursor.image.pixels().any(|p| p.0[3] == 255));
        assert!(
            cursor.image.pixels().any(|p| p.0[3] == 0),
            "it has a see-through part"
        );
        let (w, h) = cursor.image.dimensions();
        assert!(cursor.hotspot.0 < w as i32 / 2 && cursor.hotspot.1 < h as i32 / 2);
    }
}
