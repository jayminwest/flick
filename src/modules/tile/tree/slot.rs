//! Where a window sat in its tree, so it can go back there: a minimized, full-screen or
//! hidden tile, one winman stopped reporting, or one that closed while the screen was locked
//! (`AeroSpace` `normalizeLayoutReason.swift`, `closedWindowsCache.swift`). Taking a
//! window out and putting it back at its `Slot` gives the same tree, normalization included,
//! when nothing else changed meanwhile; otherwise it lands near its old place.

use super::{Child, Container, Layout, Node, Orientation, Tree, WinId};

/// A window's place: its path, its weight, what normalization did when it left, and its
/// place in the focus history.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    path: Vec<usize>,
    weight: f64,
    zoomed: bool,
    shape: Shape,
    /// The windows focused since it was and those focused before it (`Tree::recent`, most
    /// recent first); None when it was never focused.
    recent: Option<(Vec<WinId>, Vec<WinId>)>,
}

/// What taking the window out did to its parent.
#[derive(Clone, Debug, PartialEq)]
enum Shape {
    /// The parent kept its other children.
    Kept,
    /// A nested parent had one other child, which took the parent's place: wrap it again in
    /// a container with this layout, the other child at this weight.
    Wrapped { layout: Layout, sibling: f64 },
    /// The root had one other child, a container, whose children the root took: that
    /// container comes back at this weight under a root of this orientation and layout.
    Root { orientation: Orientation, layout: Layout, sibling: f64 },
}

impl Tree {
    /// Where `win` sits now; None when it is not in the tree.
    pub fn slot(&self, win: WinId) -> Option<Slot> {
        let path = self.path(win)?;
        let (&i, up) = path.split_last()?;
        let parent = self.container(up)?;
        let weight = parent.children[i].weight;
        let shape = match &parent.children[..] {
            [a, b] => {
                let other = if i == 0 { b } else { a };
                match (up.is_empty(), &other.node) {
                    (false, _) => Shape::Wrapped { layout: parent.layout, sibling: other.weight },
                    (true, Node::Split(_)) => Shape::Root {
                        orientation: parent.orientation,
                        layout: parent.layout,
                        sibling: other.weight,
                    },
                    (true, Node::Window(_)) => Shape::Kept,
                }
            }
            _ => Shape::Kept,
        };
        let at = self.recent.iter().position(|&w| w == win);
        let recent = at.map(|i| (self.recent[..i].to_vec(), self.recent[i + 1..].to_vec()));
        Some(Slot { path, weight, zoomed: self.zoom == Some(win), shape, recent })
    }

    /// Put `win` back at `slot`; where the tree changed too much for that, it goes in as
    /// `insert` puts it. Either way it takes its old place in the focus history. False when
    /// it is already in the tree.
    pub fn insert_at(&mut self, win: WinId, slot: &Slot) -> bool {
        if self.contains(win) {
            return false;
        }
        if self.put(win, slot) {
            self.normalize();
            if slot.zoomed && self.zoom.is_none() {
                self.zoom = Some(win);
            }
        } else {
            self.insert(win);
        }
        self.remember(win, slot);
        true
    }

    /// Put `win` back in the focus history: after every window still there that was focused
    /// after it, and before the first one focused before it that follows those (flick-c8c2c2).
    fn remember(&mut self, win: WinId, slot: &Slot) {
        let Some((newer, older)) = &slot.recent else { return };
        let from = self.recent.iter().rposition(|w| newer.contains(w)).map_or(0, |i| i + 1);
        let at = self.recent[from..].iter().position(|w| older.contains(w)).map_or(self.recent.len(), |i| from + i);
        self.recent.insert(at, win);
    }

    fn put(&mut self, win: WinId, slot: &Slot) -> bool {
        let Some((&i, up)) = slot.path.split_last() else { return false };
        let leaf = Child { weight: slot.weight, node: Node::Window(win) };
        match slot.shape {
            Shape::Kept => {
                let Some(c) = self.container_mut(up) else { return false };
                c.children.insert(i.min(c.children.len()), leaf);
            }
            Shape::Wrapped { layout, sibling } => {
                let Some((&j, above)) = up.split_last() else { return false };
                let Some(c) = self.container_mut(above) else { return false };
                let Some(at) = c.children.get_mut(j) else { return false };
                let other = Child { weight: sibling, node: std::mem::replace(&mut at.node, Node::Window(win)) };
                at.node = Node::Split(pair(layout, leaf, other, i));
            }
            Shape::Root { orientation, layout, sibling } => {
                if self.root.children.is_empty() {
                    return false;
                }
                let other = Child { weight: sibling, node: Node::Split(std::mem::take(&mut self.root)) };
                self.root = Container { orientation, ..pair(layout, leaf, other, i) };
            }
        }
        true
    }
}

