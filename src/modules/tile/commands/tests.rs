use super::*;
use crate::modules::tile::keys::{Go, Mode};
use crate::modules::tile::layout::{self, Frame};
use crate::modules::tile::reconcile::World;
use crate::modules::tile::rules::{self, Rules};
use crate::modules::tile::tree::{Child, Node, Orientation};
use crate::modules::tile::workspace::{COUNT, Match, Screen};
use crate::platform::Rect;
use crate::platform::winman::{AppInfo, Button, Focus};

const LAPTOP: Rect = Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 };
const DELL: Rect = Rect { x: 1000.0, y: 0.0, w: 2000.0, h: 1000.0 };

fn ws(n: usize) -> Ws {
    Ws::new(n).unwrap()
}

fn win(id: WinId) -> WinInfo {
    WinInfo {
        id,
        app: AppInfo { pid: 40 + id as i32, bundle_id: Some(format!("com.example.w{id}")), hidden: false },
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

fn dialog(id: WinId) -> WinInfo {
    WinInfo { subrole: Some("AXDialog".into()), ..win(id) }
}

/// A model with `windows` taken in: 1-2 on the laptop, 3-4 on the DELL.
fn model(windows: &[WinInfo]) -> Model {
    let mut pins: [Vec<Match>; COUNT] = Default::default();
    pins[0] = vec![Match::BuiltIn];
    pins[1] = vec![Match::BuiltIn];
    pins[2] = vec![Match::parse("DELL")];
    pins[3] = vec![Match::parse("DELL")];
    let mut m = Model::new(pins, Rules::default());
    let screens = vec![
        Screen { id: 1, name: "Built-in".into(), built_in: true, area: LAPTOP },
        Screen { id: 2, name: "DELL U2723QE".into(), built_in: false, area: DELL },
    ];
    m.update(World { windows, front: None, mouse_down: false, screens, regular: |_| true });
    m
}

fn tiles(m: &Model, n: usize) -> Vec<WinId> {
    m.tree(ws(n)).windows()
}

fn frames(m: &Model) -> Vec<(WinId, Frame)> {
    layout::layout(m.tree(ws(1)), Frame { x: 0, y: 0, w: 1000, h: 800 }, Opts::default())
}

fn frame_of(m: &Model, w: WinId) -> Frame {
    frames(m).into_iter().find(|(id, _)| *id == w).unwrap().1
}

fn said(m: &mut Model, action: Action, windows: &[WinInfo]) -> String {
    run(m, action, windows).said
}

#[test]
fn nothing_focused_runs_no_window_command() {
    let windows = [win(1)];
    let mut m = model(&windows);
    for a in [Action::Swap(Dir::Left), Action::Zoom, Action::Close, Action::Send(ws(2))] {
        assert_eq!(run(&mut m, a, &windows), Done::said("no focused window"));
    }
    // Arming is the caller's; balance and reset need no focus.
    assert_eq!(run(&mut m, Action::Arm(Mode::Prefix), &windows), Done::default());
    assert_eq!(said(&mut m, Action::Balance, &windows), "balanced workspace 1");
    assert_eq!(said(&mut m, Action::Reset, &windows), "reset workspace 1");
    // `on_window` takes only the prefix commands.
    m.focus_window(1);
    let nothing = "not a tile, or nothing that way";
    assert_eq!(on_window(&mut m, Action::Workspace(Go::Next), &windows), Done::said(nothing));
}

#[test]
fn swap_exchanges_the_focused_tile_with_its_neighbour() {
    let windows = [win(1), win(2), win(3)];
    let mut m = model(&windows);
    m.focus_window(1);
    assert_eq!(said(&mut m, Action::Swap(Dir::Right), &windows), "swapped 1 with 2");
    assert_eq!(tiles(&m, 1), [2, 1, 3]);
    assert_eq!(m.focused(), Some(1));
    assert_eq!(said(&mut m, Action::Swap(Dir::Up), &windows), "not a tile, or nothing that way");
}

#[test]
fn swap_at_the_edge_crosses_to_the_screen_that_way() {
    let windows = [win(1), win(2)];
    let mut m = model(&windows);
    m.focus_window(2);
    // The DELL's workspace 3 has no tiles: 2 moves there, focus follows.
    assert_eq!(said(&mut m, Action::Swap(Dir::Right), &windows), "moved 2 to workspace 3");
    assert_eq!((tiles(&m, 1), tiles(&m, 3)), (vec![1], vec![2]));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(2), ws(3)));
    // Back left: 2 trades places with 1, the window focus would enter there.
    assert_eq!(said(&mut m, Action::Swap(Dir::Left), &windows), "swapped 2 with 1");
    assert_eq!((tiles(&m, 1), tiles(&m, 3)), (vec![2], vec![1]));
    assert_eq!(m.workspaces().workspace_of(1), Some(ws(3)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(2), ws(1)));
    // No screen that way: nothing.
    assert_eq!(said(&mut m, Action::Swap(Dir::Down), &windows), "not a tile, or nothing that way");
}

