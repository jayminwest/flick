//! The tile model, and how it follows the windows on screen. Pure Rust: winman's snapshot
//! comes in, model updates and the moves that make the screen match go out.
//!
//! - A new window goes through the rules: a popup is left alone, any other joins its app's
//!   pinned workspace, else the focused one, as a float or a tile in that workspace's tree.
//!   A popup goes through them again at each sync and joins once it passes (a window that
//!   gets its title or buttons late; `AeroSpace` `normalizeLayoutReason.swift`). A reload
//!   re-checks every window's kind and moves the windows of an app whose pin changed
//!   (`reload`).
//! - A native tab that takes over a window's id keeps the window's place (`tabs`).
//!   A new window is not taken while the left mouse button is down (a tab being dragged out
//!   of its window, `AeroSpace` `MacApp.swift`); the next sync takes it.
//! - A tile leaves its tree while it is minimized, full screen, its app hidden or winman does
//!   not report it (flick-8f117e), and goes back to the same place when it returns (`cache`).
//!   A window that closes and comes back with the same id (a screen lock) returns to its
//!   workspace and place.
//! - Focus comes from macOS (`AeroSpace` `focusCache.swift`): only a change of the window
//!   macOS reports focused moves tile's focus, so a sync that reads winman's cache before a
//!   focus request landed does not undo it. Focusing a window on another screen focuses that
//!   screen's workspace; focusing one on a hidden workspace (cmd-Tab, a Dock click) shows that
//!   workspace (`follow`). A focused window that closes hands focus to the window focused
//!   before it on the focused workspace (`MacWindow.swift`), and macOS's own pick, made in
//!   the same sync, does not switch workspaces.
//! - `moves`: every visible workspace's tree is laid out in its screen's area; the windows
//!   of visible workspaces come back from their corner and the rest are parked.

use std::collections::{BTreeMap, BTreeSet};

use super::WinId;
use super::cache::Cache;
use super::keys::Go;
use super::layout::{self, Frame, Opts};
use super::nav::{self, Dir, Target, Tree as _};
use super::rules::{self, Facts, Kind, Rules};
use super::tree::Tree;
use super::workspace::{COUNT, Match, Screen, Workspaces, Ws};
use crate::platform::Rect;
use crate::platform::winman::{self, WinInfo};

/// What macOS says now.
pub struct World<'a> {
    pub windows: &'a [WinInfo],
    /// The frontmost app.
    pub front: Option<i32>,
    /// The left mouse button is down.
    pub mouse_down: bool,
    /// The screens, main first.
    pub screens: Vec<Screen>,
    /// App `pid` is a regular (Dock) app; otherwise its windows are an accessory app's.
    pub regular: fn(i32) -> bool,
}

/// What makes the screen match the model: bring `show` back from its corner (a tile to its
/// frame in `place`, a float to its saved frame), set the frames in `place`, park `hide`.
#[derive(Debug, Default, PartialEq)]
pub struct Moves {
    pub show: Vec<WinId>,
    pub place: Vec<(WinId, Rect)>,
    pub hide: Vec<WinId>,
}

/// A workspace switch happened.
#[derive(Debug, PartialEq, Eq)]
pub struct Switched {
    /// The window to focus there, the one focused last on it.
    pub focus: Option<WinId>,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub(super) ws: Workspaces,
    /// One tree per workspace, workspace 1 first.
    trees: Vec<Tree>,
    rules: Rules,
    /// Every window tile manages, as a tile or a float.
    pub(super) kinds: BTreeMap<WinId, Kind>,
    /// Windows whose kind the user set (the prefix's f): a rules re-check leaves them.
    pub(super) by_hand: BTreeSet<WinId>,
    /// The app of each managed window.
    pids: BTreeMap<WinId, i32>,
    /// The rules the last `update` used, while a reload's are new: the next `update`
    /// re-checks every window's kind and moves the windows of re-pinned apps.
    synced: Option<Rules>,
    pub(super) focus: Option<WinId>,
    /// The focused window macOS reported last.
    native: Option<WinId>,
    /// The focused window closed in this sync: a focus change macOS reports now is its own
    /// pick of the next window, which must not switch workspaces.
    closed_focus: bool,
    /// The frame tile last set on each window, and the one each had at the last `moves`.
    asked: BTreeMap<WinId, Frame>,
    observed: BTreeMap<WinId, Frame>,
    /// Floats moved to another screen, waiting for the next `moves`.
    pub(super) pending: Vec<(WinId, Rect)>,
    /// Tiles out of their tree and closed windows, with their places.
    cache: Cache,
    /// The window the user drags with the mouse (`mouse`).
    drag: Option<mouse::Drag>,
}

