//! Module tests over an in-memory store and fake hooks: windows live in a thread-local list
//! that `place` and `hide` move, so no test touches a real window.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use super::workspace::Screen;
use super::*;
use crate::core::test_cx;
use crate::platform::winman::{AppInfo, Button, Focus};

mod ls;
mod mouse;
mod prefix;
mod quit;
mod survive;
mod views;

/// Where the fake `hide` parks windows; the fake `stray` rescues any window there.
const PARK_X: f64 = 5000.0;
const RESCUED: Rect = Rect { x: 100.0, y: 100.0, w: 800.0, h: 600.0 };
const LAPTOP: Rect = Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 };
const DELL: Rect = Rect { x: 1000.0, y: 0.0, w: 1000.0, h: 800.0 };

thread_local! {
    static WINDOWS: RefCell<Vec<WinInfo>> = const { RefCell::new(Vec::new()) };
    /// Hook calls, in order.
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static TRUSTED: Cell<bool> = const { Cell::new(true) };
    /// Windows the window server no longer has.
    static GONE: RefCell<HashSet<WinId>> = RefCell::new(HashSet::new());
    /// `place` returns a batch that never finishes.
    static HUNG: Cell<bool> = const { Cell::new(false) };
    static SCREENS: RefCell<Vec<Screen>> = const { RefCell::new(Vec::new()) };
    static FRONT: Cell<Option<i32>> = const { Cell::new(None) };
    static MOUSE: Cell<bool> = const { Cell::new(false) };
    /// What the fake `drain` hands over next, and where the pointer is.
    static CHANGES: RefCell<Vec<Change>> = const { RefCell::new(Vec::new()) };
    static CURSOR: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
}

fn call(line: String) {
    CALLS.with(|c| c.borrow_mut().push(line));
}

/// The hook calls since the last `calls()`.
fn calls() -> Vec<String> {
    CALLS.with(RefCell::take)
}

fn moved(frames: &[(WinId, Rect)]) {
    WINDOWS.with(|ws| {
        for w in ws.borrow_mut().iter_mut() {
            if let Some(&(_, f)) = frames.iter().find(|(id, _)| *id == w.id) {
                w.frame = f;
            }
        }
    });
}

fn ids(frames: &[(WinId, Rect)]) -> String {
    frames.iter().map(|(id, _)| id.to_string()).collect::<Vec<_>>().join(",")
}

const FAKE: Hooks = Hooks {
    start: || {
        call("start".into());
        TRUSTED.get()
    },
    stop: || call("stop".into()),
    drain: || {
        call("drain".into());
        CHANGES.with(RefCell::take)
    },
    snapshot: || WINDOWS.with(|w| w.borrow().clone()),
    place: |frames| {
        call(format!("place {}", ids(frames)));
        moved(frames);
        if HUNG.get() { Batch::pending() } else { Batch::done() }
    },
    hide: |windows| {
        call(format!("hide {}", ids(windows)));
        let parked: Vec<_> = windows.iter().map(|&(id, f)| (id, Rect { x: PARK_X, ..f })).collect();
        moved(&parked);
        Batch::done()
    },
    exists: |id| !GONE.with(|g| g.borrow().contains(&id)),
    stray: |f| (f.x == PARK_X).then_some(RESCUED),
    on_quit: |_| call("on_quit".into()),
    put_back: |db| call(format!("put_back {}", db.rsplit('/').next().unwrap_or(db))),
    log: |line| call(format!("log {line}")),
    screens: || SCREENS.with(|s| s.borrow().clone()),
    front: || FRONT.get(),
    mouse_down: || MOUSE.get(),
    cursor: || CURSOR.get(),
    focus: |id| call(format!("focus {id}")),
    close: |id| call(format!("close {id}")),
    regular: |pid| pid != ACCESSORY,
    app_name: |pid| if pid == ACCESSORY { String::new() } else { format!("App {pid}") },
};

