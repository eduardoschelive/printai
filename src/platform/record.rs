//! Recording a region of one monitor: frames as the screen changes, at
//! most 20 a second (DXGI through xcap), on a thread of its own. Plus the
//! folder where copied recordings wait to be pasted.

use image::RgbaImage;
use printai_editor::desktop::DeskRect;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// The recording frame-rate cap.
pub const RECORD_FPS: u32 = 20;
/// Copied recordings older than this are deleted at startup.
const CLIP_LIFETIME: Duration = Duration::from_secs(24 * 3600);

/// What the recorder sends.
pub enum RecorderEvent {
    /// The region changed; `at` is when this frame arrived.
    Frame { at: Instant, image: RgbaImage },
    /// Recording can't go on (the reason, for the user and the log).
    Failed(String),
}

/// A running recording of a monitor region. Dropping it stops it and waits
/// for its thread.
pub struct RegionRecorder {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RegionRecorder {
    /// Records `region` (global pixels) of the monitor at `monitor`
    /// (x, y, width, height in global pixels). Frames and failures arrive on
    /// the returned channel, which closes when the recorder stops.
    pub fn start(
        monitor: (i32, i32, u32, u32),
        region: DeskRect,
    ) -> Result<(RegionRecorder, Receiver<RecorderEvent>), String> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = {
            let (stop, paused) = (stop.clone(), paused.clone());
            std::thread::Builder::new()
                .name("recorder".into())
                .spawn(move || run(monitor, region, &stop, &paused, &tx, &ready_tx))
                .map_err(|e| format!("starting the recorder: {e}"))?
        };
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok((
                RegionRecorder {
                    stop,
                    paused,
                    thread: Some(thread),
                },
                rx,
            )),
            Ok(Err(e)) => Err(e),
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Err("the screen recorder didn't start".into())
            }
        }
    }

    /// Frames stop arriving until `resume`.
    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the recorder thread panicked");
        }
    }
}

impl Drop for RegionRecorder {
    fn drop(&mut self) {
        self.halt();
    }
}

/// The recorder thread: xcap's recorder lives and dies here.
fn run(
    monitor: (i32, i32, u32, u32),
    region: DeskRect,
    stop: &AtomicBool,
    paused: &AtomicBool,
    tx: &Sender<RecorderEvent>,
    ready: &Sender<Result<(), String>>,
) {
    let started = (|| {
        let target = xcap::Monitor::all()
            .map_err(|e| format!("listing monitors: {e}"))?
            .into_iter()
            .find(|m| {
                (m.x().ok(), m.y().ok(), m.width().ok(), m.height().ok())
                    == (
                        Some(monitor.0),
                        Some(monitor.1),
                        Some(monitor.2),
                        Some(monitor.3),
                    )
            })
            .ok_or("that screen is gone")?;
        let area = xcap::CaptureRegion {
            x: u32::try_from(region.x - monitor.0).map_err(|_| "area off its screen")?,
            y: u32::try_from(region.y - monitor.1).map_err(|_| "area off its screen")?,
            width: region.w,
            height: region.h,
        };
        let options = xcap::VideoRecorderOptions::default()
            .fps(RECORD_FPS)
            .region(area);
        let (recorder, frames) = target
            .video_recorder_with_options(options)
            .map_err(|e| format!("opening the screen recorder: {e}"))?;
        recorder
            .start()
            .map_err(|e| format!("starting the screen recorder: {e}"))?;
        Ok::<_, String>((recorder, frames))
    })();
    let (recorder, frames) = match started {
        Ok(parts) => {
            let _ = ready.send(Ok(()));
            parts
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    while !stop.load(Ordering::Relaxed) {
        match frames.recv_timeout(Duration::from_millis(200)) {
            Ok(frame) => {
                if paused.load(Ordering::Relaxed) {
                    continue;
                }
                let Some(image) = RgbaImage::from_raw(frame.width, frame.height, frame.raw) else {
                    continue;
                };
                let event = RecorderEvent::Frame {
                    at: Instant::now(),
                    image,
                };
                if tx.send(event).is_err() {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = tx.send(RecorderEvent::Failed("the screen recorder stopped".into()));
                break;
            }
        }
    }
    if let Err(e) = recorder.stop() {
        log::warn!("stopping the screen recorder: {e}");
    }
}

/// Where copied recordings are written: `%TEMP%\printai\clips`.
pub fn clips_dir() -> PathBuf {
    std::env::temp_dir().join("printai").join("clips")
}

/// The files among `entries` (path, last change) older than a day.
pub fn stale_clips(entries: &[(PathBuf, SystemTime)], now: SystemTime) -> Vec<PathBuf> {
    entries
        .iter()
        .filter(|(_, at)| now.duration_since(*at).is_ok_and(|age| age > CLIP_LIFETIME))
        .map(|(path, _)| path.clone())
        .collect()
}

/// Deletes copied recordings older than a day.
pub fn clean_clips() {
    let Ok(dir) = std::fs::read_dir(clips_dir()) else {
        return;
    };
    let entries: Vec<(PathBuf, SystemTime)> = dir
        .flatten()
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .collect();
    for path in stale_clips(&entries, SystemTime::now()) {
        if let Err(e) = std::fs::remove_file(&path) {
            log::warn!("deleting old clip {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn stale_clips_are_older_than_a_day() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10 * 86_400);
        let ago = |hours: u64| now - Duration::from_secs(hours * 3600);
        let entries = [
            (PathBuf::from("two-days.gif"), ago(48)),
            (PathBuf::from("fresh.mp4"), ago(23)),
            (PathBuf::from("a-bit-old.gif"), ago(25)),
        ];
        assert_eq!(
            stale_clips(&entries, now),
            [
                PathBuf::from("two-days.gif"),
                PathBuf::from("a-bit-old.gif")
            ]
        );
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::*;

    /// Needs a Windows desktop session.
    #[test]
    #[ignore]
    fn records_a_frame() {
        let monitor = xcap::Monitor::all()
            .unwrap()
            .into_iter()
            .find(|m| m.is_primary().unwrap_or(false))
            .unwrap();
        let key = (
            monitor.x().unwrap(),
            monitor.y().unwrap(),
            monitor.width().unwrap(),
            monitor.height().unwrap(),
        );
        let region = DeskRect {
            x: key.0,
            y: key.1,
            w: 100,
            h: 100,
        };
        let (recorder, events) = RegionRecorder::start(key, region).unwrap();
        let first = events.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(recorder);
        match first {
            RecorderEvent::Frame { image, .. } => assert_eq!(image.dimensions(), (100, 100)),
            RecorderEvent::Failed(e) => panic!("{e}"),
        }
    }
}
