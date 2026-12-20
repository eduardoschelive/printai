//! Recorded frames kept on disk while recording: each one losslessly
//! compressed (QOI) with the moment it appeared, so a long recording costs
//! disk instead of memory and the format can be picked when it ends.
//!
//! Layout: the magic `PRREC1\0\0`, the frame width and height (`u32` LE);
//! then per frame `b'F'`, its start in microseconds (`u64` LE), the QOI
//! length (`u32` LE) and the QOI bytes; then `b'E'` and when the last frame
//! stops showing, in microseconds (`u64` LE).

use image::RgbaImage;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAGIC: &[u8; 8] = b"PRREC1\0\0";
const FRAME: u8 = b'F';
const END: u8 = b'E';

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_owned())
}

fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

/// Appends recorded frames to a file.
pub struct FrameWriter {
    out: BufWriter<File>,
    size: Option<(u32, u32)>,
    last: Duration,
}

impl FrameWriter {
    pub fn create(path: &Path) -> io::Result<FrameWriter> {
        let mut out = BufWriter::new(File::create(path)?);
        out.write_all(MAGIC)?;
        // The size is written with the first frame.
        out.write_all(&[0; 8])?;
        Ok(FrameWriter {
            out,
            size: None,
            last: Duration::ZERO,
        })
    }

    /// Adds `frame`, shown from `at` (recorded time, pauses left out; never
    /// before the previous frame). Every frame has the first one's size.
    pub fn push(&mut self, at: Duration, frame: &RgbaImage) -> io::Result<()> {
        let size = frame.dimensions();
        match self.size {
            None => {
                self.size = Some(size);
                // `BufWriter` flushes what it holds before seeking.
                self.out.seek(SeekFrom::Start(MAGIC.len() as u64))?;
                self.out.write_all(&size.0.to_le_bytes())?;
                self.out.write_all(&size.1.to_le_bytes())?;
                self.out.seek(SeekFrom::End(0))?;
            }
            Some(first) if first != size => return Err(bad("frame size changed")),
            Some(_) => {}
        }
        let at = at.max(self.last);
        self.last = at;
        let qoi =
            qoi::encode_to_vec(frame.as_raw(), size.0, size.1).map_err(|e| bad(&e.to_string()))?;
        let len = u32::try_from(qoi.len()).map_err(|_| bad("frame too large"))?;
        self.out.write_all(&[FRAME])?;
        self.out.write_all(&micros(at).to_le_bytes())?;
        self.out.write_all(&len.to_le_bytes())?;
        self.out.write_all(&qoi)
    }

    /// Closes the recording: the last frame shows until `end`.
    pub fn finish(mut self, end: Duration) -> io::Result<()> {
        self.out.write_all(&[END])?;
        self.out
            .write_all(&micros(end.max(self.last)).to_le_bytes())?;
        self.out.flush()
    }
}

/// Reads a finished recording back, frame by frame.
pub struct FrameReader {
    path: PathBuf,
    size: (u32, u32),
    /// Each frame's start and where its QOI bytes are.
    index: Vec<(Duration, u64, u32)>,
    end: Duration,
}

fn read_u32(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}

