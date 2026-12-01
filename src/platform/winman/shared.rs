//! What app threads and the main thread share: the change queue behind `drain` and the
//! window cache behind `snapshot`. Every lock is held only for a copy or an insert.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use super::{Change, WinId, WinInfo};

/// What app threads and the main thread share: the change queue and the window cache.
pub(super) struct Shared {
    on_change: fn(),
    /// Set by `stop`: an app thread still finishing a job reports nothing more.
    stopped: AtomicBool,
    changes: Mutex<Queue>,
    cache: Mutex<Cache>,
}

/// The changes since the last `drain`, and whether one of them called `on_change`.
#[derive(Default)]
struct Queue {
    changes: Vec<Change>,
    woke: bool,
}

#[derive(Default)]
pub(super) struct Cache {
    windows: BTreeMap<WinId, WinInfo>,
    /// Hidden apps, kept by the main thread; `snapshot` copies it into each `AppInfo`.
    hidden: HashSet<i32>,
}

impl Shared {
    pub(super) fn new(on_change: fn()) -> Shared {
        Shared {
            on_change,
            stopped: AtomicBool::new(false),
            changes: Mutex::new(Queue::default()),
            cache: Mutex::new(Cache::default()),
        }
    }

    /// Queue `change`; the first one after a `drain` calls `on_change`.
    pub(super) fn push(&self, change: Change) {
        self.queue(change, true);
    }

