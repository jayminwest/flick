use std::collections::BTreeSet;

use super::*;
use crate::modules::tile::keys::Go;
use crate::modules::tile::reconcile::{Moves, World};
use crate::modules::tile::rules::{self, Rules};
use crate::modules::tile::workspace::{COUNT, Match, Screen};
use crate::platform::winman::{AppInfo, Button, Focus};

const LAPTOP: Rect = Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 };
const DELL: Rect = Rect { x: 1000.0, y: 0.0, w: 2000.0, h: 1000.0 };

fn screens() -> Vec<Screen> {
    vec![
        Screen { id: 1, name: "Built-in Retina Display".into(), built_in: true, area: LAPTOP },
        Screen { id: 2, name: "DELL U2723QE".into(), built_in: false, area: DELL },
    ]
}

fn ws(n: usize) -> Ws {
    Ws::new(n).unwrap()
}

/// 1 on the laptop, 3 on the DELL.
fn model() -> Model {
    let mut pins: [Vec<Match>; COUNT] = Default::default();
    pins[0] = vec![Match::BuiltIn];
    pins[2] = vec![Match::parse("DELL")];
    Model::new(pins, Rules::new(vec![], vec![]))
}

fn win(id: WinId) -> WinInfo {
    WinInfo {
        id,
        app: AppInfo { pid: id as i32 * 10, bundle_id: None, hidden: false },
        title: String::new(),
        frame: Rect { x: 10.0, y: 10.0, w: 300.0, h: 200.0 },
        subrole: Some(rules::STANDARD.into()),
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

/// The world with window `focus` focused by macOS.
fn world(windows: &[WinInfo], focus: WinId) -> World<'_> {
    World { windows, front: Some(focus as i32 * 10), mouse_down: false, screens: screens(), regular: |_| true }
}

/// The model's moves, applied to `windows`.
fn settle(m: &mut Model, windows: &mut [WinInfo]) -> Moves {
    let moves = m.moves(windows, &BTreeSet::new());
    for (id, r) in &moves.place {
        windows.iter_mut().filter(|w| w.id == *id).for_each(|w| w.frame = *r);
    }
    moves
}

/// `ids` tile on the laptop (1, 2: each half) and `dell` on the DELL; `focus` has focus.
fn setup(ids: &[WinId], dell: &[WinId], focus: WinId) -> (Model, Vec<WinInfo>) {
    let mut m = model();
    let mut windows: Vec<WinInfo> = ids.iter().map(|&id| win(id)).collect();
    m.update(world(&windows, 0));
    if !dell.is_empty() {
        m.switch(Go::To(ws(3)));
        windows.extend(dell.iter().map(|&id| win(id)));
        m.update(world(&windows, 0));
    }
    for w in &mut windows {
        w.focus = Focus { focused: w.id == focus, main: w.id == focus };
    }
    m.update(world(&windows, focus));
    settle(&mut m, &mut windows);
    (m, windows)
}

fn moved(id: WinId) -> Change {
    Change::Moved { id, drag: true }
}

fn resized(id: WinId) -> Change {
    Change::Resized { id, drag: true }
}

fn none() -> BTreeSet<WinId> {
    BTreeSet::new()
}

fn placed(moves: &Moves) -> Vec<WinId> {
    moves.place.iter().map(|(w, _)| *w).collect()
}

fn set(windows: &mut [WinInfo], id: WinId, frame: Rect) {
    windows.iter_mut().filter(|w| w.id == id).for_each(|w| w.frame = frame);
}

#[test]
fn a_tile_dropped_on_another_swaps_with_it() {
    let (mut m, mut windows) = setup(&[1, 2], &[], 1);
    set(&mut windows, 1, Rect { x: 600.0, y: 50.0, w: 500.0, h: 800.0 });
    m.follow_mouse(&[moved(1)], &windows, &none(), None);
    assert_eq!(m.dragged(), Some(1));
    // While dragged it is left where the mouse puts it.
    assert!(settle(&mut m, &mut windows).place.is_empty());
    m.follow_mouse(&[Change::MouseUp], &windows, &none(), Some((700.0, 300.0)));
    assert_eq!((m.dragged(), m.tree(ws(1)).windows()), (None, vec![2, 1]));
    assert_eq!(settle(&mut m, &mut windows).place, [(1, Rect { x: 500.0, w: 500.0, ..LAPTOP }), (2, Rect { w: 500.0, ..LAPTOP })]);
}

#[test]
fn a_drop_on_itself_or_off_every_screen_snaps_it_back() {
    let (mut m, mut windows) = setup(&[1, 2], &[], 1);
    for at in [(200.0, 300.0), (-50.0, 300.0)] {
        set(&mut windows, 1, Rect { x: 40.0, y: 50.0, w: 500.0, h: 800.0 });
        m.follow_mouse(&[moved(1), Change::MouseUp], &windows, &none(), Some(at));
        assert_eq!(m.tree(ws(1)).windows(), [1, 2]);
        assert_eq!(placed(&settle(&mut m, &mut windows)), [1]);
    }
    // No pointer: nothing to drop on.
    m.follow_mouse(&[moved(1), Change::MouseUp], &windows, &none(), None);
    assert_eq!(m.tree(ws(1)).windows(), [1, 2]);
}

#[test]
fn a_tile_dropped_on_another_screen_goes_beside_the_tile_under_the_pointer() {
    let (mut m, mut windows) = setup(&[1, 2], &[3], 1);
    assert_eq!(m.tree(ws(3)).windows(), [3]);
    // Right half of 3: after it; 1 joins workspace 3 and has focus there.
    m.follow_mouse(&[moved(1), Change::MouseUp], &windows, &none(), Some((2500.0, 300.0)));
    assert_eq!((m.tree(ws(1)).windows(), m.tree(ws(3)).windows()), (vec![2], vec![3, 1]));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(1), ws(3)));
    settle(&mut m, &mut windows);
    // 2, dragged onto the left half of 3: before it.
    let mut windows: Vec<WinInfo> = windows.into_iter().map(|w| WinInfo { focus: Focus { focused: w.id == 2, main: false }, ..w }).collect();
    m.update(world(&windows, 2));
    m.follow_mouse(&[moved(2), Change::MouseUp], &windows, &none(), Some((1100.0, 300.0)));
    assert_eq!((m.tree(ws(1)).windows(), m.tree(ws(3)).windows()), (vec![], vec![2, 3, 1]));
    settle(&mut m, &mut windows);
    // Back to the empty laptop workspace: first in its tree.
    m.follow_mouse(&[moved(2), Change::MouseUp], &windows, &none(), Some((500.0, 300.0)));
    assert_eq!((m.tree(ws(1)).windows(), m.tree(ws(3)).windows()), (vec![2], vec![3, 1]));
}