impl Model {
    pub fn new(pins: [Vec<Match>; COUNT], rules: Rules) -> Model {
        Model {
            ws: Workspaces::new(pins),
            trees: vec![Tree::default(); COUNT],
            rules,
            kinds: BTreeMap::new(),
            by_hand: BTreeSet::new(),
            pids: BTreeMap::new(),
            synced: None,
            focus: None,
            native: None,
            closed_focus: false,
            asked: BTreeMap::new(),
            observed: BTreeMap::new(),
            pending: vec![],
            cache: Cache::default(),
            drag: None,
        }
    }

    pub fn workspaces(&self) -> &Workspaces {
        &self.ws
    }

    pub fn tree(&self, ws: Ws) -> &Tree {
        &self.trees[ws.number() - 1]
    }

    pub(super) fn tree_mut(&mut self, ws: Ws) -> &mut Tree {
        &mut self.trees[ws.number() - 1]
    }

    pub fn kind(&self, w: WinId) -> Option<Kind> {
        self.kinds.get(&w).copied()
    }

    #[cfg(test)]
    pub fn focused(&self) -> Option<WinId> {
        self.focus
    }

    /// Forget window `w` (it closed). When it had focus, focus goes to the window focused
    /// before it on the focused workspace, returned for the caller to focus.
    pub fn remove(&mut self, w: WinId) -> Option<WinId> {
        if let (Some(ws), Some(kind)) = (self.ws.workspace_of(w), self.kind(w)) {
            self.cache.leave(&mut self.trees[ws.number() - 1], ws, w);
            self.cache.close(w, ws, kind);
        }
        self.pids.remove(&w);
        self.asked.remove(&w);
        self.observed.remove(&w);
        self.kinds.remove(&w);
        self.by_hand.remove(&w);
        if self.dragged() == Some(w) {
            self.drag = None;
        }
        self.ws.remove(w);
        self.trees.iter_mut().for_each(|t| {
            t.remove(w);
        });
        if self.focus != Some(w) {
            return None;
        }
        self.closed_focus = true;
        self.focus = self.recent(self.ws.focused());
        if let Some(next) = self.focus {
            self.focus_window(next);
        }
        self.focus
    }

    /// Take in what macOS says: screens, new windows and popups that pass the rules now,
    /// kinds after a reload, tiles leaving or rejoining their tree, and focus.
    pub fn update(&mut self, world: World) {
        if world.screens != self.ws.screens() {
            self.ws.set_screens(world.screens);
        }
        self.reload(world.windows, world.regular);
        let mut tiles = vec![];
        for w in world.windows {
            let kind = match self.kinds.get(&w.id) {
                None if world.mouse_down => None,
                None => self.add(w, !(world.regular)(w.app.pid)),
                known => known.copied(),
            };
            if kind == Some(Kind::Tile) {
                tiles.push(w);
            }
        }
        // Tiles leave first, then the rest rejoin, the last to leave first.
        let (mut back, out): (Vec<&WinInfo>, _) = tiles.into_iter().partition(|w| laid_out(w));
        for w in out {
            self.retile(w);
        }
        self.leave_absent(world.windows);
        self.cache.order(&mut back, |w| w.id);
        for w in back {
            self.retile(w);
        }
        self.follow(world.windows, world.front);
        self.closed_focus = false;
    }

