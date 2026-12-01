//! tile: Flick's tiling window manager, replacing `AeroSpace` (plan pl-41fb). Opt-in
//! (`modules::OPT_IN`): registered only when `[tile]` sets a key (`settings`).
//!
//! Eight workspaces, each pinned to a screen (`workspace`), each a split tree of tiles
//! (`tree`) laid out in its screen's area (`layout`), plus floats. winman reports every
//! window; each change posts `ModuleChanged`, and `sync` catches up: `park` keeps the
//! crash-safe record of parked windows, `reconcile` updates the model (rules, pins, focus
//! from macOS) and says which windows to place, bring back and park. Hotkeys and verbs
//! (`keys`) focus the window that way (`nav`), switch workspaces and move a window to
//! another display. `tile ls` shows the trees (`ls`). A mouse drag of the focused window
//! swaps, moves or resizes tiles (`reconcile::mouse`), from winman's drained changes.
//!
//! Hiding parks a window 1 px inside a screen corner (`platform::winman::hide`). Crash
//! safety: a window's row goes into `tile_hidden` (`store`) before it is parked and leaves
//! once it is back. Quit (menu, `quit`, SIGTERM) and a reload that turns tile off put every
//! parked window back; after a `kill -9`, `Started` puts back the rows whose window still
//! exists as winman reports it. Real platform calls sit behind `wire::Hooks`.

mod cache;
mod keys;
pub mod layout;
mod ls;
pub mod nav;
mod park;
mod reconcile;
pub mod rules;
mod settings;
mod store;
mod suspend;
#[cfg(test)]
mod tests;
#[cfg_attr(not(test), expect(dead_code, reason = "tile's prefix commands (flick-c2ea) use the rest"))]
pub mod tree;
mod wire;
#[cfg_attr(not(test), expect(dead_code, reason = "tile's later steps use the rest"))]
pub mod workspace;

/// A window, by its window-server id: winman's `WinId`, which every part of tile uses.
pub use crate::platform::winman::WinId;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::config::Section;
use crate::core::store::Store;
use crate::core::{Binding, Cx, Event, ListView, Module, unknown_verb};
use crate::platform::Rect;
use crate::platform::winman::{Change, WinInfo};
use crate::platform::winman::hide::Batch;
use keys::Action;
use park::Parking;
use reconcile::{Model, World};
use store::{MIGRATIONS, Parked, TileStore};
use suspend::Suspend;
use wire::Hooks;

const ID: &str = "tile";
const NOT_RUNNING: &str = "tile: not running: Flick needs Accessibility permission";
/// How long putting windows back at quit waits for their apps.
const QUIT_WAIT: Duration = Duration::from_secs(2);

pub struct Tile {
    hooks: Hooks,
    model: Model,
    parking: Parking,
    /// `[tile.keys]`.
    keys: BTreeMap<String, String>,
    /// `Started` arrived (a reload builds throwaway instances that never start).
    started: bool,
    /// winman runs: Accessibility permission was there at `Started`.
    running: bool,
    /// flick.db's path, for `Drop`; None for an in-memory store.
    db: Option<String>,
    /// The last workspace switch, while its frame sets are out.
    switching: Option<Switching>,
    /// Lock and sleep hold the windows AX loses meanwhile.
    suspend: Suspend,
}

struct Switching {
    to: usize,
    at: Instant,
    windows: usize,
    batches: Vec<Batch>,
}

/// What `apply` sent out.
struct Applied {
    batches: Vec<Batch>,
    shown: usize,
    hidden: usize,
}

impl Default for Tile {
    fn default() -> Self {
        Tile::new(wire::HOOKS)
    }
}

/// Teardown (a reload turned tile off): put every parked window back, then stop watching.
impl Drop for Tile {
    fn drop(&mut self) {
        if !self.started {
            return;
        }
        if let Some(db) = &self.db {
            (self.hooks.put_back)(db);
        }
        (self.hooks.stop)();
    }
}

impl Tile {
    fn new(hooks: Hooks) -> Tile {
        let config = settings::Config::default();
        Tile {
            hooks,
            model: Model::new(config.pins, config.rules),
            parking: Parking::default(),
            keys: config.keys,
            started: false,
            running: false,
            db: None,
            switching: None,
            suspend: Suspend::default(),
        }
    }

    fn log(&self, line: &str) {
        (self.hooks.log)(line);
    }

    /// Hook quit, keep the rows of a killed Flick whose windows still exist, and start
    /// watching windows.
    fn start(&mut self, cx: &mut Cx) {
        if self.started {
            return;
        }
        self.started = true;
        self.db = cx.store.conn().path().filter(|p| !p.is_empty()).map(str::to_owned);
        (self.hooks.on_quit)(cx.store);
        let (live, gone): (Vec<Parked>, Vec<Parked>) =
            cx.store.parked_all().into_iter().partition(|r| (self.hooks.exists)(r.id));
        cx.store.parked_delete(&gone.iter().map(|r| r.id).collect::<Vec<_>>());
        if !live.is_empty() {
            self.log(&format!("putting back {} windows a previous run left parked", live.len()));
        }
        self.parking.load(live);
        self.running = (self.hooks.start)();
        if !self.running {
            self.log("needs Accessibility permission; windows stay where they are");
            return;
        }
        self.sync(cx, &[]);
    }