    /// Queue `change` (a `Retitled` only if the same one is not waiting yet). With `wake`,
    /// call `on_change` unless a change since the last `drain` already did.
    pub(super) fn queue(&self, change: Change, wake: bool) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let call = {
            let mut q = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
            if !(matches!(change, Change::Retitled(_)) && q.changes.contains(&change)) {
                q.changes.push(change);
            }
            let call = wake && !q.woke;
            q.woke |= wake;
            call
        };
        if call {
            (self.on_change)();
        }
    }

    /// Report nothing more: an app thread still finishing a job is ignored.
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    pub(super) fn drain(&self) -> Vec<Change> {
        let mut q = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
        q.woke = false;
        std::mem::take(&mut q.changes)
    }

    /// Set known window `id`'s title and queue `Retitled`, waking only when the window gained
    /// or lost its title. Nothing when the title is the same.
    pub(super) fn retitle(&self, id: WinId, title: String) {
        let wake = self.cache(|c| {
            let w = c.windows.get_mut(&id).filter(|w| w.title != title)?;
            let wake = w.title.is_empty() != title.is_empty();
            w.title = title;
            Some(wake)
        });
        if let Some(wake) = wake {
            self.queue(Change::Retitled(id), wake);
        }
    }

    pub(super) fn cache<R>(&self, f: impl FnOnce(&mut Cache) -> R) -> R {
        f(&mut self.cache.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Store `info`, replacing what was known about that window.
    pub(super) fn put(&self, info: WinInfo) {
        self.cache(|c| c.windows.insert(info.id, info));
    }

    pub(super) fn remove(&self, id: WinId) {
        self.cache(|c| c.windows.remove(&id));
    }

    /// Forget every window of app `pid`.
    pub(super) fn remove_app(&self, pid: i32) {
        self.cache(|c| {
            c.windows.retain(|_, w| w.app.pid != pid);
            c.hidden.remove(&pid);
        });
    }

    pub(super) fn set_hidden(&self, pid: i32, hidden: bool) {
        self.cache(|c| if hidden { c.hidden.insert(pid) } else { c.hidden.remove(&pid) });
    }

    pub(super) fn pid_of(&self, id: WinId) -> Option<i32> {
        self.cache(|c| c.windows.get(&id).map(|w| w.app.pid))
    }

    pub(super) fn snapshot(&self) -> Vec<WinInfo> {
        self.cache(|c| {
            let mut out: Vec<WinInfo> = c.windows.values().cloned().collect();
            for w in &mut out {
                w.app.hidden = c.hidden.contains(&w.app.pid);
            }
            out
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::platform::Rect;
    use crate::platform::winman::{AppInfo, Button, Focus};

    static CALLS: AtomicUsize = AtomicUsize::new(0);

    fn count() {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }

    fn info(id: WinId, pid: i32) -> WinInfo {
        WinInfo {
            id,
            app: AppInfo { pid, bundle_id: Some("com.example.app".into()), hidden: false },
            title: format!("w{id}"),
            frame: Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 },
            subrole: Some("AXStandardWindow".into()),
            minimized: false,
            fullscreen: false,
            fullscreen_button: Button::Enabled,
            close_button: Button::Enabled,
            minimize_button: Button::Enabled,
            identifier: None,
            title_buttons: true,
            focus: Focus::default(),
            level: Some(0),
        }
    }

    #[test]
    fn only_the_first_change_after_a_drain_calls_on_change() {
        let shared = Shared::new(count);
        let before = CALLS.load(Ordering::SeqCst);
        shared.push(Change::Created(1));
        shared.push(Change::Moved { id: 1, drag: false });
        assert_eq!(CALLS.load(Ordering::SeqCst), before + 1);
        assert_eq!(shared.drain(), [Change::Created(1), Change::Moved { id: 1, drag: false }]);
        assert!(shared.drain().is_empty());
        shared.push(Change::MouseUp);
        assert_eq!(CALLS.load(Ordering::SeqCst), before + 2);
        shared.stop();
        shared.push(Change::Destroyed(1));
        assert_eq!(shared.drain(), [Change::MouseUp]);
    }

    static TITLE_CALLS: AtomicUsize = AtomicUsize::new(0);

    fn count_titles() {
        TITLE_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn a_title_change_wakes_only_when_the_window_gains_or_loses_its_title() {
        let shared = Shared::new(count_titles);
        let calls = || TITLE_CALLS.load(Ordering::SeqCst);
        shared.put(info(1, 10));
        shared.put(info(2, 10));
        // A chatty terminal: queued once, quiet.
        shared.retitle(1, "make".into());
        shared.retitle(1, "cargo test".into());
        shared.retitle(1, "cargo test".into());
        shared.retitle(9, "unknown".into());
        assert_eq!(calls(), 0);
        assert_eq!(shared.snapshot()[0].title, "cargo test");
        // The next change that wakes carries it.
        shared.push(Change::Moved { id: 2, drag: false });
        assert_eq!(calls(), 1);
        assert_eq!(shared.drain(), [Change::Retitled(1), Change::Moved { id: 2, drag: false }]);
        // Losing the title wakes, gaining it back does not wake twice before a drain.
        shared.retitle(2, String::new());
        assert_eq!(calls(), 2);
        shared.retitle(2, "back".into());
        shared.push(Change::Moved { id: 1, drag: false });
        assert_eq!(calls(), 2);
        assert_eq!(shared.drain(), [Change::Retitled(2), Change::Moved { id: 1, drag: false }]);
        assert!(shared.drain().is_empty());
        // A quiet change left after a drain still lets the next waking one call.
        shared.retitle(2, "quiet".into());
        shared.retitle(1, String::new());
        assert_eq!(calls(), 3);
        assert_eq!(shared.drain(), [Change::Retitled(2), Change::Retitled(1)]);
    }

    #[test]
    fn the_cache_tracks_windows_apps_and_hiding() {
        let shared = Shared::new(count);
        shared.put(info(3, 10));
        shared.put(info(1, 10));
        shared.put(info(2, 20));
        assert_eq!(shared.pid_of(2), Some(20));
        assert_eq!(shared.pid_of(9), None);
        shared.set_hidden(10, true);
        let snap = shared.snapshot();
        assert_eq!(snap.iter().map(|w| w.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(snap.iter().map(|w| w.app.hidden).collect::<Vec<_>>(), [true, false, true]);
        shared.set_hidden(10, false);
        assert!(shared.snapshot().iter().all(|w| !w.app.hidden));
        shared.remove(2);
        shared.remove_app(10);
        assert!(shared.snapshot().is_empty());
    }
}
