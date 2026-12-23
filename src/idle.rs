//! Handing memory back to Windows once printaí goes idle. Showing a capture
//! makes the graphics driver keep tens of megabytes for good (deleting the
//! textures, finishing the GPU's work or even new windows and contexts give
//! nothing back), so once nothing is on screen for a moment the app's
//! pages go back to Windows to use elsewhere; only what the next capture
//! touches comes back.

use std::time::{Duration, Instant};

/// How long nothing must be on screen before the memory goes back.
pub const IDLE_FOR: Duration = Duration::from_secs(2);

/// What to do now about idle memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Nothing, until something changes.
    Wait,
    /// Hand the memory back now.
    Release,
    /// Check again then.
    WakeAt(Instant),
}

/// Watches for the app going idle: memory goes back once per idle spell.
#[derive(Debug, Default)]
pub struct IdleRelease {
    since: Option<Instant>,
    released: bool,
}

impl IdleRelease {
    /// `busy`: something is on screen or a recording runs.
    pub fn step(&mut self, busy: bool, now: Instant) -> Step {
        if busy {
            *self = Self::default();
            return Step::Wait;
        }
        if self.released {
            return Step::Wait;
        }
        let due = *self.since.get_or_insert(now) + IDLE_FOR;
        if now >= due {
            self.released = true;
            Step::Release
        } else {
            Step::WakeAt(due)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_goes_back_once_after_a_quiet_moment() {
        let t0 = Instant::now();
        let mut idle = IdleRelease::default();
        assert_eq!(idle.step(false, t0), Step::WakeAt(t0 + IDLE_FOR));
        let later = t0 + Duration::from_millis(500);
        assert_eq!(idle.step(false, later), Step::WakeAt(t0 + IDLE_FOR));
        assert_eq!(idle.step(false, t0 + IDLE_FOR), Step::Release);
        assert_eq!(idle.step(false, t0 + IDLE_FOR * 3), Step::Wait, "once");
    }

    #[test]
    fn being_busy_starts_the_wait_over() {
        let t0 = Instant::now();
        let mut idle = IdleRelease::default();
        idle.step(false, t0);
        assert_eq!(idle.step(true, t0 + Duration::from_secs(1)), Step::Wait);
        let back = t0 + Duration::from_secs(5);
        assert_eq!(idle.step(false, back), Step::WakeAt(back + IDLE_FOR));
        // After a release, the next busy spell earns another one.
        assert_eq!(idle.step(false, back + IDLE_FOR), Step::Release);
        idle.step(true, back + IDLE_FOR * 2);
        let again = back + IDLE_FOR * 3;
        idle.step(false, again);
        assert_eq!(idle.step(false, again + IDLE_FOR), Step::Release);
    }
}
