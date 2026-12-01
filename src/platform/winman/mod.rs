//! Window management for `tile`: every Accessibility and window-server call it needs, behind
//! plain data. Nothing runs until `start`; `stop` tears it all down.
//!
//! Each regular app gets its own named thread with its own `CFRunLoop` (`thread`), where its
//! AX observer runs and every AX call to it is made (`observe`, `frame`), so a hung app blocks
//! only its own thread. AX elements never leave their app thread: the main thread sees only
//! `WinId`s, `WinInfo`s and `Change`s. App threads keep the window cache current and queue
//! changes; the first change after a `drain` calls `on_change` (on any thread), which only
//! posts an event, never borrows app state (mx-fcbc43). A title change is quiet unless the
//! window gained or lost its title (`Change::Retitled`).
//!
//! `start`, `stop`, `drain`, `snapshot`, `refresh`, `set_frames`, `focus` and `close` run on
//! the main thread and never wait on another app.

mod corner;
mod frame;
pub mod hide;
mod ids;
mod observe;
mod shared;
mod thread;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[cfg_attr(
    not(test),
    expect(unused_imports, reason = "tile's close command (flick-c2ea) calls it")
)]
pub use frame::close;
pub use frame::focus;
pub use frame::set_frames;
use shared::Shared;

use super::{Rect, ax, workspace};

/// A window, by its window-server id (`CGWindowID`). Ids stay valid across a Flick restart.
pub type WinId = u32;

/// The app a window belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct AppInfo {
    pub pid: i32,
    pub bundle_id: Option<String>,
    /// The app is hidden (⌘H).
    pub hidden: bool,
}

/// One window, as last seen by its app thread.
#[derive(Clone, Debug, PartialEq)]
pub struct WinInfo {
    pub id: WinId,
    pub app: AppInfo,
    /// Empty when the window has no title.
    pub title: String,
    /// In Accessibility coordinates; zero when the app did not say.
    pub frame: Rect,
    /// `AXStandardWindow`, `AXDialog`, … None when the window has none.
    pub subrole: Option<String>,
    pub minimized: bool,
    /// Native full screen (`AXFullScreen`).
    pub fullscreen: bool,
    /// The green full-screen button, as resizable document windows have.
    pub fullscreen_button: Button,
    pub close_button: Button,
    pub minimize_button: Button,
    /// `AXIdentifier`, set by some apps on special windows (Ghostty's quick terminal, Xcode's
    /// Open Quickly). None when the window has none.
    pub identifier: Option<String>,
    /// The window has any title-bar button (close, minimize, zoom or full screen).
    pub title_buttons: bool,
    /// The window is its app's focused or main window.
    pub focus: Focus,
    /// The window-server level (`kCGWindowLayer`): 0 for normal windows, higher for floating
    /// panels; None when the window server did not say.
    pub level: Option<i32>,
}

/// A title-bar button of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Missing,
    Disabled,
    Enabled,
}

/// Whether a window is its app's focused (`AXFocused`) and main (`AXMain`) window. Only one
/// window of an app is each at a time, but they can differ (a focused panel).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Focus {
    pub focused: bool,
    pub main: bool,
}

/// Something that happened since the last `drain`, oldest first. The cache behind `snapshot`
/// already holds its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A window appeared: it existed at `start`, its app launched, or it opened.
    Created(WinId),
    /// A window closed, or was gone when its app was rescanned.
    Destroyed(WinId),
    /// A window became its app's focused or main window; every window of that app has its
    /// `focus` read again.
    Focused(WinId),
    Minimized(WinId),
    Deminimized(WinId),
    /// A window moved or resized; `drag`: the left mouse button was down when its app said
    /// so, read on the app thread at that moment (the user may be dragging the window).
    Moved {
        id: WinId,
        drag: bool,
    },
    Resized {
        id: WinId,
        drag: bool,
    },
    /// A window's title changed (`AXTitleChanged`); only the title is read again. Queued at
    /// most once per window between drains, and it calls `on_change` only when the window
    /// gained or lost its title, so a terminal that retitles on every command does not wake
    /// the module: it rides along with the next change that does.
    Retitled(WinId),
    /// A regular app launched, or a running app turned regular (accessory to regular
    /// activation policy; seen when it activates or on a mouse up); its windows follow as
    /// `Created`.
    Launched(i32),
    /// An app quit; its windows are gone from the cache.
    Terminated(i32),
    Hidden(i32),
    Unhidden(i32),
    /// The left mouse button went up in another app (a drag or resize may have ended). Every
    /// app is rescanned too, since `AXUIElementDestroyed` does not always come.
    MouseUp,
}

/// Apps never watched: they own no windows to manage.
const SKIP_BUNDLES: [&str; 1] = ["com.apple.loginwindow"];

/// Everything `start` installed, on the main thread.
struct Session {
    shared: Arc<Shared>,
    apps: HashMap<i32, thread::App>,
    /// Workspace observers and the mouse monitor; dropping it removes them.
    _global: observe::Global,
}

impl Session {
    /// The app thread that owns window `id`.
    fn app_of(&self, id: WinId) -> Option<&thread::App> {
        self.apps.get(&self.shared.pid_of(id)?)
    }

