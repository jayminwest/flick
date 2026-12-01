//! The tree ops a mouse drag needs: move one edge of a tile by pixels (a resize with the
//! mouse), and put a window beside another (a drop on another screen). Each ends normalized,
//! like the ops in `tree`. Ported from `AeroSpace` (MIT, commit bc6be84):
//! mouse/resizeWithMouse.swift and mouse/moveWithMouse.swift.

use super::ops::MIN_TILE;
use super::{Child, Layout, Node, Orientation, Tree, WinId};
use crate::modules::tile::layout::{self, Frame, Opts};

/// A side of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Up, Side::Down];

    fn orientation(self) -> Orientation {
        match self {
            Side::Left | Side::Right => Orientation::H,
            Side::Up | Side::Down => Orientation::V,
        }
    }

    /// The side looks toward the start of its axis (left or up).
    fn before(self) -> bool {
        matches!(self, Side::Left | Side::Up)
    }

    /// How far `to`'s edge on this side lies outside `from`'s, in pixels (negative: inside).
    pub fn grow(self, from: Frame, to: Frame) -> i32 {
        match self {
            Side::Left => from.x - to.x,
            Side::Right => (to.x + to.w) - (from.x + from.w),
            Side::Up => from.y - to.y,
            Side::Down => (to.y + to.h) - (from.y + from.h),
        }
    }
}

impl Tree {
    /// Move `win`'s `side` edge out by `grow` pixels (negative: in), as laid out in `area`.
    /// In the nearest tiles container from `win` up with a child on that side, `win`'s
    /// branch gains `grow` and the children on that side lose it, split evenly; each
    /// container below it along the same axis gives the change to `win`'s branch, so its
    /// other edges stay put. Those containers' weights become their pixel sizes, and every
    /// tile involved keeps at least `MIN_TILE`. False when no container has a child that way.
    pub fn move_edge(&mut self, win: WinId, side: Side, grow: i32, area: Frame, opts: Opts) -> bool {
        let Some(path) = self.path(win) else { return false };
        let (axis, before) = (side.orientation(), side.before());
        let found = (0..path.len()).rev().find(|&k| {
            self.container(&path[..k]).is_some_and(|c| {
                let toward = if before { path[k] > 0 } else { path[k] + 1 < c.children.len() };
                c.orientation == axis && c.layout == Layout::Tiles && toward
            })
        });
        let Some(k) = found else { return false };
        let Some(levels) = self.sizes(&path, k, axis, area, opts) else { return false };
        let i = path[k];
        let range = if before { 0..i } else { i + 1..levels[0].1.len() };
        let count = range.len() as f64;
        let lo = levels.iter().map(|(j, s)| MIN_TILE - s[path[*j]]).fold(f64::MIN, f64::max);
        let hi = levels[0].1[range.clone()].iter().map(|s| (s - MIN_TILE) * count).fold(f64::MAX, f64::min);
        let grow = if lo <= hi { f64::from(grow).clamp(lo, hi) } else { 0.0 };
        for (j, mut sizes) in levels {
            sizes[path[j]] += grow;
            if j == k {
                sizes[range.clone()].iter_mut().for_each(|s| *s -= grow / count);
            }
            let Some(c) = self.container_mut(&path[..j]) else { return false };
            c.children.iter_mut().zip(sizes).for_each(|(ch, s)| ch.weight = s);
        }
        self.normalize();
        true
    }

    /// The pixel size along `o` of each child of every container on `path` from depth `k`
    /// down that splits along `o`, by depth, as laid out in `area`.
    fn sizes(&self, path: &[usize], k: usize, o: Orientation, area: Frame, opts: Opts) -> Option<Vec<(usize, Vec<f64>)>> {
        let mut out = vec![];
        for j in k..path.len() {
            let c = self.container(&path[..j])?;
            if c.orientation != o {
                continue;
            }
            let r = layout::rect_at(self, &path[..j], area, opts)?;
            let extent = f64::from(if o == Orientation::H { r.w } else { r.h });
            let total: f64 = c.children.iter().map(|ch| ch.weight).sum();
            out.push((j, c.children.iter().map(|ch| ch.weight * extent / total).collect()));
        }
        Some(out)
    }