/// The pid of an app without a Dock icon.
const ACCESSORY: i32 = 66;

fn screen(id: u32, area: Rect) -> Screen {
    Screen { id, name: format!("Display {id}"), built_in: id == 1, area }
}

fn rect(x: f64) -> Rect {
    Rect { x, y: 25.0, w: 800.0, h: 600.0 }
}

fn win(id: WinId, x: f64) -> WinInfo {
    WinInfo {
        id,
        app: AppInfo { pid: 40 + id as i32, bundle_id: Some(format!("com.example.w{id}")), hidden: false },
        title: format!("Window {id}"),
        frame: rect(x),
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

fn set_windows(windows: Vec<WinInfo>) {
    WINDOWS.with(|w| *w.borrow_mut() = windows);
}

fn push(w: WinInfo) {
    WINDOWS.with(|ws| ws.borrow_mut().push(w));
}

fn x_of(id: WinId) -> Option<f64> {
    WINDOWS.with(|w| w.borrow().iter().find(|w| w.id == id).map(|w| w.frame.x))
}

/// A fresh module and fake world with `windows` on the laptop screen; `f` runs with a
/// migrated store.
fn with_tile(windows: Vec<WinInfo>, f: impl FnOnce(&mut Tile, &mut Cx)) {
    set_windows(windows);
    TRUSTED.set(true);
    HUNG.set(false);
    FRONT.set(None);
    MOUSE.set(false);
    CURSOR.set(None);
    CHANGES.with(RefCell::take);
    SCREENS.with(|s| *s.borrow_mut() = vec![screen(1, LAPTOP)]);
    GONE.with(|g| g.borrow_mut().clear());
    calls();
    test_cx("", |cx| {
        cx.store.migrate(ID, MIGRATIONS).unwrap();
        let mut t = Tile::new(FAKE);
        f(&mut t, cx);
    });
}

fn run(t: &mut Tile, cx: &mut Cx, words: &[&str]) -> Result<String, String> {
    let args: Vec<String> = words.iter().map(|w| (*w).to_string()).collect();
    t.command(&args, cx)
}

fn changed(t: &mut Tile, cx: &mut Cx) {
    let running = t.running;
    assert_eq!(t.on_event(Event::ModuleChanged { module: ID }, cx), running);
}

fn stored(cx: &Cx) -> Vec<WinId> {
    cx.store.parked_all().iter().map(|r| r.id).collect()
}

fn parked(id: WinId, x: f64) -> Parked {
    Parked { id, pid: 1, bundle_id: None, frame: rect(x) }
}

fn ws_of(t: &Tile, id: WinId) -> Option<usize> {
    t.model.workspaces().workspace_of(id).map(workspace::Ws::number)
}

fn table(text: &str) -> Section {
    crate::config::parse(text).unwrap().section(ID).unwrap().unwrap()
}

#[test]
fn windows_tile_and_switching_parks_the_old_workspace() {
    with_tile(vec![win(1, 0.0), win(2, 300.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        assert_eq!(calls(), ["on_quit", "start", "place 1,2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(0.0), Some(500.0)));
        assert_eq!(run(t, cx, &["ws", "2"]).unwrap(), "workspace 2: 0 shown, 2 hidden");
        assert_eq!(stored(cx), [1, 2]);
        assert_eq!((x_of(1), x_of(2)), (Some(PARK_X), Some(PARK_X)));
        let log = calls();
        assert_eq!(log[0], "hide 1,2");
        assert!(log[1].starts_with("log ws 2: 2 windows in "), "{log:?}");
        // A new window joins the focused workspace, 2, and fills it.
        push(win(3, 600.0));
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 3"]);
        assert_eq!(x_of(3), Some(0.0));
        assert_eq!(run(t, cx, &["ws", "back"]).unwrap(), "workspace 1: 2 shown, 1 hidden");
        assert_eq!((x_of(1), x_of(2), x_of(3)), (Some(0.0), Some(500.0), Some(PARK_X)));
        assert_eq!(stored(cx), [3]);
        assert_eq!(calls()[..3], ["place 1,2", "hide 3", "focus 1"]);
    });
}

#[test]
fn ws_takes_next_prev_and_the_focused_workspace() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        assert_eq!(run(t, cx, &["ws", "1"]).unwrap(), "workspace 1");
        assert_eq!(run(t, cx, &["ws", "next"]).unwrap(), "workspace 2: 0 shown, 1 hidden");
        assert_eq!(run(t, cx, &["ws", "prev"]).unwrap(), "workspace 1: 1 shown, 0 hidden");
        assert_eq!(x_of(1), Some(0.0));
        // An empty workspace to an empty one: nothing to wait for, logged at once.
        run(t, cx, &["ws", "8"]).unwrap();
        calls();
        assert_eq!(run(t, cx, &["ws", "7"]).unwrap(), "workspace 7: 0 shown, 0 hidden");
        assert!(calls()[0].starts_with("log ws 7: 0 windows in "));
    });
}

#[test]
fn focus_and_move_display_verbs_and_hotkeys() {
    with_tile(vec![win(1, 0.0), win(2, 300.0)], |t, cx| {
        SCREENS.with(|s| s.borrow_mut().push(screen(2, DELL)));
        assert_eq!(t.hotkeys().len(), 22);
        t.on_event(Event::Started, cx);
        // Nothing has focus yet: moving finds no window, focus enters the tree.
        assert_eq!(run(t, cx, &["move-display", "right"]).unwrap(), "no window or no display that way");
        assert_eq!(run(t, cx, &["focus", "l"]).unwrap(), "no window that way");
        WINDOWS.with(|w| w.borrow_mut()[0].focus.focused = true);
        FRONT.set(Some(41));
        changed(t, cx);
        calls();
        assert_eq!(run(t, cx, &["focus", "right"]).unwrap(), "focused 2");
        assert_eq!(calls(), ["focus 2"]);
        assert_eq!(run(t, cx, &["focus", "up"]).unwrap(), "no window that way");
        assert_eq!(run(t, cx, &["move-display", "right"]).unwrap(), "moved 2");
        assert_eq!(x_of(2), Some(1000.0));
        assert_eq!(calls(), ["place 1,2", "focus 2"]);
        assert_eq!(ws_of(t, 2), Some(2));
    });
}

#[test]
fn hotkeys_run_the_actions() {
    let mut first = win(1, 0.0);
    first.focus.focused = true;
    with_tile(vec![first, win(2, 300.0)], |t, cx| {
        FRONT.set(Some(41));
        t.on_event(Event::Started, cx);
        calls();
        // A key that names no action does nothing.
        assert!(t.hotkey("focus-right", cx).is_none());
        assert_eq!(calls(), ["focus 2"]);
        assert!(t.hotkey("warp", cx).is_none());
        assert!(calls().is_empty());
        assert_eq!(run(t, cx, &["focus", "x"]).unwrap_err(), "tile: expected left, down, up or right, not \"x\"");
        assert_eq!(run(t, cx, &["ws", "x"]).unwrap_err(), "tile: ws: expected 1-8, next, prev or back");
    });
}

#[test]
fn a_focused_window_that_closes_hands_focus_on() {
    let mut first = win(1, 0.0);
    first.focus.focused = true;
    with_tile(vec![first, win(2, 300.0)], |t, cx| {
        FRONT.set(Some(41));
        t.on_event(Event::Started, cx);
        assert_eq!(run(t, cx, &["focus", "right"]).unwrap(), "focused 2");
        calls();
        set_windows(vec![win(1, 0.0)]);
        GONE.with(|g| g.borrow_mut().insert(2));
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 1", "focus 1"]);
        assert_eq!(x_of(1), Some(0.0));
    });
}

#[test]
fn closed_windows_leave_their_workspace_and_their_row() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        set_windows(vec![win(2, PARK_X)]);
        GONE.with(|g| g.borrow_mut().insert(1));
        changed(t, cx);
        assert_eq!(stored(cx), [2]);
        assert_eq!(ws_of(t, 1), None);
        // A closed window that comes back with the same id (a screen lock) returns to its
        // workspace, 1: parked at a corner without a row, it is rescued, then parked again.
        GONE.with(|g| g.borrow_mut().clear());
        set_windows(vec![win(1, PARK_X), win(2, PARK_X)]);
        calls();
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 1", "hide 1"]);
        assert_eq!((x_of(1), ws_of(t, 1)), (Some(PARK_X), Some(1)));
    });
}

