//! Holding windows that leave winman's snapshot while the screen is locked or the Mac sleeps:
//! AX reports every window destroyed on a lock or a fast user switch, then the same windows
//! again once the session is back, one app at a time. Such a window keeps its workspace and
//! its place in the model until a grace period after the unlock or wake; one still missing
//! then is forgotten (and `cache` still puts it back if it returns later). Pure Rust: the
//! time comes in.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::WinId;
use crate::core::Event;

/// How long after an unlock or a wake missing windows are still held.
pub const GRACE: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub struct Suspend {
    locked: bool,
    asleep: bool,
    /// The grace period after the last unlock or wake ends then.
    until: Option<Instant>,
    held: BTreeSet<WinId>,
}

impl Suspend {
    /// Follow lock, unlock, sleep and wake at `now`; true for an unlock or a wake, after
    /// which the caller catches up.
    pub fn follow(&mut self, event: &Event, now: Instant) -> bool {
        match event {
            Event::Locked => self.locked = true,
            Event::Sleep => self.asleep = true,
            Event::Unlocked => self.locked = false,
            Event::Wake => self.asleep = false,
            _ => return false,
        }
        let ended = matches!(event, Event::Unlocked | Event::Wake);
        if ended {
            self.until = Some(now + GRACE);
        }
        ended
    }

    /// Of the windows that just left the snapshot (`gone`), those to forget at `now`:
    /// none while locked, asleep or in the grace period, which hold them instead; after it,
    /// the held ones winman still does not report (`live` is false) as well.
    pub fn forget(&mut self, gone: Vec<WinId>, live: impl Fn(WinId) -> bool, now: Instant) -> Vec<WinId> {
        self.held.retain(|w| !live(*w));
        if self.locked || self.asleep || self.until.is_some_and(|u| now < u) {
            self.held.extend(gone);
            return vec![];
        }
        self.until = None;
        let mut out: Vec<WinId> = std::mem::take(&mut self.held).into_iter().collect();
        out.extend(gone);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_held_from_a_lock_until_the_grace_after_the_unlock() {
        let mut s = Suspend::default();
        let t0 = Instant::now();
        assert_eq!(s.forget(vec![1], |_| false, t0), [1]);
        assert!(!s.follow(&Event::Locked, t0));
        assert!(!s.follow(&Event::Sleep, t0));
        assert!(!s.follow(&Event::Started, t0));
        assert!(s.forget(vec![2, 3, 4], |_| false, t0).is_empty());
        // Wake while still locked: still held, however long it takes.
        assert!(s.follow(&Event::Wake, t0));
        assert!(s.forget(vec![], |_| false, t0 + GRACE * 2).is_empty());
        let back = t0 + GRACE * 3;
        assert!(s.follow(&Event::Unlocked, back));
        // 2 is back; 5 leaves during the grace.
        assert!(s.forget(vec![5], |w| w == 2, back + GRACE / 2).is_empty());
        assert_eq!(s.forget(vec![6], |_| false, back + GRACE), [3, 4, 5, 6]);
        assert_eq!(s.forget(vec![7], |_| false, back + GRACE), [7]);
    }
}