#[test]
fn join_nests_the_focused_tile_with_its_neighbour() {
    let windows = [win(1), win(2), win(3)];
    let mut m = model(&windows);
    m.focus_window(2);
    assert_eq!(said(&mut m, Action::Join(Dir::Right), &windows), "joined 2");
    let root = m.tree(ws(1)).root();
    assert_eq!(root.children.len(), 2);
    let Node::Split(inner) = &root.children[1].node else { panic!("a split") };
    assert_eq!((inner.orientation, m.tree(ws(1)).windows()), (Orientation::V, vec![1, 2, 3]));
    assert_eq!(said(&mut m, Action::Join(Dir::Up), &windows), "not a tile, or nothing that way");
    assert_eq!(said(&mut m, Action::Join(Dir::Left), &windows), "joined 2");
}

#[test]
fn send_moves_the_focused_window_and_focus_stays_behind() {
    let windows = [win(1), win(2), dialog(3), dialog(4), win(5)];
    let mut m = model(&windows);
    m.focus_window(1);
    m.focus_window(2);
    let done = run(&mut m, Action::Send(ws(2)), &windows);
    assert_eq!(done, Done { focus: Some(1), ..Done::said("sent 2 to workspace 2") });
    assert_eq!((tiles(&m, 1), tiles(&m, 2)), (vec![1, 5], vec![2]));
    assert_eq!(m.workspaces().workspace_of(2), Some(ws(2)));
    assert_eq!(said(&mut m, Action::Send(ws(1)), &windows), "already on workspace 1");
    // A float sent to the DELL's workspace is centred there; one sent to a hidden
    // workspace is centred on the screen it is pinned to (flick-c67f4e), and one sent to an
    // unpinned hidden workspace keeps its frame.
    m.focus_window(3);
    assert_eq!(said(&mut m, Action::Send(ws(3)), &windows), "sent 3 to workspace 3");
    assert_eq!(m.pending, [(3, Rect { x: 1850.0, y: 400.0, w: 300.0, h: 200.0 })]);
    m.focus_window(4);
    run(&mut m, Action::Send(ws(2)), &windows);
    assert_eq!(m.pending[1], (4, Rect { x: 350.0, y: 300.0, w: 300.0, h: 200.0 }));
    assert_eq!(m.workspaces().workspace_of(4), Some(ws(2)));
    m.ws.switch(ws(2));
    m.focus_window(4);
    run(&mut m, Action::Send(ws(5)), &windows);
    assert_eq!((m.pending.len(), m.workspaces().workspace_of(4)), (2, Some(ws(5))));
    m.ws.switch(ws(1));
    // A tile winman no longer reports leaves the tree; the next sync puts it back.
    m.focus_window(5);
    let done = run(&mut m, Action::Send(ws(4)), &[]);
    assert_eq!((done.focus, tiles(&m, 1), tiles(&m, 4)), (Some(1), vec![1], vec![]));
}

#[test]
fn stack_and_tiles_switch_the_layout_and_again_flip_it() {
    let windows = [win(1), win(2)];
    let mut m = model(&windows);
    m.focus_window(1);
    let root = |m: &Model| (m.tree(ws(1)).root().layout, m.tree(ws(1)).root().orientation);
    assert_eq!(said(&mut m, Action::Layout(Layout::Accordion), &windows), "layout stack");
    assert_eq!(root(&m), (Layout::Accordion, Orientation::H));
    run(&mut m, Action::Layout(Layout::Accordion), &windows);
    assert_eq!(root(&m), (Layout::Accordion, Orientation::V));
    assert_eq!(said(&mut m, Action::Layout(Layout::Tiles), &windows), "layout tiles");
    assert_eq!(root(&m), (Layout::Tiles, Orientation::V));
}

