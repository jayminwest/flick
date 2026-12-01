//! What each tile action does to the model: focus, workspace and display moves, and the
//! prefix commands on the focused window (flick-c2ea): swap (across screens at the edge), join, send to a workspace,
//! stack/tiles, zoom, float, close, balance, reset, and resize mode's steps (flick-85f1).
//! Pure Rust over `Model`: the caller makes the screen match (`Model::moves`) and does
//! what `Done` says.

use super::WinId;
use super::keys::{Action, Size};
use super::layout::Opts;
use super::nav::{self, Dir};
use super::reconcile::{Model, centred, frame, stacked};
use super::rules::Kind;
use super::tree::Layout;
use super::workspace::Ws;
use crate::platform::Rect;
use crate::platform::winman::WinInfo;

/// What an action did, for the caller to finish.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// The answer to a verb.
    pub said: String,
    /// The window to focus.
    pub focus: Option<WinId>,
    /// The focused workspace changed.
    pub switched: bool,
    /// The window to close.
    pub close: Option<WinId>,
}

/// What a swap did.
#[derive(Debug, PartialEq, Eq)]
pub enum Swapped {
    /// Traded places with this window.
    With(WinId),
    /// Moved onto this workspace, which had no tiles.
    Moved(Ws),
}

impl Done {
    fn said(said: impl Into<String>) -> Done {
        Done { said: said.into(), ..Done::default() }
    }
}

/// Run `action` on `m`, given the windows now. Arming a layer is the caller's: here it
/// does nothing.
pub fn run(m: &mut Model, action: Action, windows: &[WinInfo]) -> Done {
    let n = m.workspaces().focused().number();
    match action {
        Action::Focus(dir) => match m.focus_dir(dir) {
            Some(w) => Done { focus: Some(w), ..Done::said(format!("focused {w}")) },
            None => Done::said("no window that way"),
        },
        Action::Workspace(go) => match m.switch(go) {
            Some(s) => Done { focus: s.focus, switched: true, ..Done::default() },
            None => Done::default(),
        },
        Action::MoveDisplay(dir) => match m.move_display(dir, windows) {
            Some(w) => Done { focus: Some(w), ..Done::said(format!("moved {w}")) },
            None => Done::said("no window or no display that way"),
        },
        Action::Arm(_) | Action::Show(_) => Done::default(),
        Action::Balance => {
            m.balance();
            Done::said(format!("balanced workspace {n}"))
        }
        Action::Reset => {
            m.reset();
            Done::said(format!("reset workspace {n}"))
        }
        _ => on_window(m, action, windows),
    }
}

/// The prefix commands on the focused window. `run` handles every other action.
fn on_window(m: &mut Model, action: Action, windows: &[WinInfo]) -> Done {
    let Some(w) = m.here() else { return Done::said("no focused window") };
    let said = match action {
        Action::Swap(dir) => m.swap(dir, windows).map(|s| match s {
            Swapped::With(o) => format!("swapped {w} with {o}"),
            Swapped::Moved(to) => format!("moved {w} to workspace {}", to.number()),
        }),
        Action::Join(dir) => m.join(dir).then(|| format!("joined {w}")),
        Action::Send(to) => {
            let n = to.number();
            return match m.send(to, windows) {
                Some(_) => Done { focus: m.focus, ..Done::said(format!("sent {w} to workspace {n}")) },
                None => Done::said(format!("already on workspace {n}")),
            };
        }
        Action::Layout(l) => {
            let word = if l == Layout::Tiles { "tiles" } else { "stack" };
            m.set_layout(l).then(|| format!("layout {word}"))
        }
        Action::Zoom => m.zoom().map(|on| format!("{} {w}", if on { "zoomed" } else { "unzoomed" })),
        Action::Float => {
            let kind = m.toggle_float(windows);
            kind.map(|k| format!("{} {w}", if k == Kind::Float { "floated" } else { "tiled" }))
        }
        Action::Close => return Done { close: Some(w), ..Done::said(format!("closed {w}")) },
        Action::Resize(size) => m.resize(size).then(|| format!("resized {w}")),
        _ => None,
    };
    Done::said(said.unwrap_or_else(|| "not a tile, or nothing that way".into()))
}

impl Model {
    /// The focused window when it is a tile, and its workspace.
    fn focused_tile(&self) -> Option<(WinId, Ws)> {
        let ws = self.workspaces().focused();
        self.here().filter(|w| self.tree(ws).contains(*w)).map(|w| (w, ws))
    }