#[test]
fn the_half_follows_the_split_under_the_pointer() {
    let (mut m, windows) = setup(&[1], &[3, 4], 1);
    // 3 and 4 side by side on the DELL; turn them into a column: 4 below 3.
    let mut column = m.tree(ws(3)).clone();
    column.join(4, Orientation::H, false);
    *m.tree_mut(ws(3)) = column;
    // The pointer on 4's top half: before it.
    m.follow_mouse(&[moved(1), Change::MouseUp], &windows, &none(), Some((1100.0, 600.0)));
    assert_eq!(m.tree(ws(3)).windows(), [3, 1, 4]);
}

#[test]
fn a_float_dropped_on_another_screen_joins_its_workspace() {
    let mut m = model();
    let dialog = WinInfo { subrole: Some("AXDialog".into()), focus: Focus { focused: true, main: true }, ..win(5) };
    let mut windows = vec![dialog];
    m.update(world(&windows, 5));
    assert_eq!(m.kind(5), Some(Kind::Float));
    set(&mut windows, 5, Rect { x: 1500.0, y: 100.0, w: 300.0, h: 200.0 });
    m.follow_mouse(&[moved(5), Change::MouseUp], &windows, &none(), Some((0.0, 0.0)));
    assert_eq!(m.workspaces().workspace_of(5), Some(ws(3)));
    // Dropped where it already was: nothing changes; it is not placed.
    m.follow_mouse(&[moved(5), Change::MouseUp], &windows, &none(), Some((0.0, 0.0)));
    assert_eq!(m.workspaces().workspace_of(5), Some(ws(3)));
    assert!(settle(&mut m, &mut windows).place.is_empty());
    // A float winman no longer reports is dropped nowhere.
    m.follow_mouse(&[moved(5)], &windows, &none(), None);
    m.follow_mouse(&[Change::MouseUp], &[], &none(), Some((0.0, 0.0)));
    assert_eq!((m.dragged(), m.workspaces().workspace_of(5)), (None, Some(ws(3))));
}