#[test]
fn a_parked_window_the_snapshot_loses_keeps_its_row_until_it_is_gone() {
    with_tile(vec![win(1, 0.0), win(2, 300.0), win(3, 600.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        // winman stops reporting 1 and 2 (another Space, say); the window server still has both.
        set_windows(vec![win(3, PARK_X)]);
        calls();
        changed(t, cx);
        assert_eq!(calls(), ["drain"]);
        assert_eq!(stored(cx), [1, 2, 3]);
        // 1 comes back still parked: it stays on workspace 1, parked, with its row.
        set_windows(vec![win(1, PARK_X), win(3, PARK_X)]);
        changed(t, cx);
        assert_eq!(calls(), ["drain"]);
        assert_eq!((x_of(1), ws_of(t, 1), ws_of(t, 2)), (Some(PARK_X), Some(1), Some(1)));
        assert_eq!(stored(cx), [1, 2, 3]);
        // Workspace 1 shows 1 and 3, laid out without a hole for 2, which, still unreported,
        // keeps its row (flick-8f117e).
        assert_eq!(run(t, cx, &["ws", "1"]).unwrap(), "workspace 1: 2 shown, 0 hidden");
        assert_eq!(calls()[0], "place 1,3");
        assert_eq!((x_of(1), x_of(3)), (Some(0.0), Some(500.0)));
        assert_eq!(stored(cx), [2]);
        // 2 closes while unreported: its row and its workspace go; the layout stays.
        GONE.with(|g| g.borrow_mut().insert(2));
        changed(t, cx);
        assert_eq!(calls(), ["drain"]);
        assert_eq!((stored(cx), ws_of(t, 2)), (vec![], None));
    });
}

#[test]
fn a_start_after_a_crash_puts_back_what_the_last_run_parked() {
    with_tile(vec![win(1, PARK_X), win(5, PARK_X), win(6, 10.0)], |t, cx| {
        // Rows a killed Flick left: 1 is on screen, 2 closed meanwhile, 4's app has not been
        // scanned yet, 7 closes before it is.
        let rows = [parked(1, 11.0), parked(2, 22.0), parked(4, 44.0), parked(7, 77.0)];
        cx.store.parked_put(&rows).unwrap();
        GONE.with(|g| g.borrow_mut().insert(2));
        t.on_event(Event::Started, cx);
        let log = calls();
        assert_eq!(log[..3], ["on_quit", "log putting back 3 windows a previous run left parked", "start"]);
        // 1 goes back to its saved frame, 5 sat parked without a row: centred. Then all
        // three are laid out.
        assert_eq!(log[3..], ["place 1,5", "place 1,5,6"]);
        assert_eq!(stored(cx), [4, 7]);
        GONE.with(|g| g.borrow_mut().insert(7));
        push(win(4, PARK_X));
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 4", "place 1,5,6,4"]);
        assert!(stored(cx).is_empty());
        assert_eq!(t.model.tree(workspace::Ws::new(1).unwrap()).windows(), [1, 5, 6, 4]);
        // A second Started does nothing.
        t.on_event(Event::Started, cx);
        assert!(calls().is_empty());
    });
}

#[test]
fn without_accessibility_nothing_runs() {
    with_tile(vec![win(1, PARK_X)], |t, cx| {
        TRUSTED.set(false);
        cx.store.parked_put(&[parked(1, 0.0)]).unwrap();
        t.on_event(Event::Started, cx);
        let log = calls();
        assert_eq!(log[2..], ["start", "log needs Accessibility permission; windows stay where they are"]);
        changed(t, cx);
        assert!(!t.on_event(Event::DisplaysChanged, cx));
        assert!(t.hotkey("ws-2", cx).is_none());
        assert_eq!(calls(), [format!("log {NOT_RUNNING}")]);
        for verb in [&["ls"][..], &["ws", "2"], &["focus", "h"], &["move-display", "h"], &["restore"]] {
            assert_eq!(run(t, cx, verb).unwrap_err(), NOT_RUNNING);
        }
        // The rows stay for a start with permission.
        assert_eq!(stored(cx), [1]);
        assert_eq!(run(t, cx, &["ws"]).unwrap_err(), "tile: unknown command \"ws\"");
        assert_eq!(run(t, cx, &[]).unwrap_err(), "tile: missing command");
    });
}

#[test]
fn restore_puts_every_window_back_on_the_focused_workspace() {
    with_tile(vec![win(1, 0.0), win(2, 300.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "3"]).unwrap();
        calls();
        assert_eq!(run(t, cx, &["restore"]).unwrap(), "put back 2 windows");
        assert_eq!(calls(), ["place 1,2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(0.0), Some(500.0)));
        assert!(stored(cx).is_empty());
        assert_eq!((ws_of(t, 1), ws_of(t, 2)), (Some(3), Some(3)));
    });
}

#[test]
fn a_float_comes_back_where_it_was() {
    let dialog = WinInfo { subrole: Some("AXDialog".into()), ..win(9, 70.0) };
    with_tile(vec![dialog], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        assert_eq!(x_of(9), Some(PARK_X));
        calls();
        assert_eq!(run(t, cx, &["ws", "1"]).unwrap(), "workspace 1: 1 shown, 0 hidden");
        assert_eq!((calls()[0].as_str(), x_of(9)), ("place 9", Some(70.0)));
    });
}

#[test]
fn a_failed_row_write_parks_nothing() {
    set_windows(vec![win(1, 0.0)]);
    TRUSTED.set(true);
    SCREENS.with(|s| *s.borrow_mut() = vec![screen(1, LAPTOP)]);
    test_cx("", |cx| {
        // No migration: the write fails.
        let mut t = Tile::new(FAKE);
        t.on_event(Event::Started, cx);
        calls();
        let err = run(&mut t, cx, &["ws", "2"]).unwrap_err();
        assert!(err.starts_with("tile: no such table"), "{err}");
        assert_eq!(t.model.workspaces().focused().number(), 1);
        assert!(calls().is_empty());
        // A sync that would park a window logs it instead.
        t.configure(&table("[tile.pins]\n\"com.example.w2\" = 2")).unwrap();
        push(win(2, 0.0));
        changed(&mut t, cx);
        let log = calls();
        assert!(log[1].starts_with("log tile: no such table"), "{log:?}");
    });
}

#[test]
fn a_switch_is_logged_only_once_every_app_answered() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        HUNG.set(true);
        calls();
        run(t, cx, &["ws", "1"]).unwrap();
        changed(t, cx);
        assert_eq!(calls(), ["place 1", "focus 1", "drain"]);
    });
}