    /// Swap the focused tile with its neighbour `dir`. At the tree's edge it crosses to the
    /// screen that way, as focus does (flick-293547): it trades places with the window focus
    /// would enter there, or moves onto that screen's workspace when it has no tiles; focus
    /// follows it.
    pub fn swap(&mut self, dir: Dir, windows: &[WinInfo]) -> Option<Swapped> {
        let (w, ws) = self.focused_tile()?;
        if let Some(other) = nav::neighbour(self.tree(ws), w, dir) {
            self.tree_mut(ws).swap(w, other);
            return Some(Swapped::With(other));
        }
        let areas: Vec<Rect> = self.ws.screens().iter().map(|s| s.area).collect();
        let to = nav::screen_toward(&areas, self.ws.focused_screen()?, dir)?;
        let there = self.ws.shown_on(to)?;
        let Some(other) = nav::entry(self.tree(there), dir) else {
            return self.move_display(dir, windows).map(|_| Swapped::Moved(there));
        };
        self.tree_mut(ws).rename(w, other);
        self.tree_mut(there).rename(other, w);
        self.ws.put(w, there);
        self.ws.put(other, ws);
        self.focus_window(w);
        Some(Swapped::With(other))
    }

    /// Nest the focused tile with its neighbouring branch `dir` in a new split.
    pub fn join(&mut self, dir: Dir) -> bool {
        let Some((w, ws)) = self.focused_tile() else { return false };
        self.tree_mut(ws).join(w, dir.orientation(), dir.positive())
    }

    /// Send the focused window to workspace `to`; focus stays on this workspace, on the
    /// window focused before it. A float is centred on its new workspace's screen: the one
    /// it shows on, else the one it is pinned to (flick-c67f4e); an unpinned hidden workspace
    /// keeps its frame. Returns the window sent; `None` when it is already there.
    pub fn send(&mut self, to: Ws, windows: &[WinInfo]) -> Option<WinId> {
        let w = self.here()?;
        let from = self.ws.focused();
        if to == from {
            return None;
        }
        self.tree_mut(from).remove(w);
        self.ws.put(w, to);
        let info = windows.iter().find(|i| i.id == w);
        match (self.kind(w), info, self.ws.screen_of(to).or_else(|| self.ws.home(to))) {
            (Some(Kind::Tile), Some(info), _) => self.retile(info),
            (_, Some(info), Some(i)) => {
                let area = self.ws.screens()[i].area;
                self.pending.push((w, centred(info.frame, area)));
            }
            _ => {}
        }
        self.focus = self.recent(from);
        if let Some(f) = self.focus {
            self.focus_window(f);
        }
        Some(w)
    }

    /// Give the focused tile's container `layout`, or flip the orientation when it has it.
    pub fn set_layout(&mut self, layout: Layout) -> bool {
        let Some((w, ws)) = self.focused_tile() else { return false };
        self.tree_mut(ws).set_layout(w, layout)
    }

    /// Zoom the focused tile, or unzoom it; returns whether it is zoomed now.
    pub fn zoom(&mut self) -> Option<bool> {
        let (w, ws) = self.focused_tile()?;
        let tree = self.tree_mut(ws);
        tree.toggle_zoom(w);
        Some(tree.zoomed() == Some(w))
    }

    /// Float the focused window, or tile it when it floats; returns its new kind. A float
    /// that tiles joins its workspace's tree; a tile that floats keeps its frame. A reload's
    /// rules re-check keeps a kind set this way.
    pub fn toggle_float(&mut self, windows: &[WinInfo]) -> Option<Kind> {
        let w = self.here()?;
        let kind = if self.kind(w)? == Kind::Tile { Kind::Float } else { Kind::Tile };
        self.kinds.insert(w, kind);
        self.by_hand.insert(w);
        match windows.iter().find(|i| i.id == w) {
            Some(info) if kind == Kind::Tile => self.retile(info),
            _ => {
                self.tree_mut(self.ws.focused()).remove(w);
            }
        }
        Some(kind)
    }

    /// Equal sizes on the focused workspace.
    pub fn balance(&mut self) {
        self.tree_mut(self.ws.focused()).balance();
    }

    /// Flatten the focused workspace's tree.
    pub fn reset(&mut self) {
        self.tree_mut(self.ws.focused()).reset();
    }

    /// Grow or shrink the focused tile by `size`, as laid out on its screen; false when
    /// nothing from it up can resize that way.
    pub fn resize(&mut self, size: Size) -> bool {
        let Some((w, ws)) = self.focused_tile() else { return false };
        let Some(i) = self.ws.screen_of(ws) else { return false };
        let screens = self.ws.screens();
        let (area, opts) = (frame(screens[i].area), Opts { stacked: stacked(screens) });
        self.tree_mut(ws).resize(w, size.orientation(), size.delta(), area, opts)
    }
}

#[cfg(test)]
mod tests;