#[test]
fn zoom_float_and_close_act_on_the_focused_window() {
    let windows = [win(1), win(2)];
    let mut m = model(&windows);
    m.focus_window(1);
    assert_eq!(said(&mut m, Action::Zoom, &windows), "zoomed 1");
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 1000, h: 800 });
    assert_eq!(said(&mut m, Action::Zoom, &windows), "unzoomed 1");
    assert_eq!(said(&mut m, Action::Float, &windows), "floated 1");
    assert_eq!((m.kind(1), tiles(&m, 1)), (Some(Kind::Float), vec![2]));
    // A float is no tile: zoom, stack and resize leave it.
    assert_eq!(said(&mut m, Action::Zoom, &windows), "not a tile, or nothing that way");
    assert_eq!(said(&mut m, Action::Layout(Layout::Tiles), &windows), "not a tile, or nothing that way");
    assert_eq!(said(&mut m, Action::Float, &windows), "tiled 1");
    assert_eq!((m.kind(1), tiles(&m, 1)), (Some(Kind::Tile), vec![2, 1]));
    // Unreported, it changes kind; the next sync lays it out.
    run(&mut m, Action::Float, &[]);
    run(&mut m, Action::Float, &[]);
    assert_eq!((m.kind(1), tiles(&m, 1)), (Some(Kind::Tile), vec![2]));
    assert_eq!(run(&mut m, Action::Close, &windows), Done { close: Some(1), ..Done::said("closed 1") });
}

#[test]
fn a_kind_set_by_hand_survives_a_reload() {
    let windows = [win(1), dialog(2), win(3)];
    let mut m = model(&windows);
    m.focus_window(1);
    run(&mut m, Action::Float, &windows);
    m.focus_window(2);
    run(&mut m, Action::Float, &windows);
    assert_eq!((m.kind(1), m.kind(2)), (Some(Kind::Float), Some(Kind::Tile)));
    let screens = m.workspaces().screens().to_vec();
    m.configure(Default::default(), Rules::default());
    m.update(World { windows: &windows, front: None, mouse_down: false, screens, regular: |_| true });
    assert_eq!((m.kind(1), m.kind(2), m.kind(3)), (Some(Kind::Float), Some(Kind::Tile), Some(Kind::Tile)));
    assert_eq!(tiles(&m, 1), [3, 2]);
    // A window that closes forgets it.
    m.remove(1);
    assert!(!m.by_hand.contains(&1));
}

/// `(1 over 2) | (3 over 4)`, with 1 focused.
fn two_by_two() -> (Model, [WinInfo; 4]) {
    let windows = [win(1), win(2), win(3), win(4)];
    let mut m = model(&windows);
    m.focus_window(2);
    run(&mut m, Action::Join(Dir::Left), &windows);
    m.focus_window(4);
    run(&mut m, Action::Join(Dir::Left), &windows);
    m.focus_window(1);
    (m, windows)
}

#[test]
fn resize_grows_and_shrinks_the_focused_tile_in_a_two_by_two() {
    let (mut m, windows) = two_by_two();
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 500, h: 400 });
    assert_eq!(said(&mut m, Action::Resize(Size::Wider), &windows), "resized 1");
    assert_eq!(said(&mut m, Action::Resize(Size::Taller), &windows), "resized 1");
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 550, h: 450 });
    assert_eq!(frame_of(&m, 2), Frame { x: 0, y: 450, w: 550, h: 350 });
    assert_eq!(frame_of(&m, 3), Frame { x: 550, y: 0, w: 450, h: 400 });
    for size in [Size::Narrower, Size::Narrower, Size::Shorter, Size::Shorter] {
        run(&mut m, Action::Resize(size), &windows);
    }
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 450, h: 350 });
    // Balance evens them out; reset flattens the tree.
    assert_eq!(said(&mut m, Action::Balance, &windows), "balanced workspace 1");
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 500, h: 400 });
    run(&mut m, Action::Reset, &windows);
    let root = m.tree(ws(1)).root();
    assert!(root.children.iter().all(|c| matches!(c, Child { weight: 1.0, node: Node::Window(_) })));
    assert_eq!(frame_of(&m, 1), Frame { x: 0, y: 0, w: 250, h: 800 });
    // In one row nothing splits vertically.
    assert_eq!(said(&mut m, Action::Resize(Size::Taller), &windows), "not a tile, or nothing that way");
}