#[test]
fn the_table_sets_pins_and_keys() {
    let mut t = Tile::new(FAKE);
    assert!(t.configure(&table("")).is_ok());
    t.configure(&table("[tile.keys]\nws-back = \"\"\nfocus-left = \"ctrl+KeyH\"")).unwrap();
    let hotkeys = t.hotkeys();
    assert_eq!(hotkeys.len(), 21);
    assert_eq!(hotkeys[0].spec, "ctrl+KeyH");
    assert_eq!(t.configure(&table("[tile.pins]\nx = 9")).unwrap_err(), "[tile.pins] x: expected a workspace 1-8");
    assert_eq!(t.id(), ID);
    assert_eq!(t.migrations(), MIGRATIONS);
    assert!(t.verbs().starts_with("tile ls"));
}

#[test]
fn display_changes_sync_and_other_events_do_nothing() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        calls();
        assert!(!t.on_event(Event::Wake, cx));
        assert!(!t.on_event(Event::ModuleChanged { module: "kota" }, cx));
        assert!(calls().is_empty());
        SCREENS.with(|s| *s.borrow_mut() = vec![screen(1, Rect { w: 600.0, ..LAPTOP })]);
        assert!(!t.on_event(Event::DisplaysChanged, cx));
        assert_eq!(calls(), ["place 1"]);
    });
}

