//! Windows away from their tree, and where each sat, so it goes back there (`AeroSpace`
//! `normalizeLayoutReason.swift`, `closedWindowsCache.swift`). A tile leaves its tree while
//! it is minimized, full screen, its app hidden or winman does not report it; a window that
//! closes keeps its workspace and kind as well, in case the same window-server id comes back
//! (a screen lock, a fast user switch: AX reports every window destroyed, then the same
//! windows again). Window-server ids are not reused, so an old entry never catches a new
//! window. Pure Rust.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::WinId;
use super::rules::Kind;
use super::tree::{Slot, Tree};
use super::workspace::Ws;

/// How many closed windows are remembered; the oldest go first.
const CLOSED_MAX: usize = 64;

#[derive(Clone, Debug, Default)]
pub struct Cache {
    away: BTreeMap<WinId, Away>,
    /// Counts leaves and closes, so the last can go back first.
    clock: u64,
}

#[derive(Clone, Debug)]
struct Away {
    ws: Ws,
    /// Where the window sat in `ws`'s tree, and when it left it.
    slot: Option<(u64, Slot)>,
    /// It closed, as this kind, at this time.
    closed: Option<(Kind, u64)>,
}

impl Cache {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// Take tile `w` out of `tree`, workspace `ws`'s, remembering where it sat. Nothing
    /// when it is not there.
    pub fn leave(&mut self, tree: &mut Tree, ws: Ws, w: WinId) {
        let Some(slot) = tree.slot(w) else { return };
        tree.remove(w);
        let at = self.tick();
        let closed = self.away.remove(&w).and_then(|a| a.closed);
        self.away.insert(w, Away { ws, slot: Some((at, slot)), closed });
    }

    /// Put tile `w` into `tree`, workspace `ws`'s: where it sat when it left that tree,
    /// else where a new window goes.
    pub fn rejoin(&mut self, tree: &mut Tree, ws: Ws, w: WinId) {
        match self.away.remove(&w).filter(|a| a.ws == ws).and_then(|a| a.slot) {
            Some((_, slot)) => tree.insert_at(w, &slot),
            None => tree.insert(w),
        };
    }

    /// Window `w` closed, on `ws`, as `kind` (after `leave` for a tile).
    pub fn close(&mut self, w: WinId, ws: Ws, kind: Kind) {
        let at = self.tick();
        let slot = self.away.remove(&w).filter(|a| a.ws == ws).and_then(|a| a.slot);
        self.away.insert(w, Away { ws, slot, closed: Some((kind, at)) });
        let closed = |a: &Away| a.closed.map(|(_, at)| at);
        while self.away.values().filter_map(closed).count() > CLOSED_MAX {
            let oldest = self.away.iter().filter_map(|(w, a)| Some((closed(a)?, *w))).min();
            if let Some((_, w)) = oldest {
                self.away.remove(&w);
            }
        }
    }

    /// Closed window `w` is back: its workspace and kind. A tile's place stays for `rejoin`.
    pub fn reopen(&mut self, w: WinId) -> Option<(Ws, Kind)> {
        let a = self.away.get_mut(&w)?;
        let (kind, _) = a.closed.take()?;
        Some((a.ws, kind))
    }

    /// Window `old`'s id is now `new` (a native tab took it over): its place and close follow.
    pub fn rename(&mut self, old: WinId, new: WinId) {
        if let Some(a) = self.away.remove(&old) {
            self.away.insert(new, a);
        }
    }

