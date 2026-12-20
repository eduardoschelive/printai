//! A finished recording as an animated GIF: one palette for the whole
//! recording (screen content is mostly flat color, so no dithering), only
//! the changed part of each frame, at most 15 frames a second and 1280 px
//! wide.

use super::store::FrameReader;
use color_quant::NeuQuant;
use image::RgbaImage;
use image::imageops::{FilterType, resize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::Path;
use std::time::Duration;

pub const GIF_MAX_FPS: u32 = 15;
pub const GIF_MAX_WIDTH: u32 = 1280;
/// About how many pixels the palette is learned from (1 MB of RGBA).
const PALETTE_SAMPLE: usize = 1 << 18;

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// The size frames are written at: no wider than `GIF_MAX_WIDTH`.
fn output_size((w, h): (u32, u32)) -> (u32, u32) {
    if w <= GIF_MAX_WIDTH {
        (w, h)
    } else {
        let h = (f64::from(h) * f64::from(GIF_MAX_WIDTH) / f64::from(w)).round();
        (GIF_MAX_WIDTH, (h as u32).max(1))
    }
}

/// Which frames to write and how many centiseconds each shows: a frame
/// that comes sooner than 1/15 s after the last one written is skipped and
/// its time goes to that one. Rounding is carried over, so the delays add
/// up to the recording's length.
fn schedule(timings: &[(Duration, Duration)], end: Duration) -> Vec<(usize, u16)> {
    let step = Duration::from_secs(1) / GIF_MAX_FPS;
    let mut kept: Vec<(usize, Duration)> = Vec::new();
    for (i, (start, _)) in timings.iter().enumerate() {
        if kept.last().is_none_or(|(_, last)| *start >= *last + step) {
            kept.push((i, *start));
        }
    }
    let centis = |d: Duration| (d.as_secs_f64() * 100.0).round() as u64;
    kept.iter()
        .enumerate()
        .map(|(k, (i, start))| {
            let until = kept.get(k + 1).map_or(end, |(_, next)| *next);
            let delay = centis(until).saturating_sub(centis(*start));
            (*i, u16::try_from(delay).unwrap_or(u16::MAX))
        })
        .collect()
}

fn scaled(image: RgbaImage, size: (u32, u32)) -> RgbaImage {
    if image.dimensions() == size {
        image
    } else {
        resize(&image, size.0, size.1, FilterType::Triangle)
    }
}

/// Writes `frames` to `out` as a looping GIF.
pub fn encode_gif(frames: &FrameReader, out: &Path) -> io::Result<()> {
    let size = output_size(frames.size());
    let plan: HashMap<usize, u16> = schedule(&frames.timings(), frames.duration())
        .into_iter()
        .collect();

    // The palette, learned from every `every`-th written frame (and every
    // `stride`-th pixel of a big one), about `PALETTE_SAMPLE` pixels in all.
    let pixels = (size.0 * size.1) as usize;
    let every = (plan.len() * pixels).div_ceil(PALETTE_SAMPLE).max(1);
    let stride = pixels.div_ceil(PALETTE_SAMPLE).max(1);
    let mut sample = Vec::with_capacity(PALETTE_SAMPLE * 4);
    let written = frames
        .frames()
        .enumerate()
        .filter(|(n, _)| plan.contains_key(n));
    for (_, frame) in written.step_by(every) {
        let (_, _, image) = frame?;
        let image = scaled(image, size);
        sample.extend(
            image
                .as_raw()
                .as_chunks::<4>()
                .0
                .iter()
                .step_by(stride)
                .flatten(),
        );
        if sample.len() >= PALETTE_SAMPLE * 4 {
            break;
        }
    }
    let quant = NeuQuant::new(10, 256, &sample);
    let palette = quant.color_map_rgb();

    let width = u16::try_from(size.0).map_err(bad)?;
    let height = u16::try_from(size.1).map_err(bad)?;
    let file = BufWriter::new(File::create(out)?);
    let mut encoder = ::gif::Encoder::new(file, width, height, &palette).map_err(bad)?;
    encoder.set_repeat(::gif::Repeat::Infinite).map_err(bad)?;

    let mut lookup: HashMap<[u8; 4], u8> = HashMap::new();
    let mut previous: Option<Vec<u8>> = None;
    for (n, frame) in frames.frames().enumerate() {
        let Some(&delay) = plan.get(&n) else {
            continue;
        };
        let (_, _, image) = frame?;
        let image = scaled(image, size);
        let indices: Vec<u8> = image
            .pixels()
            .map(|p| {
                *lookup
                    .entry(p.0)
                    .or_insert_with(|| quant.index_of(&p.0) as u8)
            })
            .collect();
        // Only the part that changed since the frame before (one pixel when
        // nothing did, to carry the delay).
        let (left, top, w, h) = match &previous {
            None => (0, 0, size.0, size.1),
            Some(before) => changed_box(before, &indices, size).unwrap_or((0, 0, 1, 1)),
        };
        let mut buffer = Vec::with_capacity((w * h) as usize);
        for y in top..top + h {
            let row = (y * size.0) as usize;
            buffer.extend_from_slice(&indices[row + left as usize..row + (left + w) as usize]);
        }
        let frame = ::gif::Frame {
            delay,
            dispose: ::gif::DisposalMethod::Keep,
            left: left as u16,
            top: top as u16,
            width: w as u16,
            height: h as u16,
            buffer: buffer.into(),
            ..::gif::Frame::default()
        };
        encoder.write_frame(&frame).map_err(bad)?;
        previous = Some(indices);
    }
    Ok(())
}

/// The smallest box (left, top, width, height) holding every pixel that
/// differs between `a` and `b`, if any does.
fn changed_box(a: &[u8], b: &[u8], (w, h): (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if a[i] != b[i] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::store::FrameWriter;
    use image::{Rgba, RgbaImage};
    use std::time::Duration;

    struct Decoded {
        size: (u16, u16),
        looping: bool,
        /// Each frame's delay (centiseconds) and rectangle.
        frames: Vec<(u16, (u16, u16, u16, u16))>,
    }

    fn record(frames: &[(u64, RgbaImage)], end_ms: u64) -> (tempfile::TempDir, FrameReader) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frames.bin");
        let mut writer = FrameWriter::create(&path).unwrap();
        for (ms, image) in frames {
            writer.push(Duration::from_millis(*ms), image).unwrap();
        }
        writer.finish(Duration::from_millis(end_ms)).unwrap();
        let reader = FrameReader::open(&path).unwrap();
        (dir, reader)
    }

    fn encode(reader: &FrameReader, dir: &tempfile::TempDir) -> Decoded {
        let out = dir.path().join("out.gif");
        encode_gif(reader, &out).unwrap();
        let mut options = ::gif::DecodeOptions::new();
        options.set_color_output(::gif::ColorOutput::Indexed);
        let mut decoder = options
            .read_info(std::fs::File::open(&out).unwrap())
            .unwrap();
        let size = (decoder.width(), decoder.height());
        let mut frames = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            frames.push((
                frame.delay,
                (frame.left, frame.top, frame.width, frame.height),
            ));
        }
        let looping = decoder.repeat() == ::gif::Repeat::Infinite;
        Decoded {
            size,
            looping,
            frames,
        }
    }

    fn solid(w: u32, h: u32, v: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([v, 255 - v, v / 2, 255]))
    }

    fn total(d: &Decoded) -> u32 {
        d.frames.iter().map(|(delay, _)| u32::from(*delay)).sum()
    }

    #[test]
    fn a_gif_has_the_frames_and_total_time() {
        let (dir, reader) = record(
            &[
                (0, solid(40, 30, 0)),
                (100, solid(40, 30, 80)),
                (300, solid(40, 30, 160)),
            ],
            1000,
        );
        let gif = encode(&reader, &dir);
        assert_eq!(gif.size, (40, 30));
        assert_eq!(gif.frames.len(), 3);
        assert_eq!(total(&gif), 100);
        assert!(gif.looping);
    }

    #[test]
    fn frames_faster_than_15_fps_are_merged() {
        let frames: Vec<_> = (0..30)
            .map(|i| (i * 10, solid(20, 20, (i * 8) as u8)))
            .collect();
        let (dir, reader) = record(&frames, 300);
        let gif = encode(&reader, &dir);
        assert!(gif.frames.len() <= 5, "{} frames", gif.frames.len());
        assert_eq!(total(&gif), 30);
    }

    #[test]
    fn wide_recordings_are_scaled_to_1280() {
        let (dir, reader) = record(&[(0, solid(2000, 100, 40))], 500);
        assert_eq!(encode(&reader, &dir).size, (1280, 64));
    }

    #[test]
    fn unchanged_parts_are_not_repeated() {
        let first = solid(32, 32, 0);
        let mut second = first.clone();
        for y in 10..14 {
            for x in 20..24 {
                second.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        let (dir, reader) = record(&[(0, first), (200, second)], 400);
        let gif = encode(&reader, &dir);
        assert_eq!(gif.frames[1].1, (20, 10, 4, 4));
    }
}
