//! Which windows tile has parked at a screen corner, and catching up with winman's snapshot
//! (flick-d330). A window's row goes into `tile_hidden` (`store`) before it is parked and
//! leaves once it is back. Rows a killed Flick left (`leftover`) put their window back as
//! winman reports it; any other window that turns up parked at a corner is centred on its
//! screen (`stray`). A parked window that winman's snapshot loses but the window server
//! still has keeps its row and its workspace: it returns still parked (flick-8f43, flick-cb18).
//! Pure Rust: the window-server checks come in as functions.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::WinId;
use super::store::Parked;
use crate::platform::Rect;
use crate::platform::winman::WinInfo;

#[derive(Debug, Default)]
pub struct Parking {
    /// Windows this run parked, by id, as in `tile_hidden`; some may be missing from the
    /// snapshot for a while.
    parked: BTreeMap<WinId, Parked>,
    /// Rows a killed Flick left whose window still exists but winman has not reported yet.
    leftover: BTreeMap<WinId, Parked>,
    /// Every window seen in a snapshot and not gone since.
    seen: BTreeSet<WinId>,
}

/// What a snapshot changed.
#[derive(Debug, Default, PartialEq)]
pub struct CatchUp {
    /// Windows that closed (or left the snapshot unparked): the model forgets them.
    pub gone: Vec<WinId>,
    /// Leftover and stray windows to put back, at these frames.
    pub moves: Vec<(WinId, Rect)>,
    /// Rows to delete.
    pub forget: Vec<WinId>,
    /// Windows new in this snapshot (or back after leaving it).
    pub fresh: Vec<WinId>,
}

impl Parking {
    /// Take the rows of a killed Flick whose window still exists.
    pub fn load(&mut self, rows: Vec<Parked>) {
        self.leftover = rows.into_iter().map(|r| (r.id, r)).collect();
    }

    pub fn ids(&self) -> BTreeSet<WinId> {
        self.parked.keys().copied().collect()
    }

    /// Record windows just parked, with their rows.
    pub fn park(&mut self, rows: Vec<Parked>) {
        self.parked.extend(rows.into_iter().map(|r| (r.id, r)));
    }

    /// Forget parked window `id`, which goes back on screen: its row.
    pub fn unpark(&mut self, id: WinId) -> Option<Parked> {
        self.parked.remove(&id)
    }

    /// The windows parked before a display change (`before`) that are still parked and in
    /// the snapshot, at their saved frames: to park again, at their screen's corner now.
    pub fn again(&self, before: &BTreeSet<WinId>, windows: &[WinInfo]) -> Vec<(WinId, Rect)> {
        let reported = |id: &WinId| windows.iter().any(|w| w.id == *id);
        let rows = self.parked.values().filter(|r| before.contains(&r.id) && reported(&r.id));
        rows.map(|r| (r.id, r.frame)).collect()
    }

    /// Catch up with `windows`, the snapshot. `exists` asks the window server whether a
    /// window is still there; `stray` gives where a window parked at a screen corner goes.
    pub fn catch_up(
        &mut self,
        windows: &[WinInfo],
        exists: impl Fn(WinId) -> bool,
        stray: impl Fn(Rect) -> Option<Rect>,
    ) -> CatchUp {
        let live: HashSet<WinId> = windows.iter().map(|w| w.id).collect();
        let mut up = CatchUp::default();
        // The snapshot can miss a window for a while (AXWindows leaves out other Spaces'): a
        // parked one keeps its row and its workspace, a leftover one its row, until it is back
        // or really gone.
        let mut closed: Vec<WinId> = self.leftover.keys().chain(self.parked.keys()).copied().collect();
        closed.retain(|id| !live.contains(id) && !exists(*id));
        for id in &closed {
            self.leftover.remove(id);
            self.parked.remove(id);
        }
        up.gone.clone_from(&closed);
        up.forget = closed;
        let missing: Vec<WinId> = self.seen.iter().copied().filter(|id| !live.contains(id)).collect();
        for id in missing {
            self.seen.remove(&id);
            if !self.parked.contains_key(&id) && !up.gone.contains(&id) {
                up.gone.push(id);
            }
        }
        for w in windows.iter().filter(|w| self.seen.insert(w.id)) {
            up.fresh.push(w.id);
            if let Some(row) = self.leftover.remove(&w.id) {
                up.moves.push((w.id, row.frame));
                up.forget.push(w.id);
            } else if let Some(frame) = stray(w.frame).filter(|_| !self.parked.contains_key(&w.id)) {
                up.moves.push((w.id, frame));
            }
        }
        up
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::winman::{AppInfo, Button, Focus};

    const CORNER: f64 = 5000.0;

    fn win(id: WinId, x: f64) -> WinInfo {
        WinInfo {
            id,
            app: AppInfo { pid: 1, bundle_id: None, hidden: false },
            title: String::new(),
            frame: Rect { x, y: 0.0, w: 10.0, h: 10.0 },
            subrole: None,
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

    fn row(id: WinId, x: f64) -> Parked {
        Parked { id, pid: 1, bundle_id: None, frame: Rect { x, y: 0.0, w: 10.0, h: 10.0 } }
    }

    fn stray(f: Rect) -> Option<Rect> {
        (f.x == CORNER).then_some(Rect { x: 1.0, ..f })
    }

    #[test]
    fn leftover_rows_and_strays_go_back_once() {
        let mut p = Parking::default();
        p.load(vec![row(1, 11.0), row(2, 22.0), row(3, 33.0)]);
        // 1 is back; 2 not reported yet but exists; 3 is gone; 4 sits at a corner, 5 does not.
        let up = p.catch_up(&[win(1, CORNER), win(4, CORNER), win(5, 0.0)], |id| id != 3, stray);
        assert_eq!(up.gone, [3]);
        assert_eq!(up.forget, [3, 1]);
        assert_eq!(up.moves, [(1, row(1, 11.0).frame), (4, Rect { x: 1.0, ..win(4, 0.0).frame })]);
        // Seen windows are not put back again; 2 returns.
        let up = p.catch_up(&[win(1, CORNER), win(2, CORNER), win(4, CORNER)], |_| true, stray);
        let moves = vec![(2, row(2, 22.0).frame)];
        assert_eq!(up, CatchUp { gone: vec![5], moves, forget: vec![2], fresh: vec![2] });
    }

    #[test]
    fn parked_windows_keep_their_rows_while_the_snapshot_misses_them() {
        let mut p = Parking::default();
        p.catch_up(&[win(1, 0.0), win(2, 0.0)], |_| true, stray);
        p.park(vec![row(1, 0.0), row(2, 0.0)]);
        assert_eq!(p.ids(), BTreeSet::from([1, 2]));
        // Both leave the snapshot; 2 is really gone.
        let up = p.catch_up(&[], |id| id == 1, stray);
        assert_eq!((up.gone, up.forget), (vec![2], vec![2]));
        // 1 comes back parked at a corner: not a stray, it keeps its row.
        let up = p.catch_up(&[win(1, CORNER)], |_| true, stray);
        assert_eq!(up, CatchUp { fresh: vec![1], ..CatchUp::default() });
        assert_eq!(p.unpark(1), Some(row(1, 0.0)));
        assert_eq!(p.unpark(1), None);
    }
}