impl FrameReader {
    pub fn open(path: &Path) -> io::Result<FrameReader> {
        let mut r = BufReader::new(File::open(path)?);
        let mut magic = [0; 8];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(bad("not a printai recording"));
        }
        let size = (read_u32(&mut r)?, read_u32(&mut r)?);
        let mut index = Vec::new();
        let mut pos = (MAGIC.len() + 8) as u64;
        loop {
            let mut tag = [0; 1];
            r.read_exact(&mut tag)?;
            match tag[0] {
                FRAME => {
                    let start = Duration::from_micros(read_u64(&mut r)?);
                    let len = read_u32(&mut r)?;
                    pos += 1 + 8 + 4;
                    index.push((start, pos, len));
                    r.seek_relative(i64::from(len))?;
                    pos += u64::from(len);
                }
                END => {
                    let end = Duration::from_micros(read_u64(&mut r)?);
                    return Ok(FrameReader {
                        path: path.to_owned(),
                        size,
                        index,
                        end,
                    });
                }
                _ => return Err(bad("damaged recording")),
            }
        }
    }

    pub fn frame_count(&self) -> usize {
        self.index.len()
    }

    /// When the last frame stops showing: the recording's length.
    pub fn duration(&self) -> Duration {
        self.end
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Each frame's start and how long it shows, without decoding it.
    pub fn timings(&self) -> Vec<(Duration, Duration)> {
        self.index
            .iter()
            .enumerate()
            .map(|(i, (start, ..))| {
                let next = self.index.get(i + 1).map_or(self.end, |(t, ..)| *t);
                (*start, next.saturating_sub(*start))
            })
            .collect()
    }

    /// The frames in order, each with when it appears and how long it shows.
    pub fn frames(&self) -> impl Iterator<Item = io::Result<(Duration, Duration, RgbaImage)>> + '_ {
        let mut file = File::open(&self.path).map(BufReader::new);
        self.index
            .iter()
            .enumerate()
            .map(move |(i, &(start, pos, len))| {
                let file = file
                    .as_mut()
                    .map_err(|e| io::Error::new(e.kind(), e.to_string()))?;
                file.seek(SeekFrom::Start(pos))?;
                let mut qoi = vec![0; len as usize];
                file.read_exact(&mut qoi)?;
                let (header, pixels) = qoi::decode_to_vec(&qoi).map_err(|e| bad(&e.to_string()))?;
                let image = RgbaImage::from_raw(header.width, header.height, pixels)
                    .ok_or_else(|| bad("frame pixels don't match its size"))?;
                let next = self.index.get(i + 1).map_or(self.end, |(t, ..)| *t);
                Ok((start, next.saturating_sub(start), image))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::time::Duration;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn frame(w: u32, h: u32, shade: u8) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([shade, x as u8, y as u8, 255]))
    }

    #[test]
    fn frames_read_back_in_order_with_how_long_each_shows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frames.bin");
        let frames = [frame(8, 6, 10), frame(8, 6, 20), frame(8, 6, 30)];
        let mut writer = FrameWriter::create(&path).unwrap();
        for (at, f) in [ms(0), ms(100), ms(250)].into_iter().zip(&frames) {
            writer.push(at, f).unwrap();
        }
        writer.finish(ms(1000)).unwrap();

        let reader = FrameReader::open(&path).unwrap();
        assert_eq!(reader.frame_count(), 3);
        assert_eq!(reader.size(), (8, 6));
        assert_eq!(reader.duration(), ms(1000));
        let read: Vec<_> = reader.frames().map(Result::unwrap).collect();
        let timing: Vec<_> = read
            .iter()
            .map(|(start, shown, _)| (*start, *shown))
            .collect();
        assert_eq!(
            timing,
            [(ms(0), ms(100)), (ms(100), ms(150)), (ms(250), ms(750))]
        );
        for ((_, _, image), original) in read.iter().zip(&frames) {
            assert_eq!(image, original);
        }
    }

    #[test]
    fn a_static_screen_keeps_its_one_frame_until_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frames.bin");
        let mut writer = FrameWriter::create(&path).unwrap();
        writer.push(ms(0), &frame(4, 4, 1)).unwrap();
        writer.finish(Duration::from_secs(8)).unwrap();

        let reader = FrameReader::open(&path).unwrap();
        assert_eq!(reader.duration(), Duration::from_secs(8));
        let read: Vec<_> = reader.frames().map(Result::unwrap).collect();
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].1, Duration::from_secs(8));
    }

    #[test]
    fn a_frame_of_another_size_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frames.bin");
        let mut writer = FrameWriter::create(&path).unwrap();
        writer.push(ms(0), &frame(4, 4, 1)).unwrap();
        assert!(writer.push(ms(50), &frame(5, 4, 1)).is_err());
    }
}