    /// Put `win` beside `target` (after it when `after`) in `target`'s container, at the mean
    /// weight there; first under the root when `target` is None or not in the tree. False
    /// when `win` is already in the tree.
    pub fn insert_beside(&mut self, win: WinId, target: Option<WinId>, after: bool) -> bool {
        if self.contains(win) {
            return false;
        }
        let at = target.and_then(|t| self.path(t)).and_then(|p| {
            let (&i, parent) = p.split_last()?;
            Some((parent.to_vec(), i + usize::from(after)))
        });
        let (parent, index) = at.unwrap_or_default();
        let Some(c) = self.container_mut(&parent) else { return false };
        let weight = c.mean_weight();
        c.children.insert(index, Child { weight, node: Node::Window(win) });
        self.normalize();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::tile::tree::Container;

    const AREA: Frame = Frame { x: 0, y: 0, w: 1000, h: 800 };

    fn win(n: WinId, weight: f64) -> Child {
        Child { weight, node: Node::Window(n) }
    }

    fn split(orientation: Orientation, children: Vec<Child>) -> Child {
        Child { weight: 1.0, node: Node::Split(Container { orientation, layout: Layout::Tiles, children }) }
    }

    fn tree(children: Vec<Child>) -> Tree {
        Tree::from_root(Container { orientation: Orientation::H, layout: Layout::Tiles, children })
    }

    fn frames(t: &Tree) -> Vec<(WinId, Frame)> {
        layout::layout(t, AREA, Opts::default())
    }

    fn frame_of(t: &Tree, w: WinId) -> Frame {
        frames(t).into_iter().find(|(id, _)| *id == w).unwrap().1
    }

    #[test]
    fn an_edge_moves_and_the_tiles_on_that_side_share_the_change() {
        let mut t = tree(vec![win(1, 1.0), win(2, 1.0), win(3, 2.0)]);
        // 1: 0-250, 2: 250-500, 3: 500-1000. 2's right edge 100 px out: 3 loses it all.
        assert!(t.move_edge(2, Side::Right, 100, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 2), Frame { x: 250, w: 350, ..AREA });
        assert_eq!(frame_of(&t, 3), Frame { x: 600, w: 400, ..AREA });
        // 3's left edge 60 px out: 1 and 2 lose 30 each.
        assert!(t.move_edge(3, Side::Left, 60, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 1).w, 220);
        assert_eq!(frame_of(&t, 2), Frame { x: 220, w: 320, ..AREA });
        // No tile above or left of 1.
        assert!(!t.move_edge(1, Side::Left, 10, AREA, Opts::default()));
        assert!(!t.move_edge(1, Side::Up, 10, AREA, Opts::default()));
        assert!(!t.move_edge(9, Side::Right, 10, AREA, Opts::default()));
    }

    #[test]
    fn a_nested_tile_moves_its_branch_and_keeps_its_other_edges() {
        // 1 | (2 / (3 | 4)): 3's left edge moves; 4 keeps its size.
        let inner = split(Orientation::H, vec![win(3, 1.0), win(4, 1.0)]);
        let mut t = tree(vec![win(1, 1.0), split(Orientation::V, vec![win(2, 1.0), inner])]);
        let before = frame_of(&t, 4);
        assert!(t.move_edge(3, Side::Left, 100, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 1).w, 400);
        assert_eq!(frame_of(&t, 3), Frame { x: 400, y: 400, w: 350, h: 400 });
        assert_eq!(frame_of(&t, 4), before);
        assert_eq!(frame_of(&t, 2), Frame { x: 400, y: 0, w: 600, h: 400 });
        // 2's bottom edge up 100: the (3 | 4) row grows.
        assert!(t.move_edge(2, Side::Down, -100, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 3).y, 300);
    }

    #[test]
    fn every_tile_keeps_the_minimum() {
        let mut t = tree(vec![win(1, 1.0), win(2, 1.0)]);
        assert!(t.move_edge(1, Side::Right, 2000, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 2).w, MIN_TILE as i32);
        assert!(t.move_edge(1, Side::Right, -2000, AREA, Opts::default()));
        assert_eq!(frame_of(&t, 1).w, MIN_TILE as i32);
        // A container too small for the minimum leaves the weights as they are.
        let tiny = Frame { w: 30, ..AREA };
        let mut t = tree(vec![win(1, 1.0), win(2, 1.0)]);
        assert!(t.move_edge(1, Side::Right, 5, tiny, Opts::default()));
        assert_eq!(layout::layout(&t, tiny, Opts::default())[0].1.w, 15);
    }

    #[test]
    fn the_grow_of_each_side() {
        let from = Frame { x: 100, y: 100, w: 300, h: 200 };
        let to = Frame { x: 90, y: 120, w: 330, h: 170 };
        let grows: Vec<i32> = Side::ALL.iter().map(|s| s.grow(from, to)).collect();
        assert_eq!(grows, [10, 20, -20, -10]);
    }

    #[test]
    fn a_window_goes_beside_another_or_first() {
        let mut t = tree(vec![win(1, 1.0), split(Orientation::V, vec![win(2, 1.0), win(3, 3.0)])]);
        assert!(t.insert_beside(4, Some(2), false));
        assert!(t.insert_beside(5, Some(3), true));
        assert_eq!(t.windows(), [1, 4, 2, 3, 5]);
        assert!(t.insert_beside(6, None, true));
        assert!(t.insert_beside(7, Some(99), false));
        assert_eq!(t.windows(), [7, 6, 1, 4, 2, 3, 5]);
        assert!(!t.insert_beside(7, Some(1), false));
        let mut empty = Tree::default();
        assert!(empty.insert_beside(1, Some(2), true));
        assert_eq!(empty.windows(), [1]);
    }
}