#[test]
fn new_windows_wait_while_the_mouse_is_down() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        MOUSE.set(true);
        t.on_event(Event::Started, cx);
        assert_eq!(ws_of(t, 1), None);
        MOUSE.set(false);
        changed(t, cx);
        assert_eq!(ws_of(t, 1), Some(1));
    });
}

#[test]
fn a_native_tab_switch_keeps_the_windows_place() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        let one = workspace::Ws::new(1).unwrap();
        assert_eq!(t.model.tree(one).windows(), [1, 2]);
        // 2's app shows another tab: the window server reports its id instead of 2's.
        WINDOWS.with(|ws| ws.borrow_mut()[1].id = 3);
        calls();
        changed(t, cx);
        assert_eq!(t.model.tree(one).windows(), [1, 3]);
        assert_eq!(calls(), ["drain"], "nothing moves");
    });
}

#[test]
fn a_reload_that_floats_an_app_takes_its_windows_out_of_the_tree() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        t.configure(&table("[tile]\nfloat = [\"com.example.w2\"]")).unwrap();
        calls();
        assert!(!t.on_event(Event::Reloaded, cx));
        assert_eq!(t.model.tree(workspace::Ws::new(1).unwrap()).windows(), [1]);
        assert_eq!(calls(), ["place 1"], "1 takes the whole screen; 2 stays where it is");
    });
}