    fn world<'a>(&self, windows: &'a [WinInfo]) -> World<'a> {
        World {
            windows,
            front: (self.hooks.front)(),
            mouse_down: (self.hooks.mouse_down)(),
            screens: (self.hooks.screens)(),
            regular: self.hooks.regular,
        }
    }

    /// Catch up with winman's windows: forget closed ones, put back leftover and stray ones,
    /// take in new ones and focus, follow a mouse drag through `changes`, then make the screen
    /// match.
    fn sync(&mut self, cx: &mut Cx, changes: &[Change]) {
        let windows = (self.hooks.snapshot)();
        let up = self.parking.catch_up(&windows, self.hooks.exists, self.hooks.stray);
        let fresh: Vec<&WinInfo> = windows.iter().filter(|w| up.fresh.contains(&w.id)).collect();
        // A tab swap is taken over at once, also while lock or sleep holds the windows that left.
        let gone = self.model.take_over_tabs(&up.gone, &fresh, self.hooks.regular);
        let live = |id| windows.iter().any(|w| w.id == id);
        let mut focus = None;
        for id in self.suspend.forget(gone, live, Instant::now()) {
            focus = self.model.remove(id).or(focus);
        }
        self.model.update(self.world(&windows));
        self.model.follow_mouse(changes, &windows, &self.parking.ids(), (self.hooks.cursor)());
        if !up.moves.is_empty() {
            (self.hooks.place)(&up.moves);
        }
        cx.store.parked_delete(&up.forget);
        if let Err(e) = self.apply(&windows, cx) {
            self.log(&e);
        }
        if let Some(w) = focus {
            (self.hooks.focus)(w);
        }
        self.report();
    }

    /// Make the screen match the model: rows of windows to park first (an error parks
    /// nothing and moves nothing), then bring back and place, then park.
    fn apply(&mut self, windows: &[WinInfo], cx: &mut Cx) -> Result<Applied, String> {
        let moves = self.model.moves(windows, &self.parking.ids());        let rows: Vec<Parked> = moves
            .hide
            .iter()
            .filter_map(|id| windows.iter().find(|w| w.id == *id))
            .map(|w| Parked { id: w.id, pid: w.app.pid, bundle_id: w.app.bundle_id.clone(), frame: w.frame })
            .collect();
        cx.store.parked_put(&rows)?;
        let mut place = moves.place;
        for &id in &moves.show {
            let row = self.parking.unpark(id);
            if let Some(r) = row.filter(|_| !place.iter().any(|(p, _)| *p == id)) {
                place.push((id, self.model.back_frame(id, r.frame)));
            }
        }
        cx.store.parked_delete(&moves.show);
        let hide: Vec<(WinId, Rect)> = rows.iter().map(|r| (r.id, r.frame)).collect();
        let mut batches = vec![];
        if !place.is_empty() {
            batches.push((self.hooks.place)(&place));
        }
        if !hide.is_empty() {
            batches.push((self.hooks.hide)(&hide));
        }
        self.parking.park(rows);
        Ok(Applied { batches, shown: moves.show.len(), hidden: hide.len() })
    }

    /// Run a hotkey's or verb's action, then make the screen match. A failed row write
    /// undoes it.
    fn act(&mut self, action: Action, cx: &mut Cx) -> Result<String, String> {
        if !self.running {
            return Err(NOT_RUNNING.into());
        }
        let at = Instant::now();
        let windows = (self.hooks.snapshot)();
        let before = self.model.clone();
        let (said, focus, switched) = match action {
            Action::Focus(dir) => match self.model.focus_dir(dir) {
                Some(w) => (format!("focused {w}"), Some(w), false),
                None => ("no window that way".into(), None, false),
            },
            Action::Workspace(go) => match self.model.switch(go) {
                Some(s) => (String::new(), s.focus, true),
                None => (String::new(), None, false),
            },
            Action::MoveDisplay(dir) => match self.model.move_display(dir, &windows) {
                Some(w) => (format!("moved {w}"), Some(w), false),
                None => ("no window or no display that way".into(), None, false),
            },
        };
        let applied = self.apply(&windows, cx).inspect_err(|_| self.model = before)?;
        if let Some(w) = focus {
            (self.hooks.focus)(w);
        }
        let n = self.model.workspaces().focused().number();
        if !matches!(action, Action::Workspace(_)) {
            return Ok(said);
        }
        if switched {
            let windows = applied.shown + applied.hidden;
            self.switching = Some(Switching { to: n, at, windows, batches: applied.batches });
            self.report();
            return Ok(format!("workspace {n}: {} shown, {} hidden", applied.shown, applied.hidden));
        }
        Ok(format!("workspace {n}"))
    }

    /// Log the last switch's time once every app applied its frame sets.
    fn report(&mut self) {
        let Some(s) = &self.switching else { return };
        let Some(done) = s.batches.iter().map(Batch::finished).collect::<Option<Vec<_>>>() else {
            return;
        };
        let end = done.into_iter().max().unwrap_or(s.at);
        let ms = end.saturating_duration_since(s.at).as_millis();
        self.log(&format!("ws {}: {} windows in {ms} ms", s.to, s.windows));
        self.switching = None;
    }

    /// `tile restore`: every window onto the focused workspace, back from its corner. One
    /// winman does not report keeps its row and goes back when it returns (flick-cb18).
    fn restore(&mut self, cx: &mut Cx) -> Result<String, String> {
        if !self.running {
            return Err(NOT_RUNNING.into());
        }
        let windows = (self.hooks.snapshot)();
        self.model.gather(&windows);
        let applied = self.apply(&windows, cx)?;
        Ok(format!("put back {} windows", applied.shown))
    }

    /// `tile ls [--json]`.
    fn ls(&self, json: bool) -> Result<String, String> {
        if !self.running {
            return Err(NOT_RUNNING.into());
        }
        let windows = (self.hooks.snapshot)();
        let parked = self.parking.ids();
        Ok(if json {
            ls::json(&self.model, &windows, &parked)
        } else {
            ls::text(&self.model, &windows, &parked)
        })
    }
}

