//! Puts the editor's CPU-drawn frames on screen (see
//! `printai_editor::soft_window`), with plain GDI: no OpenGL, so no
//! graphics driver in the process and nothing it holds on to.
//!
//! Each window draws into a DIB section, a bitmap whose pixels the renderer
//! writes straight into. An opaque window is copied to the screen with
//! `BitBlt`; a see-through one is a layered window that Windows composes
//! from the bitmap's alpha, updated where it changed with
//! `UpdateLayeredWindowIndirect`.

use printai_editor::soft_window::Surface;
use winit::window::Window;

/// The editor's `MakeSurface`.
pub fn make_surface(window: &Window, see_through: bool) -> Result<Box<dyn Surface>, String> {
    #[cfg(target_os = "windows")]
    {
        gdi::GdiSurface::new(window, see_through).map(|s| Box::new(s) as Box<dyn Surface>)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, see_through);
        Err("drawing windows needs Windows".into())
    }
}

#[cfg(target_os = "windows")]
mod gdi {
    use printai_editor::soft::Dirty;
    use printai_editor::soft_window::Surface;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
        HBITMAP, HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SW_HIDE, SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow,
        ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    /// A bitmap the renderer draws into, selected into a memory DC.
    struct Bitmap {
        dc: HDC,
        bitmap: HBITMAP,
        previous: HGDIOBJ,
        bits: *mut u32,
        width: u32,
        height: u32,
    }

    impl Bitmap {
        fn new(width: u32, height: u32) -> Result<Self, String> {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    // Negative: rows top to bottom, as the renderer writes them.
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: a memory DC compatible with the screen, deleted in
            // `drop`.
            let dc = unsafe { CreateCompatibleDC(None) };
            if dc.is_invalid() {
                return Err("creating a drawing context".into());
            }
            let mut bits = std::ptr::null_mut();
            // SAFETY: `info` describes a 32-bit top-down bitmap; Windows
            // allocates it and points `bits` at its pixels, which stay valid
            // until the bitmap is deleted in `drop`.
            let bitmap = match unsafe {
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            } {
                Ok(bitmap) if !bits.is_null() => bitmap,
                result => {
                    // SAFETY: the DC created above, not used again.
                    let _ = unsafe { DeleteDC(dc) };
                    return Err(format!("creating a {width}x{height} bitmap: {result:?}"));
                }
            };
            // SAFETY: selects the live bitmap into the live DC; the previous
            // object is put back in `drop`.
            let previous = unsafe { SelectObject(dc, bitmap.into()) };
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                width,
                height,
            })
        }

        fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: `bits` points at `width * height` 32-bit pixels that
            // live as long as `self`; `&mut self` makes this the only view.
            unsafe {
                std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
            }
        }
    }

    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: undoes `new` in reverse: the original object back
            // into the DC, then the bitmap and the DC deleted, once.
            unsafe {
                SelectObject(self.dc, self.previous);
                let _ = DeleteObject(self.bitmap.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    pub struct GdiSurface {
        hwnd: HWND,
        see_through: bool,
        click_through: bool,
        bitmap: Option<Bitmap>,
    }

    impl GdiSurface {
        pub fn new(window: &Window, see_through: bool) -> Result<Self, String> {
            let hwnd = match window.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut _),
                _ => return Err("the window has no Win32 handle".into()),
            };
            let surface = Self {
                hwnd,
                see_through,
                click_through: false,
                bitmap: None,
            };
            surface.restyle();
            Ok(surface)
        }

        /// A see-through window must stay layered (and click-through when
        /// asked), whatever winit wrote into its style since.
        fn restyle(&self) {
            if !self.see_through {
                return;
            }
            // SAFETY: reads and writes the extended style of our own live
            // window.
            unsafe {
                let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                let mut wanted = style | WS_EX_LAYERED.0 as isize;
                if self.click_through {
                    wanted |= WS_EX_TRANSPARENT.0 as isize;
                } else {
                    wanted &= !(WS_EX_TRANSPARENT.0 as isize);
                }
                if wanted != style {
                    SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, wanted);
                }
            }
        }
    }

    impl Surface for GdiSurface {
        fn buffer(&mut self, width: u32, height: u32) -> Option<(&mut [u32], bool)> {
            if width == 0 || height == 0 {
                return None;
            }
            let fresh = self
                .bitmap
                .as_ref()
                .is_none_or(|b| (b.width, b.height) != (width, height));
            if fresh {
                // The old one goes first, so both never exist at once.
                self.bitmap = None;
                match Bitmap::new(width, height) {
                    Ok(bitmap) => self.bitmap = Some(bitmap),
                    Err(e) => {
                        log::error!("{e}");
                        return None;
                    }
                }
            }
            self.bitmap.as_mut().map(|b| (b.pixels(), fresh))
        }

        fn present(&mut self, dirty: Option<Dirty>) {
            let Some(bitmap) = &self.bitmap else {
                return;
            };
            let (w, h) = (bitmap.width as i32, bitmap.height as i32);
            if self.see_through {
                // Windows keeps what a layered window shows: only changes go.
                let Some(d) = dirty else {
                    return;
                };
                self.restyle();
                let size = SIZE { cx: w, cy: h };
                let origin = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let rect = RECT {
                    left: d.x0 as i32,
                    top: d.y0 as i32,
                    right: d.x1 as i32,
                    bottom: d.y1 as i32,
                };
                let info = UPDATELAYEREDWINDOWINFO {
                    cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                    psize: &size,
                    hdcSrc: bitmap.dc,
                    pptSrc: &origin,
                    crKey: COLORREF(0),
                    pblend: &blend,
                    dwFlags: ULW_ALPHA,
                    prcDirty: &rect,
                    ..Default::default()
                };
                // SAFETY: every pointer in `info` is to a local that outlives
                // the call; the DC holds the window-sized bitmap.
                if !unsafe { UpdateLayeredWindowIndirect(self.hwnd, &info) }.as_bool() {
                    log::warn!("updating a see-through window failed");
                }
            } else {
                // An opaque window may have been covered and uncovered: all
                // of it goes, it is small.
                // SAFETY: the window's DC, released right after; the source DC
                // holds a bitmap of the window's size.
                unsafe {
                    let dc = GetDC(Some(self.hwnd));
                    if dc.is_invalid() {
                        return;
                    }
                    let _ = BitBlt(dc, 0, 0, w, h, Some(bitmap.dc), 0, 0, SRCCOPY);
                    ReleaseDC(Some(self.hwnd), dc);
                }
            }
        }

        fn set_visible(&mut self, visible: bool) {
            self.restyle();
            let command = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
            // SAFETY: shows or hides our own live window.
            let _ = unsafe { ShowWindow(self.hwnd, command) };
            if !visible {
                // A hidden window needs no pixels.
                self.bitmap = None;
            }
        }

        fn set_click_through(&mut self, on: bool) {
            self.click_through = on;
            self.restyle();
        }
    }
}
