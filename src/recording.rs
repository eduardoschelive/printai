//! A recording in progress: frames from the screen recorder, composed with
//! the drawings as they are now and the cursor, written to a temp file on a
//! thread of its own; paused time left out.

use crate::platform::record::{RecorderEvent, RegionRecorder};
use image::RgbaImage;
use printai_editor::annotation::Annotation;
use printai_editor::desktop::DeskRect;
use printai_editor::recording::compose::{CursorAt, CursorImage, compose};
use printai_editor::recording::store::{FrameReader, FrameWriter};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A recording pauses itself after this much recorded time.
pub const RECORDING_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Recorded time: wall time since the start, pauses left out.
#[derive(Debug, Clone)]
pub struct RecordingClock {
    started: Instant,
    paused_for: Duration,
    paused_since: Option<Instant>,
}

impl RecordingClock {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            paused_for: Duration::ZERO,
            paused_since: None,
        }
    }

    pub fn pause(&mut self, now: Instant) {
        self.paused_since.get_or_insert(now);
    }

    pub fn resume(&mut self, now: Instant) {
        if let Some(since) = self.paused_since.take() {
            self.paused_for += now.saturating_duration_since(since);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused_since.is_some()
    }

    /// How much has been recorded by `now`.
    pub fn recorded(&self, now: Instant) -> Duration {
        let paused_now = self
            .paused_since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        now.saturating_duration_since(self.started)
            .saturating_sub(self.paused_for + paused_now)
    }

    /// Where a frame that arrived `at` (while recording) falls in the
    /// recording.
    pub fn recorded_at(&self, at: Instant) -> Duration {
        at.saturating_duration_since(self.started)
            .saturating_sub(self.paused_for)
    }
}

/// Where frames come from: the screen recorder, or a test's list.
pub trait FrameSource: Send {
    fn try_next(&mut self) -> Option<RecorderEvent>;
    fn pause(&mut self);
    fn resume(&mut self);
}

/// The screen recorder as a frame source.
struct Live {
    recorder: RegionRecorder,
    events: Receiver<RecorderEvent>,
}

impl FrameSource for Live {
    fn try_next(&mut self) -> Option<RecorderEvent> {
        self.events.try_recv().ok()
    }

    fn pause(&mut self) {
        self.recorder.pause();
    }

    fn resume(&mut self) {
        self.recorder.resume();
    }
}

/// What a recording has to say on a tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    Running,
    /// `RECORDING_LIMIT` reached: now paused.
    HitLimit,
    /// The recorder stopped (the reason): now paused, what was recorded is
    /// kept.
    Failed(String),
}

/// Reads the cursor: its picture and where it points.
pub type CursorReader = fn() -> Option<(CursorImage, (i32, i32))>;

/// What the interface and the frame thread share.
struct Shared {
    clock: Mutex<RecordingClock>,
    /// The drawings to show, and whether one is being drawn (the cursor is
    /// left out then).
    drawings: Mutex<(Vec<Annotation>, bool)>,
    failure: Mutex<Option<String>>,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct RecordingSession {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<std::io::Result<FrameWriter>>>,
    path: PathBuf,
}

impl RecordingSession {
    /// Records `region` (global pixels) of the monitor `monitor` (x, y,
    /// width, height) into the temp file `path`. The first frame is taken
    /// right away, so there is always one.
    pub fn start(
        monitor: (i32, i32, u32, u32),
        region: DeskRect,
        path: PathBuf,
    ) -> Result<Self, String> {
        let first = region_now(monitor, region)?;
        let (recorder, events) = RegionRecorder::start(monitor, region)?;
        Self::start_with(
            Box::new(Live { recorder, events }),
            first,
            (region.x, region.y),
            path,
            crate::platform::cursor::cursor_now,
            Instant::now(),
        )
    }