    /// App `pid` has a thread that has not ended. A thread whose setup ran out of tries has
    /// ended: the app is watched again on its next activation or mouse up.
    fn watching(&self, pid: i32) -> bool {
        self.apps.get(&pid).is_some_and(|app| !app.ended())
    }

    /// Start an app thread for `pid`, unless it is skipped or already has a live one (an
    /// ended one is replaced). True when it started one.
    fn watch(&mut self, pid: i32, hidden: bool) -> bool {
        if self.watching(pid) {
            return false;
        }
        let bundle_id = workspace::app_identity(pid).and_then(|(id, _)| id);
        if skipped(pid, bundle_id.as_deref()) {
            return false;
        }
        self.shared.set_hidden(pid, hidden);
        let Some(app) = thread::App::spawn(pid, bundle_id, Arc::clone(&self.shared)) else {
            return false;
        };
        self.apps.insert(pid, app);
        true
    }

    /// Watch app `pid` if it is regular and not watched yet, and queue `Launched`.
    fn adopt(&mut self, pid: i32, hidden: bool) {
        if !self.watching(pid) && workspace::is_regular(pid) && self.watch(pid, hidden) {
            self.shared.push(Change::Launched(pid));
        }
    }

    /// Adopt every regular app not watched yet: an app that launched as an accessory and
    /// turned regular later had no launch notification as a regular app.
    fn adopt_regular(&mut self) {
        for app in workspace::regular_apps(std::process::id() as i32) {
            if self.watch(app.pid, app.hidden) {
                self.shared.push(Change::Launched(app.pid));
            }
        }
    }
}

thread_local! {
    /// The running session (main thread).
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

/// Flick itself and `SKIP_BUNDLES` are never watched.
fn skipped(pid: i32, bundle_id: Option<&str>) -> bool {
    pid == std::process::id() as i32 || bundle_id.is_some_and(|b| SKIP_BUNDLES.contains(&b))
}

/// Watch every regular app's windows, now and as apps launch or turn regular; `on_change`
/// (any thread) hears of the first change after each `drain`. False, and nothing installed,
/// without Accessibility permission. A second `start` keeps the running session.
pub fn start(on_change: fn()) -> bool {
    if running() {
        return true;
    }
    if !ax::is_trusted(false) {
        return false;
    }
    let shared = Arc::new(Shared::new(on_change));
    let global = observe::Global::install(observe::Hooks {
        launched,
        activated: launched,
        terminated,
        hidden,
        mouse_up: refresh_all,
    });
    let mut session = Session { shared, apps: HashMap::new(), _global: global };
    for app in workspace::regular_apps(std::process::id() as i32) {
        session.watch(app.pid, app.hidden);
    }
    SESSION.set(Some(session));
    true
}

/// Remove every observer and end every app thread. A thread stuck in a hung app ends when the
/// app answers; it reports nothing more. Does nothing when not started.
pub fn stop() {
    let Some(session) = SESSION.take() else { return };
    session.shared.stop();
    for app in session.apps.values() {
        app.stop();
    }
}

/// `start` ran and `stop` has not.
pub fn running() -> bool {
    SESSION.with_borrow(Option::is_some)
}

/// The changes since the last `drain`, oldest first.
pub fn drain() -> Vec<Change> {
    with_session(|s| s.shared.drain()).unwrap_or_default()
}

/// Every known window of every watched app, by id. Never asks an app: it reads the cache.
pub fn snapshot() -> Vec<WinInfo> {
    with_session(|s| s.shared.snapshot()).unwrap_or_default()
}

/// Ask every app thread to enumerate its windows again; what appeared or went missing comes
/// as `Created` and `Destroyed`.
pub fn refresh() {
    with_session(|s| s.apps.values().for_each(thread::App::rescan));
}

/// `f` on the session, unless there is none or it is borrowed (a re-entered callback).
fn with_session<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    SESSION.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

/// An app launched or activated: watch it if it is (now) regular.
fn launched(pid: i32) {
    with_session(|s| s.adopt(pid, false));
}

fn terminated(pid: i32) {
    with_session(|s| {
        if let Some(app) = s.apps.remove(&pid) {
            app.stop();
            s.shared.remove_app(pid);
            s.shared.push(Change::Terminated(pid));
        }
    });
}

fn hidden(pid: i32, hidden: bool) {
    with_session(|s| {
        if s.apps.contains_key(&pid) {
            s.shared.set_hidden(pid, hidden);
            s.shared.push(if hidden { Change::Hidden(pid) } else { Change::Unhidden(pid) });
        }
    });
}

/// A mouse up: rescan every app, and adopt apps that turned regular without activating.
fn refresh_all() {
    with_session(|s| {
        s.shared.push(Change::MouseUp);
        s.adopt_regular();
    });
    refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flick_and_loginwindow_are_skipped() {
        assert!(skipped(std::process::id() as i32, None));
        assert!(skipped(1, Some("com.apple.loginwindow")));
        assert!(!skipped(1, Some("com.apple.Safari")));
        assert!(!skipped(1, None));
    }

    #[test]
    fn nothing_runs_before_start() {
        assert!(!running());
        assert!(drain().is_empty());
        assert!(snapshot().is_empty());
        refresh();
        set_frames(&[(1, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })]);
        focus(1);
        close(1);
        stop();
        assert!(!running());
    }
}