    /// Follow the window macOS reports focused in the front app, when that changed. One on a
    /// hidden workspace shows that workspace first (cmd-Tab, a Dock click, the switcher), unless
    /// it is macOS's pick after the focused window closed: tile focuses its own pick then.
    pub fn follow(&mut self, windows: &[WinInfo], front: Option<i32>) {
        let native = front.and_then(|pid| windows.iter().find(|w| w.app.pid == pid && w.focus.focused).map(|w| w.id));
        if native == self.native {
            return;
        }
        self.native = native;
        let Some(w) = native else { return };
        let hidden = self.ws.workspace_of(w).filter(|ws| self.ws.screen_of(*ws).is_none());
        match hidden {
            Some(_) if self.closed_focus => {}
            Some(ws) => {
                self.ws.switch(ws);
                self.focus_window(w);
            }
            None => self.focus_window(w),
        }
    }

    /// Manage new window `w`: its kind, None for a popup. One that closed and came back
    /// keeps its workspace and kind.
    fn add(&mut self, w: &WinInfo, accessory: bool) -> Option<Kind> {
        let (ws, kind) = if let Some(known) = self.cache.reopen(w.id) {
            known
        } else {
            let kind = self.rules.kind(&facts(w, accessory));
            if kind == Kind::Popup {
                return None;
            }
            let bundle = w.app.bundle_id.as_deref().unwrap_or_default();
            (self.rules.pin(bundle).unwrap_or(self.ws.focused()), kind)
        };
        self.ws.put(w.id, ws);
        self.kinds.insert(w.id, kind);
        self.pids.insert(w.id, w.app.pid);
        Some(kind)
    }

    /// Put tile `w` in its workspace's tree, back where it sat, or take it out, as it is
    /// laid out or not.
    pub(super) fn retile(&mut self, w: &WinInfo) {
        let Some(ws) = self.ws.workspace_of(w.id) else { return };
        let tree = &mut self.trees[ws.number() - 1];
        if !laid_out(w) {
            self.cache.leave(tree, ws, w.id);
        } else if !tree.contains(w.id) {
            self.cache.rejoin(tree, ws, w.id);
        }
    }

    /// Tiles winman does not report leave their trees, so their workspaces show no hole
    /// (flick-8f117e); they rejoin when it reports them again.
    fn leave_absent(&mut self, windows: &[WinInfo]) {
        let reported = |w: &WinId| windows.iter().any(|i| i.id == *w);
        let tiles = self.kinds.iter().filter(|(w, k)| **k == Kind::Tile && !reported(w));
        for w in tiles.map(|(w, _)| *w).collect::<Vec<_>>() {
            if let Some(ws) = self.ws.workspace_of(w) {
                self.cache.leave(&mut self.trees[ws.number() - 1], ws, w);
            }
        }
    }

    /// Window `w` has focus. On a workspace that is not visible it changes nothing (`follow`
    /// switches there first).
    pub fn focus_window(&mut self, w: WinId) {
        let Some(ws) = self.ws.workspace_of(w) else { return };
        let Some(screen) = self.ws.screen_of(ws) else { return };
        self.focus = Some(w);
        self.tree_mut(ws).focus(w);
        self.ws.focus_screen(screen);
    }

    /// The window focused last on `ws`: its tree's, else its first float.
    pub(super) fn recent(&self, ws: Ws) -> Option<WinId> {
        let t = self.tree(ws);
        let mut n = nav::Tree::root(t);
        while t.window(n).is_none() {
            let Some(next) = t.recent(n) else {
                let float = |w: &WinId| self.kind(*w) == Some(Kind::Float);
                return self.ws.windows_on(ws).into_iter().find(float);
            };
            n = next;
        }
        t.window(n)
    }

