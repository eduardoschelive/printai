//! A finished recording as an MP4 (H.264), with the encoder Windows ships
//! (Media Foundation's sink writer, hardware accelerated where available).

use printai_editor::recording::store::FrameReader;
use std::path::Path;

/// Writes `frames` to `out` as an H.264 MP4. H.264 needs an even width and
/// height: an odd one loses its last column or row.
pub fn encode_mp4(frames: &FrameReader, out: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_encoder::encode(frames, out)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (frames, out);
        Err("MP4 recordings need Windows".into())
    }
}

#[cfg(target_os = "windows")]
mod windows_encoder {
    use printai_editor::recording::store::FrameReader;
    use std::path::Path;
    use windows::Win32::Media::MediaFoundation::{
        CODECAPI_AVEncCommonQuality, CODECAPI_AVEncCommonRateControlMode, IMFAttributes,
        IMFMediaType, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
        MF_VERSION, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
        MFCreateSinkWriterFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFShutdown, MFStartup,
        MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
        eAVEncCommonRateControlMode_Quality,
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::{GUID, HSTRING};

    /// The frame rate the file announces (frames carry their own times).
    const FPS: u64 = 20;

    /// The encoder's quality, 0 to 100, which it keeps whatever the
    /// picture does. A fixed bitrate starved every frame between two
    /// keyframes as soon as much moved (a game, a scrolling page) and left
    /// them smeared; at 80 they stay close to the screen, and a still
    /// screen still costs next to nothing.
    const QUALITY: u32 = 80;

    /// COM and Media Foundation, started for this thread and shut down
    /// when dropped, on every path out.
    struct Session {
        com: bool,
        mf: bool,
    }

    impl Session {
        fn start() -> Result<Session, String> {
            // SAFETY: plain initialisation for the calling thread; undone in
            // `drop` only when it succeeded.
            let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            let mut session = Session { com, mf: false };
            // SAFETY: starting Media Foundation; `drop` shuts it down.
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
                .map_err(|e| format!("starting Media Foundation: {e}"))?;
            session.mf = true;
            Ok(session)
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            if self.mf {
                // SAFETY: balances the successful MFStartup above.
                let _ = unsafe { MFShutdown() };
            }
            if self.com {
                // SAFETY: balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn pair(high: u32, low: u32) -> u64 {
        (u64::from(high) << 32) | u64::from(low)
    }

    /// A video media type of `subtype` at `width`×`height`.
    fn video_type(subtype: &GUID, width: u32, height: u32) -> windows::core::Result<IMFMediaType> {
        // SAFETY: a fresh media type, filled with attributes by value.
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
            t.SetUINT64(&MF_MT_FRAME_RATE, pair(FPS as u32, 1))?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            Ok(t)
        }
    }

    /// The encoder settings: quality based, not a fixed bitrate.
    fn encoding_parameters() -> windows::core::Result<IMFAttributes> {
        let mut params = None;
        // SAFETY: a fresh attribute store, filled with values.
        unsafe {
            MFCreateAttributes(&mut params, 2)?;
            let params = params.ok_or_else(windows::core::Error::empty)?;
            params.SetUINT32(
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_Quality.0 as u32,
            )?;
            params.SetUINT32(&CODECAPI_AVEncCommonQuality, QUALITY)?;
            Ok(params)
        }
    }

    /// Turns a Media Foundation error into a message saying what failed.
    fn fail(what: &'static str) -> impl Fn(windows::core::Error) -> String {
        move |e| format!("{what}: {e}")
    }

    /// 100-nanosecond units, as Media Foundation counts time.
    fn hns(d: std::time::Duration) -> i64 {
        i64::try_from(d.as_nanos() / 100).unwrap_or(i64::MAX)
    }

    pub fn encode(frames: &FrameReader, out: &Path) -> Result<(), String> {
        let (full_w, full_h) = frames.size();
        let (width, height) = (full_w & !1, full_h & !1);
        if width == 0 || height == 0 {
            return Err("the recording is too small for a video".into());
        }
        let _session = Session::start()?;
        let url = HSTRING::from(out.as_os_str());
        // SAFETY: the sink writer writes to `url`; no byte stream or
        // attributes are passed.
        let writer = unsafe { MFCreateSinkWriterFromURL(&url, None, None) }
            .map_err(fail("creating the video file"))?;
        // Only a hint for the file's header: the encoder aims at QUALITY.
        let bitrate = (width * height * 4).clamp(1_000_000, 12_000_000);
        let output =
            video_type(&MFVideoFormat_H264, width, height).map_err(fail("describing the video"))?;
        // SAFETY: setting a UINT32 attribute on a live media type.
        unsafe { output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate) }
            .map_err(fail("setting the bitrate"))?;
        // SAFETY: the writer and the output type are live COM objects.
        let stream =
            unsafe { writer.AddStream(&output) }.map_err(fail("adding the video stream"))?;
        let input = video_type(&MFVideoFormat_RGB32, width, height)
            .map_err(fail("describing the frames"))?;
        // Rows top to bottom (RGB32 defaults to bottom up).
        // SAFETY: setting a UINT32 attribute on a live media type.
        unsafe { input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width * 4) }
            .map_err(fail("setting the frame layout"))?;
        // An encoder that turns the settings down still gets to encode,
        // at its default fixed bitrate.
        let params = encoding_parameters().map_err(fail("describing the encoding"))?;
        // SAFETY: live writer, input type and attribute store.
        let tuned = unsafe { writer.SetInputMediaType(stream, &input, &params) };
        if tuned.is_err() {
            // SAFETY: as above, without encoding parameters.
            unsafe { writer.SetInputMediaType(stream, &input, None) }
                .map_err(fail("setting the frame format"))?;
        }
        // SAFETY: the writer is fully configured.
        unsafe { writer.BeginWriting() }.map_err(fail("starting the video"))?;

        let len = width * height * 4;
        for frame in frames.frames() {
            let (start, shown, image) = frame.map_err(|e| format!("reading a frame: {e}"))?;
            // SAFETY: a fresh buffer of `len` bytes, locked while the BGRA
            // rows are copied in and unlocked before it is used.
            let buffer = unsafe {
                let buffer = MFCreateMemoryBuffer(len).map_err(fail("making a frame buffer"))?;
                let mut data: *mut u8 = std::ptr::null_mut();
                buffer
                    .Lock(&mut data, None, None)
                    .map_err(fail("filling a frame"))?;
                let dst = std::slice::from_raw_parts_mut(data, len as usize);
                for y in 0..height {
                    for x in 0..width {
                        let [r, g, b, _] = image.get_pixel(x, y).0;
                        let at = ((y * width + x) * 4) as usize;
                        dst[at..at + 4].copy_from_slice(&[b, g, r, 255]);
                    }
                }
                buffer.Unlock().map_err(fail("filling a frame"))?;
                buffer
                    .SetCurrentLength(len)
                    .map_err(fail("filling a frame"))?;
                buffer
            };
            // SAFETY: live sample and buffer; times in 100 ns units.
            unsafe {
                let sample = MFCreateSample().map_err(fail("making a frame"))?;
                sample.AddBuffer(&buffer).map_err(fail("making a frame"))?;
                sample
                    .SetSampleTime(hns(start))
                    .map_err(fail("timing a frame"))?;
                sample
                    .SetSampleDuration(hns(shown).max(1))
                    .map_err(fail("timing a frame"))?;
                writer
                    .WriteSample(stream, &sample)
                    .map_err(fail("writing a frame"))?;
            }
        }
        // SAFETY: every sample is written; this closes the file.
        unsafe { writer.Finalize() }.map_err(fail("finishing the video"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use printai_editor::recording::store::{FrameReader, FrameWriter};
    use std::time::Duration;

    #[test]
    fn an_odd_sized_recording_becomes_an_even_mp4() {
        let dir = tempfile::tempdir().unwrap();
        let frames_path = dir.path().join("frames.bin");
        let mut writer = FrameWriter::create(&frames_path).unwrap();
        for i in 0..15u32 {
            let image = RgbaImage::from_fn(65, 37, |x, y| {
                let inside = (x / 8 == i % 8) && y < 16;
                if inside {
                    Rgba([239, 68, 68, 255])
                } else {
                    Rgba([30, 30, 40, 255])
                }
            });
            writer
                .push(Duration::from_millis(u64::from(i) * 50), &image)
                .unwrap();
        }
        writer.finish(Duration::from_secs(1)).unwrap();
        let reader = FrameReader::open(&frames_path).unwrap();

        let out = dir.path().join("out.mp4");
        encode_mp4(&reader, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 1024, "{} bytes", bytes.len());
        assert_eq!(&bytes[4..8], b"ftyp");
    }
}