/// A container with `leaf` at index `i` (0 or 1) and `other` beside it; `normalize` sets
/// its orientation.
fn pair(layout: Layout, leaf: Child, other: Child, i: usize) -> Container {
    let children = if i == 0 { vec![leaf, other] } else { vec![other, leaf] };
    Container { orientation: Orientation::H, layout, children }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(n: WinId, weight: f64) -> Child {
        Child { weight, node: Node::Window(n) }
    }

    fn split(orientation: Orientation, layout: Layout, weight: f64, children: Vec<Child>) -> Child {
        Child { weight, node: Node::Split(Container { orientation, layout, children }) }
    }

    fn tree(orientation: Orientation, layout: Layout, children: Vec<Child>) -> Tree {
        Tree::from_root(Container { orientation, layout, children })
    }

    /// Trees with every shape a window can leave: kept, wrapped (a window or a container
    /// takes the parent's place) and a root that takes a container's children.
    fn trees() -> Vec<Tree> {
        use {Layout::*, Orientation::*};
        let nested = || split(V, Accordion, 3.0, vec![win(2, 2.0), split(H, Tiles, 0.5, vec![win(3, 1.0), win(4, 4.0)])]);
        vec![
            tree(H, Tiles, vec![win(1, 1.5), nested(), win(5, 0.25)]),
            tree(V, Accordion, vec![win(1, 2.0), nested()]),
            tree(H, Tiles, vec![nested(), win(1, 2.0)]),
            tree(H, Tiles, vec![win(1, 2.0), win(2, 0.5)]),
            tree(V, Tiles, vec![win(1, 1.0)]),
        ]
    }

    #[test]
    fn a_window_goes_back_where_it_was() {
        for t in trees() {
            for w in t.windows() {
                let mut back = t.clone();
                let slot = back.slot(w).unwrap();
                assert!(back.remove(w));
                assert!(back.insert_at(w, &slot));
                assert_eq!(back.root(), t.root(), "window {w}");
                assert!(!back.insert_at(w, &slot));
            }
        }
    }

    #[test]
    fn windows_that_left_one_by_one_go_back_last_first() {
        for t in trees() {
            let all = t.windows();
            for a in &all {
                for b in all.iter().filter(|b| *b != a) {
                    let mut back = t.clone();
                    let sa = back.slot(*a).unwrap();
                    back.remove(*a);
                    let sb = back.slot(*b).unwrap();
                    back.remove(*b);
                    back.insert_at(*b, &sb);
                    back.insert_at(*a, &sa);
                    assert_eq!(back.root(), t.root(), "windows {a} then {b}");
                }
            }
        }
    }

    #[test]
    fn a_window_takes_its_old_place_in_the_focus_history() {
        let t = || {
            let mut t = tree(Orientation::H, Layout::Tiles, vec![win(1, 1.0), win(2, 1.0), win(3, 1.0), win(4, 1.0)]);
            for w in [3, 2, 1] {
                assert!(t.focus(w));
            }
            t
        };
        // 1, 2, 3 by focus; 2 leaves and comes back with nothing else changed.
        let mut back = t();
        let slot = back.slot(2).unwrap();
        back.remove(2);
        back.insert_at(2, &slot);
        assert_eq!(back.recent, [1, 2, 3]);
        // 3 is focused meanwhile: now ahead of 2; 1 still was.
        let mut back = t();
        let slot = back.slot(2).unwrap();
        back.remove(2);
        back.focus(3);
        back.insert_at(2, &slot);
        assert_eq!(back.recent, [3, 1, 2]);
        // The most recent leaves, a new window is focused meanwhile: behind it, before 2.
        let mut back = t();
        let slot = back.slot(1).unwrap();
        back.remove(1);
        back.focus(4);
        back.insert_at(1, &slot);
        assert_eq!(back.recent, [4, 1, 2, 3]);
        // Never focused: it stays out of the history. Into an emptied tree: alone in it.
        let mut back = t();
        let slot = back.slot(4).unwrap();
        back.remove(4);
        back.insert_at(4, &slot);
        assert_eq!(back.recent, [1, 2, 3]);
        let slot = back.slot(3).unwrap();
        back.remove(3);
        back.remove(2);
        back.remove(1);
        back.remove(4);
        back.insert_at(3, &slot);
        assert_eq!(back.recent, [3]);
    }

    #[test]
    fn a_zoomed_window_comes_back_zoomed() {
        let mut t = tree(Orientation::H, Layout::Tiles, vec![win(1, 1.0), win(2, 1.0)]);
        t.toggle_zoom(2);
        let slot = t.slot(2).unwrap();
        t.remove(2);
        assert_eq!(t.zoomed(), None);
        t.insert_at(2, &slot);
        assert_eq!(t.zoomed(), Some(2));
        assert_eq!(t.slot(9), None);
    }

    #[test]
    fn a_changed_tree_takes_the_window_near_its_old_place() {
        use {Layout::*, Orientation::*};
        // Kept: its index is past the end now.
        let mut t = tree(H, Tiles, vec![win(1, 1.0), win(2, 1.0), win(3, 1.0)]);
        let slot = t.slot(3).unwrap();
        t.remove(3);
        t.remove(2);
        t.insert_at(3, &slot);
        assert_eq!(t.windows(), [1, 3]);
        // Wrapped: its parent's place is gone; and a root it would wrap is empty.
        let mut t = tree(H, Tiles, vec![win(1, 1.0), split(V, Tiles, 1.0, vec![win(2, 1.0), win(3, 1.0)])]);
        let (s3, s1) = (t.slot(3).unwrap(), t.slot(1).unwrap());
        t.remove(3);
        t.remove(1);
        t.insert_at(3, &s3);
        assert_eq!(t.windows(), [2, 3]);
        t.remove(2);
        t.remove(3);
        t.insert_at(1, &s1);
        assert_eq!(t.windows(), [1]);
        // A path into a window, not a container.
        let mut t = tree(H, Tiles, vec![win(1, 1.0), split(V, Tiles, 1.0, vec![win(2, 1.0), win(3, 1.0), win(4, 1.0)])]);
        let slot = t.slot(4).unwrap();
        t.remove(4);
        t.remove(3);
        t.insert_at(4, &slot);
        assert_eq!(t.windows(), [1, 2, 4]);
        // A wrapped slot whose path no longer reaches anything.
        let mut t = tree(H, Tiles, vec![win(1, 1.0), split(V, Tiles, 1.0, vec![win(2, 1.0), win(3, 1.0)])]);
        let slot = t.slot(3).unwrap();
        t.remove(3);
        t.remove(2);
        t.insert_at(3, &slot);
        assert_eq!(t.windows(), [1, 3]);
    }
}