    /// Focus another workspace; `None` when focus stays.
    pub fn switch(&mut self, go: Go) -> Option<Switched> {
        let now = self.ws.focused();
        let target = match go {
            Go::To(ws) => ws,
            Go::Next => now.next(),
            Go::Prev => now.prev(),
            Go::Back => self.ws.last()?,
        };
        self.ws.switch(target);
        if self.ws.focused() == now {
            return None;
        }
        self.focus = self.recent(target);
        if let Some(w) = self.focus {
            self.focus_window(w);
        }
        Some(Switched { focus: self.focus })
    }

    /// The focused window on the focused workspace.
    pub(super) fn here(&self) -> Option<WinId> {
        self.focus.filter(|w| self.ws.workspace_of(*w) == Some(self.ws.focused()))
    }

    /// Focus the window `dir` of the focused one, or the screen that way; returns the window.
    pub fn focus_dir(&mut self, dir: Dir) -> Option<WinId> {
        let trees = &self.trees;
        let target = nav::focus_target(&self.ws, self.here(), dir, |ws| trees.get(ws.number() - 1));
        match target? {
            Target::Window(w) => {
                self.focus_window(w);
                Some(w)
            }
            Target::Screen(i) => {
                self.ws.focus_screen(i);
                self.focus = self.recent(self.ws.focused());
                None
            }
        }
    }

    /// Move the focused window to the workspace on the screen `dir` of its own; focus follows
    /// it. A float keeps its size, centred there. Returns the window moved.
    pub fn move_display(&mut self, dir: Dir, windows: &[WinInfo]) -> Option<WinId> {
        let w = self.here()?;
        let areas: Vec<Rect> = self.ws.screens().iter().map(|s| s.area).collect();
        let to = nav::screen_toward(&areas, self.ws.focused_screen()?, dir)?;
        let target = self.ws.shown_on(to)?;
        self.tree_mut(self.ws.focused()).remove(w);
        self.ws.put(w, target);
        match (self.kind(w), windows.iter().find(|i| i.id == w)) {
            (Some(Kind::Tile), Some(info)) => self.retile(info),
            (_, Some(info)) => self.pending.push((w, centred(info.frame, areas[to]))),
            _ => {}
        }
        self.focus_window(w);
        Some(w)
    }

    /// Move every window onto the focused workspace (`tile restore`); returns how many moved.
    pub fn gather(&mut self, windows: &[WinInfo]) -> usize {
        let here = self.ws.focused();
        let away: Vec<WinId> = self.kinds.keys().copied().filter(|w| self.ws.workspace_of(*w) != Some(here)).collect();
        for &w in &away {
            self.trees.iter_mut().for_each(|t| {
                t.remove(w);
            });
            self.ws.put(w, here);
        }
        for w in windows.iter().filter(|w| away.contains(&w.id)) {
            if self.kind(w.id) == Some(Kind::Tile) {
                self.retile(w);
            }
        }
        away.len()
    }

    /// The moves that make the screen match the model, given the windows now and which are
    /// parked. A tile is placed when its frame in the layout changed, when it comes back from
    /// its corner, or when something else moved it; a window that refuses its frame is not
    /// asked again until one of those happens.
    pub fn moves(&mut self, windows: &[WinInfo], parked: &BTreeSet<WinId>) -> Moves {
        let target = self.layout();
        let mut out = Moves { place: std::mem::take(&mut self.pending), ..Moves::default() };
        for w in windows {
            let Some(ws) = self.ws.workspace_of(w.id) else { continue };
            let visible = self.ws.screen_of(ws).is_some();
            let is_parked = parked.contains(&w.id);
            if visible && is_parked {
                out.show.push(w.id);
            } else if !visible && !is_parked && !w.minimized && !w.fullscreen {
                out.hide.push(w.id);
            }
            let now = frame(w.frame);
            let fixed = |f: &&Frame| self.dragged() != Some(w.id) && self.stale(w.id, **f, now, is_parked);
            if let Some(&f) = target.get(&w.id).filter(fixed) {
                self.asked.insert(w.id, f);
                out.place.push((w.id, rect(f)));
            }
            self.observed.insert(w.id, now);
        }
        out
    }