#[test]
fn only_a_focused_unparked_window_with_the_button_down_is_dragged() {
    let (mut m, mut windows) = setup(&[1, 2], &[], 1);
    set(&mut windows, 2, Rect { x: 700.0, ..LAPTOP });
    set(&mut windows, 1, Rect { x: 40.0, ..LAPTOP });
    let parked = BTreeSet::from([1]);
    let changes = [moved(2), Change::Moved { id: 1, drag: false }];
    m.follow_mouse(&changes, &windows, &none(), None);
    m.follow_mouse(&[moved(1)], &windows, &parked, None);
    assert_eq!(m.dragged(), None);
    assert_eq!(placed(&settle(&mut m, &mut windows)), [1, 2]);
    // While 1 is dragged, 2 moving is not a second drag; a closed window is not dragged.
    m.follow_mouse(&[moved(1), moved(2), moved(9)], &windows, &none(), None);
    assert_eq!(m.dragged(), Some(1));
    // Not even once macOS has focused 2.
    let windows: Vec<WinInfo> = windows.into_iter().map(|w| WinInfo { focus: Focus { focused: w.id == 2, main: false }, ..w }).collect();
    m.update(world(&windows, 2));
    m.follow_mouse(&[moved(2)], &windows, &none(), None);
    assert_eq!(m.dragged(), Some(1));
    assert_eq!(m.remove(1), None);
    assert_eq!(m.dragged(), None);
}

#[test]
fn a_resize_moves_the_neighbours_from_the_weights_before_the_drag() {
    let (mut m, mut windows) = setup(&[1, 2], &[], 1);
    // 1's right edge 100 px out: 2 shrinks while the drag goes on.
    set(&mut windows, 1, Rect { w: 600.0, ..LAPTOP });
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    assert_eq!(settle(&mut m, &mut windows).place, [(2, Rect { x: 600.0, w: 400.0, ..LAPTOP })]);
    // 50 px more: from the weights before the drag, not on top of the last step.
    set(&mut windows, 1, Rect { w: 650.0, ..LAPTOP });
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    assert_eq!(settle(&mut m, &mut windows).place, [(2, Rect { x: 650.0, w: 350.0, ..LAPTOP })]);
    // A move during it (its left edge) does not make it a move; 3 px is no change.
    set(&mut windows, 1, Rect { x: 3.0, w: 647.0, ..LAPTOP });
    m.follow_mouse(&[moved(1), Change::MouseUp], &windows, &none(), Some((900.0, 300.0)));
    assert_eq!(m.tree(ws(1)).windows(), [1, 2]);
    // The button up snaps 1 into its tile, and the sizes stay.
    assert_eq!(settle(&mut m, &mut windows).place, [(1, Rect { w: 650.0, ..LAPTOP })]);
    assert!(settle(&mut m, &mut windows).place.is_empty());
}

#[test]
fn a_tree_that_changes_under_a_resize_is_the_new_start() {
    let (mut m, mut windows) = setup(&[1, 2], &[], 1);
    set(&mut windows, 1, Rect { w: 600.0, ..LAPTOP });
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    // A third window joins meanwhile, after 1.
    m.tree_mut(ws(1)).insert(3);
    windows.push(win(3));
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    let before = m.tree(ws(1)).clone();
    m.follow_mouse(&[resized(1)], &windows, &none(), None);
    assert_eq!(m.tree(ws(1)), &before);
    set(&mut windows, 1, Rect { w: 700.0, ..LAPTOP });
    m.follow_mouse(&[resized(1), Change::MouseUp], &windows, &none(), None);
    let frames = crate::modules::tile::layout::layout(m.tree(ws(1)), frame(LAPTOP), Opts::default());
    assert_eq!(frames[0].1.w, 700);
}

#[test]
fn a_float_resized_with_the_mouse_changes_no_tree() {
    let mut m = model();
    let dialog = WinInfo { subrole: Some("AXDialog".into()), focus: Focus { focused: true, main: true }, ..win(5) };
    let mut windows = vec![dialog];
    m.update(world(&windows, 5));
    set(&mut windows, 5, Rect { w: 900.0, ..LAPTOP });
    m.follow_mouse(&[resized(5)], &windows, &none(), None);
    assert_eq!(m.dragged(), Some(5));
    m.follow_mouse(&[Change::MouseUp], &windows, &none(), Some((1500.0, 10.0)));
    assert_eq!(m.workspaces().workspace_of(5), Some(ws(1)));
    // A button up with no drag does nothing.
    m.follow_mouse(&[Change::MouseUp, Change::Created(9)], &windows, &none(), None);
}