    /// Order tiles about to rejoin their trees: the last to leave goes back first, so each
    /// finds the tree it left; windows that never left go last.
    pub fn order<T>(&self, items: &mut [T], id: impl Fn(&T) -> WinId) {
        items.sort_by_key(|t| Reverse(self.away.get(&id(t)).and_then(|a| a.slot.as_ref()).map(|(at, _)| *at)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(n: usize) -> Ws {
        Ws::new(n).unwrap()
    }

    fn tree(windows: &[WinId]) -> Tree {
        let mut t = Tree::default();
        for w in windows {
            t.insert(*w);
            t.focus(*w);
        }
        t
    }

    #[test]
    fn tiles_rejoin_where_they_left_last_first() {
        let mut c = Cache::default();
        let mut t = tree(&[1, 2, 3, 4]);
        c.leave(&mut t, ws(1), 2);
        c.leave(&mut t, ws(1), 3);
        c.leave(&mut t, ws(1), 9);
        assert_eq!(t.windows(), [1, 4]);
        let mut back = vec![2, 5, 3];
        c.order(&mut back, |w| *w);
        assert_eq!(back, [3, 2, 5]);
        for w in back {
            c.rejoin(&mut t, ws(1), w);
        }
        assert_eq!(t.windows(), [1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_tile_on_another_workspace_now_goes_in_as_new() {
        let mut c = Cache::default();
        let (mut one, mut two) = (tree(&[1, 2]), tree(&[3, 4]));
        c.leave(&mut one, ws(1), 1);
        two.focus(3);
        c.rejoin(&mut two, ws(2), 1);
        assert_eq!(two.windows(), [3, 1, 4]);
        // Its entry is used up: back on 1 it is new there too.
        c.rejoin(&mut one, ws(1), 1);
        assert_eq!(one.windows(), [2, 1]);
    }

    #[test]
    fn a_closed_window_that_comes_back_keeps_its_workspace_kind_and_place() {
        let mut c = Cache::default();
        let mut t = tree(&[1, 2, 3]);
        c.leave(&mut t, ws(3), 1);
        c.close(1, ws(3), Kind::Tile);
        c.close(7, ws(2), Kind::Float);
        assert_eq!(c.reopen(7), Some((ws(2), Kind::Float)));
        assert_eq!(c.reopen(7), None);
        assert_eq!(c.reopen(8), None);
        assert_eq!(c.reopen(1), Some((ws(3), Kind::Tile)));
        c.rejoin(&mut t, ws(3), 1);
        assert_eq!(t.windows(), [1, 2, 3]);
        // It leaves again after it closed: still a closed window.
        c.close(2, ws(3), Kind::Tile);
        c.leave(&mut t, ws(3), 2);
        assert_eq!(c.reopen(2), Some((ws(3), Kind::Tile)));
        // A close on another workspace forgets the place.
        c.leave(&mut t, ws(3), 3);
        c.close(3, ws(4), Kind::Tile);
        c.reopen(3);
        c.rejoin(&mut t, ws(3), 3);
        assert_eq!(t.windows(), [1, 3]);
    }

    #[test]
    fn a_renamed_window_keeps_its_place() {
        let mut c = Cache::default();
        let mut t = tree(&[1, 2, 3]);
        c.leave(&mut t, ws(1), 1);
        c.rename(1, 9);
        c.rename(7, 8);
        c.rejoin(&mut t, ws(1), 9);
        assert_eq!(t.windows(), [9, 2, 3]);
        c.close(2, ws(1), Kind::Float);
        c.rename(2, 5);
        assert_eq!((c.reopen(2), c.reopen(5)), (None, Some((ws(1), Kind::Float))));
    }

    #[test]
    fn only_the_newest_closed_windows_are_kept() {
        let mut c = Cache::default();
        let mut t = tree(&[1000]);
        c.leave(&mut t, ws(1), 1000);
        for w in 0..=CLOSED_MAX as WinId {
            c.close(w, ws(1), Kind::Float);
        }
        assert_eq!(c.reopen(0), None);
        assert_eq!(c.reopen(1), Some((ws(1), Kind::Float)));
        // A tile away but not closed is never dropped.
        c.rejoin(&mut t, ws(1), 1000);
        assert_eq!(t.windows(), [1000]);
        assert!(!c.away.contains_key(&1000));
    }
}