    fn stale(&self, w: WinId, f: Frame, now: Frame, parked: bool) -> bool {
        let moved = self.observed.get(&w) != Some(&now);
        parked || self.asked.get(&w) != Some(&f) || (now != f && moved)
    }

    /// Where window `w` goes back to from its corner, given its frame before it was parked:
    /// that frame, unless its centre is off the screen its workspace is on now (it was parked
    /// while its display was unplugged, flick-29ded1); then centred on that screen.
    pub fn back_frame(&self, w: WinId, saved: Rect) -> Rect {
        let screen = self.ws.workspace_of(w).and_then(|ws| self.ws.screen_of(ws));
        let (x, y) = (saved.x + saved.w / 2.0, saved.y + saved.h / 2.0);
        let off = |a: &Rect| !(a.x..a.x + a.w).contains(&x) || !(a.y..a.y + a.h).contains(&y);
        match screen.and_then(|i| self.ws.screens().get(i)).map(|s| s.area) {
            Some(area) if off(&area) => centred(saved, area),
            _ => saved,
        }
    }

    /// Every tile of every visible workspace, at its frame.
    fn layout(&self) -> BTreeMap<WinId, Frame> {
        let screens = self.ws.screens();
        let opts = Opts { stacked: stacked(screens) };
        let shown = screens.iter().enumerate().filter_map(|(i, s)| Some((self.ws.shown_on(i)?, s)));
        shown.flat_map(|(ws, s)| layout::layout(self.tree(ws), frame(s.area), opts)).collect()
    }
}

/// A tile is laid out unless it is minimized, full screen or its app hidden.
fn laid_out(w: &WinInfo) -> bool {
    !w.minimized && !w.fullscreen && !w.app.hidden
}

fn facts(w: &WinInfo, accessory: bool) -> Facts<'_> {
    Facts {
        bundle: w.app.bundle_id.as_deref().unwrap_or_default(),
        accessory,
        subrole: w.subrole.as_deref().unwrap_or_default(),
        identifier: w.identifier.as_deref().unwrap_or_default(),
        title: &w.title,
        fullscreen: button(w.fullscreen_button),
        close: button(w.close_button),
        minimize: button(w.minimize_button),
        buttons: w.title_buttons,
        focused: w.focus.focused || w.focus.main,
        normal_level: w.level.is_none_or(|l| l == 0),
    }
}

fn button(b: winman::Button) -> rules::Button {
    match b {
        winman::Button::Missing => rules::Button::Missing,
        winman::Button::Disabled => rules::Button::Disabled,
        winman::Button::Enabled => rules::Button::Enabled,
    }
}

/// Some screen sits above another (their x ranges overlap).
pub(super) fn stacked(screens: &[Screen]) -> bool {
    screens.iter().any(|a| {
        let (a, x) = (a.area, |b: Rect| a.area.x < b.x + b.w && b.x < a.area.x + a.area.w);
        screens.iter().any(|b| x(b.area) && a.y + a.h <= b.area.y)
    })
}

/// `f`'s size (no bigger than `area`), centred in `area`.
pub(super) fn centred(f: Rect, area: Rect) -> Rect {
    let (w, h) = (f.w.min(area.w), f.h.min(area.h));
    Rect { x: area.x + (area.w - w) / 2.0, y: area.y + (area.h - h) / 2.0, w, h }
}

pub(super) fn frame(r: Rect) -> Frame {
    let round = |v: f64| v.round() as i32;
    Frame { x: round(r.x), y: round(r.y), w: round(r.w), h: round(r.h) }
}

fn rect(f: Frame) -> Rect {
    Rect { x: f.x.into(), y: f.y.into(), w: f.w.into(), h: f.h.into() }
}

mod mouse;
mod reload;
mod tabs;
#[cfg(test)]
mod tests;