#[test]
fn focusing_a_window_on_a_hidden_workspace_shows_that_workspace() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        push(win(2, 0.0));
        changed(t, cx);
        assert_eq!((ws_of(t, 2), x_of(1)), (Some(2), Some(PARK_X)));
        calls();
        // cmd-Tab to window 1's app: macOS focuses the parked window, and workspace 1 shows.
        WINDOWS.with(|w| w.borrow_mut()[0].focus.focused = true);
        FRONT.set(Some(41));
        changed(t, cx);
        assert_eq!(t.model.workspaces().focused().number(), 1);
        assert_eq!(calls(), ["drain", "place 1", "hide 2"]);
        assert_eq!(stored(cx), [2]);
    });
}

#[test]
fn a_reload_that_pins_an_app_elsewhere_moves_its_open_windows() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        t.configure(&table("[tile.pins]\n\"com.example.w2\" = 2")).unwrap();
        calls();
        assert!(!t.on_event(Event::Reloaded, cx));
        assert_eq!(ws_of(t, 2), Some(2));
        assert_eq!(calls(), ["place 1", "hide 2"]);
    });
}

#[test]
fn a_key_right_after_a_focus_change_acts_after_it() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        // A click focuses 2, and Hyper+2 comes before the sync: the click came first, so the
        // sync after the key does not switch back to 2's workspace.
        WINDOWS.with(|w| w.borrow_mut()[1].focus.focused = true);
        FRONT.set(Some(42));
        run(t, cx, &["ws", "2"]).unwrap();
        changed(t, cx);
        assert_eq!(t.model.workspaces().focused().number(), 2);
    });
}