/// Put every window `store` lists that winman knows back at its saved frame and wait at most
/// `wait` for its apps, then forget those rows. When an app does not answer in time
/// every row stays, for the next start. Runs at quit and when a reload turns tile off.
fn put_back(store: &Store, hooks: &Hooks, wait: Duration) {
    let known: Vec<WinId> = (hooks.snapshot)().iter().map(|w| w.id).collect();
    let frames: Vec<(WinId, Rect)> = store
        .parked_all()
        .into_iter()
        .filter(|r| known.contains(&r.id))
        .map(|r| (r.id, r.frame))
        .collect();
    if frames.is_empty() {
        return;
    }
    if (hooks.place)(&frames).wait(wait).is_none() {
        (hooks.log)("an app did not answer; its windows go back at the next start");
        return;
    }
    store.parked_delete(&frames.iter().map(|&(id, _)| id).collect::<Vec<_>>());
}

impl Module for Tile {
    fn id(&self) -> &'static str {
        ID
    }

    fn migrations(&self) -> &'static [&'static str] {
        MIGRATIONS
    }

    fn configure(&mut self, table: &Section) -> Result<(), String> {
        let config = settings::parse(table)?;
        self.model.configure(config.pins, config.rules);
        self.keys = config.keys;
        Ok(())
    }

    fn on_event(&mut self, event: Event, cx: &mut Cx) -> bool {
        match event {
            Event::Started => self.start(cx),
            Event::ModuleChanged { module: ID } if self.running => {
                let changes = (self.hooks.drain)();
                self.sync(cx, &changes);
            }
            Event::DisplaysChanged if self.running => {
                // Parked windows go to their screen's corner as it is now.
                let before = self.parking.ids();
                self.sync(cx, &[]);
                let again = self.parking.again(&before, &(self.hooks.snapshot)());
                if !again.is_empty() {
                    (self.hooks.hide)(&again);
                }
            }
            // After a reload `configure` ran: windows whose kind the new rules change move now.
            Event::Reloaded if self.running => self.sync(cx, &[]),
            // An unlock or a wake catches up.
            e @ (Event::Locked | Event::Unlocked | Event::Sleep | Event::Wake)
                if self.suspend.follow(&e, Instant::now()) && self.running =>
            {
                self.sync(cx, &[]);
            }
            _ => {}
        }
        false
    }

    /// Hyper+h/j/k/l, 1-8, n, p, Tab and arrows, each overridable in `[tile.keys]`.
    fn hotkeys(&self) -> Vec<Binding> {
        keys::bindings(&self.keys)
    }

    fn hotkey(&mut self, key: &str, cx: &mut Cx) -> Option<ListView> {
        if let Some(action) = Action::from_slug(key)
            && let Err(e) = self.act(action, cx)
        {
            self.log(&e);
        }
        None
    }

    /// `--json` (`cx.json`) makes `ls` answer with a JSON array.
    fn command(&mut self, args: &[String], cx: &mut Cx) -> Result<String, String> {
        match args {
            [v] if v == "ls" => self.ls(cx.json),
            [v] if v == "restore" => self.restore(cx),
            [v, d] if v == "focus" => self.act(Action::Focus(keys::dir(d)?), cx),
            [v, n] if v == "ws" => self.act(Action::Workspace(keys::go(n)?), cx),
            [v, d] if v == "move-display" => self.act(Action::MoveDisplay(keys::dir(d)?), cx),
            _ => Err(unknown_verb(ID, args)),
        }
    }

    fn verbs(&self) -> &'static str {
        "tile ls [--json] | tile focus <dir> | tile ws <n|next|prev|back> | \
         tile move-display <dir> | tile restore"
    }
}
