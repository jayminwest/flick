//! The mouse (`AeroSpace` mouse/mouse.swift, resizeWithMouse.swift, moveWithMouse.swift).
//!
//! A user drag is a move or resize winman reports while the left button is down, of the
//! window macOS has focused, not parked at a corner, while no other window is being dragged.
//! Any other move or resize just gets the layout again. The layout skips the dragged window.
//! No time debounce: each sync works from the frame the window has then.
//! - Resize: each side that moved more than `SLOP` px from the frame the layout gave the
//!   window moves that edge in the tree (`Tree::move_edge`), from the weights before the drag,
//!   so the changes never pile up. The neighbours follow while the drag goes on.
//! - Drop (the button goes up after a move): a tile swaps with the tile under the pointer; on
//!   another screen it goes beside the tile under the pointer, before or after it by the half
//!   the pointer is in. A float joins the workspace of the screen its centre is on now.
//!
//! When the button goes up the dragged window snaps into its tile.

use std::collections::BTreeSet;

use super::{Model, frame, stacked};
use crate::modules::tile::WinId;
use crate::modules::tile::layout::{Frame, Opts};
use crate::modules::tile::nav::Tree as _;
use crate::modules::tile::rules::Kind;
use crate::modules::tile::tree::{Orientation, Side, Tree};
use crate::modules::tile::workspace::Ws;
use crate::platform::Rect;
use crate::platform::winman::{Change, WinInfo};

/// How far, in pixels, a side must move before a resize with the mouse counts.
const SLOP: i32 = 5;

/// The window being dragged.
#[derive(Clone, Debug)]
pub struct Drag {
    id: WinId,
    /// winman reported a resize: the drag resizes, it does not move.
    resized: bool,
    /// Its workspace's tree when the drag began, and the frame the layout gave it then
    /// (None for a float).
    base: Tree,
    from: Option<Frame>,
}

impl Model {
    /// Follow the mouse through winman's `changes` since the last sync, given the windows
    /// now, which are parked and where the pointer is (`cursor`). Call after `update` (it
    /// reads the focused window) and before `moves`.
    pub fn follow_mouse(&mut self, changes: &[Change], windows: &[WinInfo], parked: &BTreeSet<WinId>, cursor: Option<(f64, f64)>) {
        for change in changes {
            match *change {
                Change::Moved { id, drag: true } => self.dragging(id, false, parked),
                Change::Resized { id, drag: true } => self.dragging(id, true, parked),
                Change::MouseUp => self.release(windows, cursor),
                _ => {}
            }
        }
        self.drag_resize(windows);
    }

    /// The window the user drags, if any.
    pub fn dragged(&self) -> Option<WinId> {
        self.drag.as_ref().map(|d| d.id)
    }

    /// `id` moved or resized with the button down: a drag of it starts or goes on, when it is
    /// focused, managed, not parked and no other window is being dragged.
    fn dragging(&mut self, id: WinId, resized: bool, parked: &BTreeSet<WinId>) {
        if parked.contains(&id) || self.native != Some(id) {
            return;
        }
        let Some(ws) = self.ws.workspace_of(id) else { return };
        match &mut self.drag {
            Some(d) if d.id == id => d.resized |= resized,
            Some(_) => {}
            None => {
                let from = self.layout().get(&id).copied();
                self.drag = Some(Drag { id, resized, base: self.tree(ws).clone(), from });
            }
        }
    }

    /// The button went up: a drag ends, with a drop when it moved the window, and the window
    /// is asked into its tile again.
    fn release(&mut self, windows: &[WinInfo], cursor: Option<(f64, f64)>) {
        self.drag_resize(windows);
        let Some(d) = self.drag.take() else { return };
        self.asked.remove(&d.id);
        let Some(at) = cursor.filter(|_| !d.resized) else { return };
        match (self.kind(d.id), windows.iter().find(|w| w.id == d.id)) {
            (Some(Kind::Tile), _) => self.drop_tile(d.id, at),
            (Some(Kind::Float), Some(w)) => {
                let centre = (w.frame.x + w.frame.w / 2.0, w.frame.y + w.frame.h / 2.0);
                self.drop_float(d.id, centre);
            }
            _ => {}
        }
    }