    /// Like `start`, with the frames from `source`, `first` as the first
    /// frame (its top-left pixel at `origin` on the desktop) and the cursor
    /// from `cursor`.
    pub fn start_with(
        mut source: Box<dyn FrameSource>,
        mut first: RgbaImage,
        origin: (i32, i32),
        path: PathBuf,
        cursor: CursorReader,
        now: Instant,
    ) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("making {}: {e}", parent.display()))?;
        }
        let mut writer =
            FrameWriter::create(&path).map_err(|e| format!("creating {}: {e}", path.display()))?;
        let pointer = cursor();
        compose(&mut first, origin, &[], pointer.as_ref().map(at));
        writer
            .push(Duration::ZERO, &first)
            .map_err(|e| format!("writing the first frame: {e}"))?;
        let shared = Arc::new(Shared {
            clock: Mutex::new(RecordingClock::new(now)),
            drawings: Mutex::new((Vec::new(), false)),
            failure: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let worker = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("recording".into())
                .spawn(move || frames(source.as_mut(), writer, &shared, origin, cursor))
                .map_err(|e| format!("starting the recording thread: {e}"))?
        };
        Ok(Self {
            shared,
            worker: Some(worker),
            path,
        })
    }

    pub fn is_paused(&self) -> bool {
        lock(&self.shared.clock).is_paused()
    }

    pub fn recorded(&self, now: Instant) -> Duration {
        lock(&self.shared.clock).recorded(now)
    }

    pub fn toggle_pause(&mut self, now: Instant) {
        let mut clock = lock(&self.shared.clock);
        if clock.is_paused() {
            clock.resume(now);
        } else {
            clock.pause(now);
        }
    }

    /// The drawings frames show from now on, and whether one is being drawn.
    pub fn set_annotations(&self, snapshot: Vec<Annotation>, drawing: bool) {
        *lock(&self.shared.drawings) = (snapshot, drawing);
    }

    /// Checks the limit and the recorder; pauses when either says so.
    pub fn poll(&mut self, now: Instant) -> SessionEvent {
        if let Some(reason) = lock(&self.shared.failure).take() {
            lock(&self.shared.clock).pause(now);
            return SessionEvent::Failed(reason);
        }
        let mut clock = lock(&self.shared.clock);
        if !clock.is_paused() && clock.recorded(now) >= RECORDING_LIMIT {
            clock.pause(now);
            return SessionEvent::HitLimit;
        }
        SessionEvent::Running
    }

    /// Stops recording and returns what was recorded.
    pub fn finish(mut self, now: Instant) -> Result<FrameReader, String> {
        let end = {
            let mut clock = lock(&self.shared.clock);
            clock.pause(now);
            clock.recorded(now)
        };
        let writer = self.stop_worker()?;
        writer
            .finish(end)
            .map_err(|e| format!("closing the recording: {e}"))?;
        FrameReader::open(&self.path).map_err(|e| format!("reading the recording back: {e}"))
    }

    /// Stops recording and deletes what was recorded.
    pub fn discard(mut self) {
        if let Err(e) = self.stop_worker() {
            log::warn!("stopping a discarded recording: {e}");
        }
        if let Err(e) = std::fs::remove_file(&self.path) {
            log::warn!("deleting {}: {e}", self.path.display());
        }
    }

    fn stop_worker(&mut self) -> Result<FrameWriter, String> {
        self.shared.stop.store(true, Ordering::Relaxed);
        let worker = self.worker.take().ok_or("the recording already stopped")?;
        worker
            .join()
            .map_err(|_| "the recording thread panicked".to_owned())?
            .map_err(|e| format!("writing the recording: {e}"))
    }
}

impl Drop for RecordingSession {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.stop_worker();
        }
    }
}

fn at((cursor, pos): &(CursorImage, (i32, i32))) -> CursorAt<'_> {
    CursorAt { cursor, pos: *pos }
}

