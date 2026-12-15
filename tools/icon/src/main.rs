//! Regenerates `assets/icon/printai.ico` from the SVGs in `assets/icon/`.
//!
//! Run from the repository root:
//!
//! ```sh
//! cargo run -p printai-icon                 # writes assets/icon/printai.ico
//! cargo run -p printai-icon -- preview.png  # also writes a preview sheet
//! ```
//!
//! Windows picks the exact size it needs (the tray uses 16/20/24/32/40/48/64
//! px across display scales) and only scales down, so every one of those is
//! rendered. The smallest sizes use a simplified drawing that stays crisp.

use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use resvg::usvg;
use std::error::Error;
use std::fs;
use std::path::Path;

/// Tray and title bar at 125–150%: the simplified drawing. 16 px (100%) has
/// its own pixel-fitted drawing.
const SMALL: [u32; 2] = [20, 24];
/// Everything larger, up to the 256 px the Explorer shows.
const LARGE: [u32; 6] = [32, 40, 48, 64, 128, 256];

const DIR: &str = "assets/icon";

fn main() -> Result<(), Box<dyn Error>> {
    let tiny = load(&Path::new(DIR).join("printai-16.svg"))?;
    let small = load(&Path::new(DIR).join("printai-small.svg"))?;
    let large = load(&Path::new(DIR).join("printai.svg"))?;

    let mut images = vec![(16, render(&tiny, 16)?)];
    for size in SMALL {
        images.push((size, render(&small, size)?));
    }
    for size in LARGE {
        images.push((size, render(&large, size)?));
    }

    let mut entries = Vec::new();
    for (size, pixmap) in &images {
        entries.push((*size, pixmap.encode_png()?));
    }
    let out = Path::new(DIR).join("printai.ico");
    fs::write(&out, ico(&entries))?;
    println!("wrote {} ({} sizes)", out.display(), entries.len());

    if let Some(preview) = std::env::args().nth(1) {
        preview_sheet(&images)?.save_png(&preview)?;
        println!("wrote {preview}");
    }
    Ok(())
}

fn load(path: &Path) -> Result<usvg::Tree, Box<dyn Error>> {
    let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let options = usvg::Options::default();
    Ok(usvg::Tree::from_data(
        &data,
        &options,
        &usvg::Resolvers::default(),
    )?)
}

fn render(svg: &usvg::Tree, size: u32) -> Result<Pixmap, Box<dyn Error>> {
    let mut pixmap = Pixmap::new(size, size).ok_or("empty icon size")?;
    let scale = size as f32 / svg.size().width();
    resvg::render(
        svg,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// An ICO file holding PNG-compressed images (supported since Windows Vista).
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = images.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * u32::from(count);
    for (size, png) in images {
        let side = if *size >= 256 { 0 } else { *size as u8 }; // 0 means 256
        out.extend_from_slice(&[side, side, 0, 0]); // width, height, colors, reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        out.extend_from_slice(png);
    }
    out
}

/// Every size at 1:1 on a dark and a light taskbar color, plus the tray sizes
/// blown up 6× to check their pixels.
fn preview_sheet(images: &[(u32, Pixmap)]) -> Result<Pixmap, Box<dyn Error>> {
    const PAD: u32 = 24;
    const ZOOM: u32 = 6;
    let row = 256 + 2 * PAD;
    let zoomed: Vec<&(u32, Pixmap)> = images.iter().filter(|(s, _)| *s <= 32).collect();
    let width = images.iter().map(|(s, _)| s + PAD).sum::<u32>() + PAD;
    let zoom_width = zoomed.iter().map(|(s, _)| s * ZOOM + PAD).sum::<u32>() + PAD;
    let mut sheet =
        Pixmap::new(width.max(zoom_width), row * 2 + 32 * ZOOM + 2 * PAD).ok_or("empty preview")?;

    let backgrounds = [(32, 32, 32), (243, 243, 243)];
    for (i, (r, g, b)) in backgrounds.into_iter().enumerate() {
        let band = resvg::tiny_skia::Rect::from_xywh(
            0.0,
            (row * i as u32) as f32,
            sheet.width() as f32,
            row as f32,
        )
        .ok_or("bad band")?;
        let mut paint = resvg::tiny_skia::Paint::default();
        paint.set_color_rgba8(r, g, b, 255);
        sheet.fill_rect(band, &paint, Transform::identity(), None);
        let mut x = PAD;
        for (size, image) in images {
            let y = row * i as u32 + (row - size) / 2;
            sheet.draw_pixmap(
                x as i32,
                y as i32,
                image.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            x += size + PAD;
        }
    }

    let nearest = PixmapPaint {
        quality: FilterQuality::Nearest,
        ..PixmapPaint::default()
    };
    let mut x = PAD;
    for (size, image) in zoomed {
        let y = row * 2 + PAD;
        let place =
            Transform::from_scale(ZOOM as f32, ZOOM as f32).post_translate(x as f32, y as f32);
        sheet.draw_pixmap(0, 0, image.as_ref(), &nearest, place, None);
        x += size * ZOOM + PAD;
    }
    Ok(sheet)
}