    /// A resize drag goes on: the dragged tile's tree is its tree from before the drag with
    /// each side that moved more than `SLOP` moved there too.
    fn drag_resize(&mut self, windows: &[WinInfo]) {
        let Some(d) = self.drag.as_ref().filter(|d| d.resized) else { return };
        let (id, Some(from)) = (d.id, d.from) else { return };
        let (Some(w), Some(ws)) = (windows.iter().find(|w| w.id == id), self.ws.workspace_of(id)) else { return };
        let Some((area, opts)) = self.area(ws) else { return };
        if d.base.windows() != self.tree(ws).windows() {
            // The tree changed under the drag: carry on from it as it is.
            let from = self.layout().get(&id).copied();
            let base = self.tree(ws).clone();
            self.drag = Some(Drag { id, resized: true, base, from });
            return;
        }
        let mut tree = d.base.clone();
        let to = frame(w.frame);
        for side in Side::ALL {
            let grow = side.grow(from, to);
            if grow.abs() > SLOP {
                tree.move_edge(id, side, grow, area, opts);
            }
        }
        *self.tree_mut(ws) = tree;
    }

    /// Drop tile `w` at `at`: swap it with the tile under the pointer, or put it beside that
    /// tile on another screen's workspace.
    fn drop_tile(&mut self, w: WinId, at: (f64, f64)) {
        let (Some(from), Some(to)) = (self.ws.workspace_of(w), self.workspace_at(at)) else { return };
        let under = self.layout().into_iter().find(|&(id, f)| {
            id != w && self.ws.workspace_of(id) == Some(to) && inside(at, f)
        });
        if to == from {
            if let Some((target, _)) = under {
                self.tree_mut(to).swap(w, target);
            }
            return;
        }
        let after = under.is_some_and(|(target, f)| {
            let t = self.tree(to);
            let parent = t.leaf(target).and_then(|n| t.parent(n)).map(|(p, _)| t.orientation(p));
            match parent {
                Some(Orientation::V) => at.1 >= f64::from(f.y) + f64::from(f.h) / 2.0,
                _ => at.0 >= f64::from(f.x) + f64::from(f.w) / 2.0,
            }
        });
        self.tree_mut(from).remove(w);
        self.ws.put(w, to);
        self.tree_mut(to).insert_beside(w, under.map(|(t, _)| t), after);
        self.focus_window(w);
    }

    /// Drop float `w` with its centre at `centre`: it joins the workspace shown there.
    fn drop_float(&mut self, w: WinId, centre: (f64, f64)) {
        let Some(to) = self.workspace_at(centre) else { return };
        if self.ws.workspace_of(w) != Some(to) {
            self.ws.put(w, to);
            self.focus_window(w);
        }
    }

    /// The workspace shown on the screen at `at`.
    fn workspace_at(&self, at: (f64, f64)) -> Option<Ws> {
        let i = self.ws.screens().iter().position(|s| inside(at, frame(s.area)))?;
        self.ws.shown_on(i)
    }

    /// Where workspace `ws` is laid out, when it is visible.
    fn area(&self, ws: Ws) -> Option<(Frame, Opts)> {
        let screens = self.ws.screens();
        let s = screens.get(self.ws.screen_of(ws)?)?;
        Some((frame(s.area), Opts { stacked: stacked(screens) }))
    }
}

/// Point `at` lies in `f`.
fn inside(at: (f64, f64), f: Frame) -> bool {
    let r = Rect { x: f.x.into(), y: f.y.into(), w: f.w.into(), h: f.h.into() };
    (r.x..r.x + r.w).contains(&at.0) && (r.y..r.y + r.h).contains(&at.1)
}

#[cfg(test)]
mod tests;