/// The frame thread: composes each new frame and appends it, until told to
/// stop or the recorder fails.
fn frames(
    source: &mut dyn FrameSource,
    mut writer: FrameWriter,
    shared: &Shared,
    origin: (i32, i32),
    cursor: CursorReader,
) -> std::io::Result<FrameWriter> {
    let mut was_paused = false;
    while !shared.stop.load(Ordering::Relaxed) {
        let paused = lock(&shared.clock).is_paused();
        if paused != was_paused {
            if paused {
                source.pause();
            } else {
                source.resume();
            }
            was_paused = paused;
        }
        match source.try_next() {
            Some(RecorderEvent::Frame {
                at: arrived,
                mut image,
            }) => {
                let when = {
                    let clock = lock(&shared.clock);
                    if clock.is_paused() {
                        continue;
                    }
                    clock.recorded_at(arrived)
                };
                let (drawings, drawing) = lock(&shared.drawings).clone();
                let pointer = if drawing { None } else { cursor() };
                compose(&mut image, origin, &drawings, pointer.as_ref().map(at));
                writer.push(when, &image)?;
            }
            Some(RecorderEvent::Failed(reason)) => {
                *lock(&shared.failure) = Some(reason);
                break;
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    Ok(writer)
}

/// `region` of the monitor at `monitor`, captured now (the first frame).
fn region_now(monitor: (i32, i32, u32, u32), region: DeskRect) -> Result<RgbaImage, String> {
    let capture = crate::platform::capture::capture_all()?
        .into_iter()
        .find(|c| (c.x, c.y) == (monitor.0, monitor.1))
        .ok_or("that screen is gone")?;
    let x = u32::try_from(region.x - monitor.0).map_err(|_| "area off its screen")?;
    let y = u32::try_from(region.y - monitor.1).map_err(|_| "area off its screen")?;
    Ok(image::imageops::crop_imm(&capture.image, x, y, region.w, region.h).to_image())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    /// Replays events, then nothing.
    struct Replay(VecDeque<RecorderEvent>);

    impl FrameSource for Replay {
        fn try_next(&mut self) -> Option<RecorderEvent> {
            self.0.pop_front()
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
    }

    fn frame(shade: u8) -> RgbaImage {
        RgbaImage::from_pixel(8, 6, Rgba([shade, 0, 0, 255]))
    }

    fn no_cursor() -> Option<(CursorImage, (i32, i32))> {
        None
    }

    fn session(
        events: Vec<RecorderEvent>,
        dir: &tempfile::TempDir,
        now: Instant,
    ) -> RecordingSession {
        RecordingSession::start_with(
            Box::new(Replay(events.into())),
            frame(0),
            (0, 0),
            dir.path().join("frames.bin"),
            no_cursor,
            now,
        )
        .unwrap()
    }

    #[test]
    fn recorded_time_skips_pauses() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut clock = RecordingClock::new(t0);
        clock.pause(t0 + s(3));
        assert!(clock.is_paused());
        clock.resume(t0 + s(10));
        assert_eq!(clock.recorded(t0 + s(12)), s(5));
        assert_eq!(clock.recorded_at(t0 + s(11)), s(4));
    }

    #[test]
    fn a_session_always_has_a_frame() {
        let dir = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut recording = session(vec![], &dir, now);
        recording.toggle_pause(now);
        let reader = recording.finish(now).unwrap();
        assert_eq!(reader.frame_count(), 1);
    }

    #[test]
    fn a_failed_recorder_pauses_and_keeps_what_was_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let later = |ms| now + Duration::from_millis(ms);
        let events = vec![
            RecorderEvent::Frame {
                at: later(100),
                image: frame(10),
            },
            RecorderEvent::Frame {
                at: later(200),
                image: frame(20),
            },
            RecorderEvent::Failed("gone".into()),
        ];
        let mut recording = session(events, &dir, now);
        let deadline = Instant::now() + Duration::from_secs(2);
        let event = loop {
            match recording.poll(Instant::now()) {
                SessionEvent::Running if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                other => break other,
            }
        };
        assert_eq!(event, SessionEvent::Failed("gone".into()));
        assert!(recording.is_paused());
        let reader = recording.finish(Instant::now()).unwrap();
        assert_eq!(reader.frame_count(), 3);
    }

    #[test]
    fn recording_pauses_itself_at_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut recording = session(vec![], &dir, now);
        assert_eq!(
            recording.poll(now + Duration::from_secs(60)),
            SessionEvent::Running
        );
        assert_eq!(
            recording.poll(now + RECORDING_LIMIT),
            SessionEvent::HitLimit
        );
        assert!(recording.is_paused());
    }
}
