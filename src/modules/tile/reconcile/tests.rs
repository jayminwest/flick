use super::*;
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

/// 1-2 on the laptop, 3-4 on the DELL.
fn screen_pins() -> [Vec<Match>; COUNT] {
    let mut pins: [Vec<Match>; COUNT] = Default::default();
    pins[0] = vec![Match::BuiltIn];
    pins[1] = vec![Match::BuiltIn];
    pins[2] = vec![Match::parse("DELL")];
    pins[3] = vec![Match::parse("DELL")];
    pins
}

/// `screen_pins`; Slack on 5.
fn model() -> Model {
    let rules = Rules::new(vec![("com.tinyspeck.slackmacgap".into(), ws(5))], vec![]);
    Model::new(screen_pins(), rules)
}

fn win(id: WinId, pid: i32) -> WinInfo {
    WinInfo {
        id,
        app: AppInfo { pid, bundle_id: Some(format!("com.example.p{pid}")), hidden: false },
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

fn focused(mut w: WinInfo) -> WinInfo {
    w.focus = Focus { focused: true, main: true };
    w
}

fn world(windows: &[WinInfo], front: Option<i32>) -> World<'_> {
    World { windows, front, mouse_down: false, screens: screens(), regular: |pid| pid != ACCESSORY }
}

/// The pid of an app without a Dock icon.
const ACCESSORY: i32 = 66;

#[test]
fn an_accessory_apps_window_without_a_close_button_is_a_popup() {
    let mut m = model();
    let panel = WinInfo { close_button: Button::Missing, ..win(1, ACCESSORY) };
    let regular = WinInfo { close_button: Button::Missing, ..win(2, 7) };
    let windows = [panel, regular];
    m.update(world(&windows, None));
    assert_eq!(m.kind(1), None);
    assert_eq!(tiles(&m, 1), [2]);
}

fn tiles(m: &Model, n: usize) -> Vec<WinId> {
    m.tree(ws(n)).windows()
}

fn ids(frames: &[(WinId, Rect)]) -> Vec<WinId> {
    frames.iter().map(|(w, _)| *w).collect()
}

#[test]
fn new_windows_tile_float_pin_or_are_left_alone() {
    let mut m = model();
    let dialog = WinInfo { subrole: Some("AXDialog".into()), ..win(2, 20) };
    let popup = WinInfo { title_buttons: false, level: Some(3), ..win(3, 30) };
    let slack = WinInfo {
        app: AppInfo { pid: 50, bundle_id: Some("com.tinyspeck.slackmacgap".into()), hidden: false },
        ..win(5, 50)
    };
    let small = WinInfo { fullscreen_button: Button::Disabled, ..win(6, 60) };
    let bare = WinInfo { fullscreen_button: Button::Missing, subrole: None, ..win(7, 70) };
    let windows = [win(1, 10), dialog, popup, slack, small, bare, win(8, 80)];
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1, 8]);
    assert_eq!((m.kind(1), m.kind(2), m.kind(3)), (Some(Kind::Tile), Some(Kind::Float), None));
    assert_eq!((m.kind(6), m.kind(7)), (Some(Kind::Float), Some(Kind::Float)));
    assert_eq!(m.workspaces().workspace_of(5), Some(ws(5)));
    assert_eq!(m.workspaces().workspace_of(3), None);
    // Laid out side by side on the laptop; Slack's workspace is not visible: parked.
    let moves = m.moves(&windows, &BTreeSet::new());
    assert_eq!(
        moves.place,
        [(1, Rect { w: 500.0, ..LAPTOP }), (8, Rect { x: 500.0, w: 500.0, ..LAPTOP })]
    );
    assert_eq!((moves.show, moves.hide), (vec![], vec![5]));
    // Nothing changed: nothing to do. A popup stays unmanaged.
    m.update(world(&windows, None));
    assert_eq!(m.moves(&windows, &BTreeSet::from([5])), Moves::default());
}

#[test]
fn new_windows_wait_for_the_mouse_button() {
    let mut m = model();
    let windows = [win(1, 10)];
    m.update(World { mouse_down: true, ..world(&windows, None) });
    assert_eq!(m.kind(1), None);
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1]);
}

#[test]
fn a_tile_leaves_its_tree_while_minimized_full_screen_or_hidden() {
    let mut m = model();
    let mut windows = vec![win(1, 10), win(2, 20)];
    m.update(world(&windows, None));
    windows[0].minimized = true;
    windows[1].app.hidden = true;
    m.update(world(&windows, None));
    assert!(tiles(&m, 1).is_empty());
    windows[0].minimized = false;
    windows[1].app.hidden = false;
    windows[1].fullscreen = true;
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1]);
    // Minimized and full-screen windows on a hidden workspace are not parked.
    m.switch(Go::To(ws(2)));
    windows[0].minimized = true;
    let moves = m.moves(&windows, &BTreeSet::new());
    assert!(moves.hide.is_empty(), "{moves:?}");
}

#[test]
fn an_apps_windows_go_back_to_their_places_when_it_is_unhidden() {
    let mut m = model();
    let mut windows = vec![win(1, 10), win(2, 20), win(3, 20), win(4, 40)];
    m.update(world(&windows, None));
    m.focus_window(4);
    windows[1].app.hidden = true;
    windows[2].app.hidden = true;
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1, 4]);
    windows[1].app.hidden = false;
    windows[2].app.hidden = false;
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1, 2, 3, 4]);
    // Full screen and back, and a window winman loses for a while.
    windows[0].fullscreen = true;
    m.update(world(&windows, None));
    m.update(world(&windows[1..], None));
    assert_eq!(tiles(&m, 1), [2, 3, 4]);
    windows[0].fullscreen = false;
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1, 2, 3, 4]);
}

#[test]
fn focus_follows_changes_macos_reports() {
    let mut m = model();
    let mut windows = vec![focused(win(1, 10)), win(2, 20), win(3, 30)];
    m.update(world(&windows, Some(10)));
    assert_eq!(m.focused(), Some(1));
    // tile focused 2; a sync that still reads 1 as focused does not undo it.
    m.focus_window(2);
    m.update(world(&windows, Some(10)));
    assert_eq!(m.focused(), Some(2));
    // macOS moves focus to 3: tile follows. Then to a window tile does not know.
    windows[2] = focused(win(3, 30));
    m.update(world(&windows, Some(30)));
    assert_eq!(m.focused(), Some(3));
    m.update(world(&windows, Some(99)));
    assert_eq!(m.focused(), Some(3));
    // A window on another visible workspace focuses that workspace; one on a hidden
    // workspace shows that workspace (cmd-Tab to it).
    m.switch(Go::To(ws(3)));
    windows.push(focused(win(4, 40)));
    m.update(world(&windows, Some(40)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(4), ws(3)));
    m.update(world(&windows, Some(10)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(1), ws(1)));
    m.switch(Go::To(ws(2)));
    assert_eq!(m.workspaces().screen_of(ws(1)), None);
    m.update(world(&windows, Some(30)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(3), ws(1)));
    assert_eq!(m.workspaces().shown_on(0), Some(ws(1)));
    m.focus_window(99);
}

#[test]
fn macos_picking_a_hidden_window_after_a_close_does_not_switch() {
    let mut m = model();
    let mut windows = vec![win(1, 10), win(2, 10)];
    m.update(world(&windows, None));
    m.switch(Go::To(ws(2)));
    windows.push(focused(win(3, 10)));
    m.update(world(&windows, Some(10)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(3), ws(2)));
    // 3 closes and its app focuses its window 1, on the hidden workspace 1: tile stays.
    windows.pop();
    windows[0] = focused(win(1, 10));
    assert_eq!(m.remove(3), None);
    m.update(world(&windows, Some(10)));
    assert_eq!((m.focused(), m.workspaces().focused()), (None, ws(2)));
    // A later change does switch (cmd-Tab or a click in the app's Window menu).
    windows[0] = win(1, 10);
    windows[1] = focused(win(2, 10));
    m.update(world(&windows, Some(10)));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(2), ws(1)));
}

#[test]
fn a_closing_focused_window_hands_focus_to_the_one_before() {
    let mut m = model();
    let windows = [win(1, 10), win(2, 20), win(3, 30)];
    m.update(world(&windows, None));
    m.focus_window(1);
    m.focus_window(3);
    m.focus_window(2);
    assert_eq!(m.remove(1), None);
    assert_eq!(m.remove(2), Some(3));
    assert_eq!(m.focused(), Some(3));
    // Only a float is left: it takes focus.
    let float = WinInfo { subrole: Some("AXDialog".into()), ..win(4, 40) };
    m.update(world(&[float], None));
    assert_eq!(m.remove(3), Some(4));
    assert_eq!(m.remove(4), None);
    assert_eq!(m.focused(), None);
}

#[test]
fn switches_go_to_a_number_next_prev_or_back() {
    let mut m = model();
    let windows = [win(1, 10)];
    m.update(world(&windows, None));
    assert_eq!(m.switch(Go::Back), None);
    assert_eq!(m.switch(Go::To(ws(1))), None);
    assert_eq!(m.switch(Go::Next), Some(Switched { focus: None }));
    assert_eq!(m.workspaces().focused(), ws(2));
    assert_eq!(m.switch(Go::Back), Some(Switched { focus: Some(1) }));
    assert_eq!(m.switch(Go::Prev), Some(Switched { focus: None }));
    assert_eq!(m.workspaces().focused(), ws(8));
    // 1 is parked, 8 has nothing to lay out.
    let moves = m.moves(&windows, &BTreeSet::new());
    assert_eq!((moves.hide, moves.place), (vec![1], vec![]));
    // Back on 1 it comes back and is placed even where it was.
    m.switch(Go::To(ws(1)));
    let moves = m.moves(&windows, &BTreeSet::from([1]));
    assert_eq!((moves.show, ids(&moves.place)), (vec![1], vec![1]));
    // Without screens nothing switches.
    let mut bare = model();
    assert_eq!(bare.switch(Go::Next), None);
}

#[test]
fn focus_moves_through_the_tree_and_across_screens() {
    let mut m = model();
    let windows = [win(1, 10), win(2, 20)];
    m.update(world(&windows, None));
    m.focus_window(1);
    assert_eq!(m.focus_dir(Dir::Right), Some(2));
    assert_eq!(m.focus_dir(Dir::Up), None);
    // The DELL's workspace 3 is empty: its screen takes focus.
    assert_eq!(m.focus_dir(Dir::Right), None);
    assert_eq!((m.workspaces().focused(), m.focused()), (ws(3), None));
    assert_eq!(m.focus_dir(Dir::Left), Some(2));
    assert_eq!(m.workspaces().focused(), ws(1));
}

#[test]
fn a_window_moves_to_the_display_that_way_and_keeps_focus() {
    let mut m = model();
    let float = WinInfo { subrole: Some("AXDialog".into()), ..win(2, 20) };
    let big = WinInfo { frame: Rect { x: 0.0, y: 0.0, w: 3000.0, h: 500.0 }, ..float.clone() };
    let windows = [win(1, 10), big];
    assert_eq!(m.move_display(Dir::Right, &windows), None, "no focus");
    m.update(world(&windows, None));
    m.focus_window(1);
    assert_eq!(m.move_display(Dir::Up, &windows), None, "no display that way");
    assert_eq!(m.move_display(Dir::Right, &windows), Some(1));
    assert_eq!((tiles(&m, 1), tiles(&m, 3)), (vec![], vec![1]));
    assert_eq!((m.focused(), m.workspaces().focused()), (Some(1), ws(3)));
    // A float keeps its size (no bigger than the screen), centred.
    m.focus_dir(Dir::Left);
    m.focus_window(2);
    assert_eq!(m.move_display(Dir::Right, &windows), Some(2));
    let moves = m.moves(&windows, &BTreeSet::new());
    assert_eq!(moves.place[0], (2, Rect { x: 1000.0, y: 250.0, w: 2000.0, h: 500.0 }));
    // A window winman does not report moves, nothing to place.
    m.focus_window(1);
    assert_eq!(m.move_display(Dir::Left, &[]), Some(1));
    assert!(tiles(&m, 1).is_empty());
}

#[test]
fn gather_brings_every_window_to_the_focused_workspace() {
    let mut m = model();
    let windows = [win(1, 10), win(2, 20)];
    m.update(world(&windows, None));
    m.switch(Go::To(ws(2)));
    m.update(world(&[win(1, 10), win(2, 20), win(3, 30)], None));
    assert_eq!(m.gather(&windows), 2);
    assert_eq!(tiles(&m, 2), [3, 1, 2]);
    assert_eq!(m.gather(&windows), 0);
}

#[test]
fn a_window_that_refuses_its_frame_is_not_asked_again() {
    let mut m = model();
    let mut windows = vec![win(1, 10)];
    m.update(world(&windows, None));
    let moves = m.moves(&windows, &BTreeSet::new());
    assert_eq!(moves.place, [(1, LAPTOP)]);
    // It keeps a minimum width: asked once more after it moved, then left alone.
    windows[0].frame = Rect { w: 1200.0, ..LAPTOP };
    assert_eq!(ids(&m.moves(&windows, &BTreeSet::new()).place), [1]);
    assert!(m.moves(&windows, &BTreeSet::new()).place.is_empty());
    // The user drags it: it goes back.
    windows[0].frame.x = 40.0;
    assert_eq!(ids(&m.moves(&windows, &BTreeSet::new()).place), [1]);
    windows[0].frame = LAPTOP;
    m.moves(&windows, &BTreeSet::new());
    assert!(m.moves(&windows, &BTreeSet::new()).place.is_empty());
}

#[test]
fn stacked_screens_lose_the_bottom_pixel() {
    let mut m = model();
    let windows = [win(1, 10)];
    let upper = Rect { y: -800.0, ..LAPTOP };
    let stacked = vec![
        Screen { id: 1, name: "Built-in".into(), built_in: true, area: LAPTOP },
        Screen { id: 2, name: "DELL".into(), built_in: false, area: upper },
    ];
    m.update(World { screens: stacked, ..world(&windows, None) });
    assert_eq!(m.moves(&windows, &BTreeSet::new()).place, [(1, Rect { h: 799.0, ..LAPTOP })]);
    assert!(!super::stacked(&screens()));
}

#[test]
fn new_pins_take_effect_on_reload() {
    let mut m = model();
    m.update(world(&[], None));
    let mut pins: [Vec<Match>; COUNT] = Default::default();
    pins[4] = vec![Match::parse("DELL")];
    m.configure(pins, Rules::default());
    assert_eq!(m.workspaces().home(ws(5)), Some(1));
    m.switch(Go::To(ws(5)));
    assert_eq!(m.workspaces().shown_on(1), Some(ws(5)));
}

#[test]
fn a_popup_joins_once_it_passes_the_rules() {
    let mut m = model();
    let mut windows = vec![WinInfo { title_buttons: false, level: Some(3), ..win(1, 10) }];
    m.update(world(&windows, None));
    assert_eq!(m.kind(1), None);
    // It gets its buttons: now a window, it tiles.
    windows[0] = win(1, 10);
    m.update(world(&windows, None));
    assert_eq!((m.kind(1), tiles(&m, 1)), (Some(Kind::Tile), vec![1]));
}

#[test]
fn a_native_tab_takes_the_place_of_the_window_it_replaces() {
    let mut m = model();
    let mut windows = vec![win(1, 10), focused(win(2, 20)), win(3, 30)];
    m.update(world(&windows, Some(20)));
    for (id, r) in m.moves(&windows, &BTreeSet::new()).place {
        windows.iter_mut().filter(|w| w.id == id).for_each(|w| w.frame = r);
    }
    m.moves(&windows, &BTreeSet::new());
    // App 20 switches tabs: 2 leaves the snapshot, 4 arrives where 2 was.
    windows[1] = WinInfo { id: 4, ..windows[1].clone() };
    assert!(m.take_over_tabs(&[2], &[&windows[1]], |_| true).is_empty());
    assert_eq!((tiles(&m, 1), m.focused()), (vec![1, 4, 3], Some(4)));
    assert_eq!((m.kind(2), m.kind(4), m.workspaces().workspace_of(4)), (None, Some(Kind::Tile), Some(ws(1))));
    m.update(world(&windows, Some(20)));
    assert_eq!(m.focused(), Some(4));
    assert_eq!(m.moves(&windows, &BTreeSet::new()), Moves::default(), "already in place");
    // A float moved to another display and waiting to be placed keeps its move.
    let dialog = WinInfo { subrole: Some("AXDialog".into()), ..win(5, 50) };
    m.update(world(std::slice::from_ref(&dialog), None));
    m.focus_window(5);
    m.move_display(Dir::Right, std::slice::from_ref(&dialog));
    let tab = WinInfo { id: 6, ..dialog };
    m.take_over_tabs(&[5], &[&tab], |_| true);
    assert_eq!(ids(&m.moves(&[tab], &BTreeSet::new()).place), [6]);
    // A kind set by hand follows the tab.
    m.by_hand.insert(6);
    let again = win(7, 50);
    m.take_over_tabs(&[6], &[&again], |_| true);
    assert_eq!(m.by_hand.iter().copied().collect::<Vec<_>>(), [7]);
}

#[test]
fn only_one_window_out_and_one_in_of_the_same_app_is_a_tab_switch() {
    let mut m = model();
    let windows = [win(1, 10), win(2, 10), win(3, 30), win(4, 30), win(5, 50)];
    m.update(world(&windows, None));
    let popup = WinInfo { title_buttons: false, level: Some(3), ..win(6, 30) };
    let (a, b, c) = (win(7, 10), win(8, 50), win(9, 50));
    // App 10 loses two windows, app 30 brings only a popup, app 50 brings two, 99 is unknown.
    let gone = [1, 2, 3, 5, 99];
    assert_eq!(m.take_over_tabs(&gone, &[&a, &popup, &b, &c], |_| true), gone);
    // A window tile already manages (back in the snapshot) takes over nothing.
    assert_eq!(m.take_over_tabs(&[3], &[&windows[3]], |_| true), [3]);
    assert_eq!(tiles(&m, 1), [1, 2, 3, 4, 5]);
}

#[test]
fn a_reload_rechecks_every_windows_kind() {
    let mut m = model();
    let dialog = WinInfo { subrole: Some("AXDialog".into()), ..win(3, 30) };
    let windows = [win(1, 10), win(2, 20), dialog];
    m.update(world(&windows, None));
    assert_eq!(tiles(&m, 1), [1, 2]);
    let float = |bundles: &[&str]| Rules::new(vec![], bundles.iter().map(|b| (*b).to_string()).collect());
    // App 20 floats now: its window leaves the tree. The dialog stays a float.
    m.configure(Default::default(), float(&["com.example.p20"]));
    m.update(world(&windows, None));
    assert_eq!((tiles(&m, 1), m.kind(2), m.kind(3)), (vec![1], Some(Kind::Float), Some(Kind::Float)));
    // Only at a reload: a window that turns into a popup later keeps its kind.
    let popup = [WinInfo { title_buttons: false, level: Some(3), ..win(1, 10) }];
    m.update(world(&popup, None));
    m.configure(Default::default(), float(&[]));
    m.update(world(&[popup[0].clone(), win(2, 20)], None));
    assert_eq!((m.kind(1), m.kind(2)), (Some(Kind::Tile), Some(Kind::Tile)));
    assert_eq!(tiles(&m, 1), [1, 2]);
}

#[test]
fn a_reload_moves_the_windows_of_an_app_whose_pin_changed() {
    let mut m = model();
    let dialog = |id, pid| WinInfo { subrole: Some("AXDialog".into()), ..win(id, pid) };
    let windows = [win(1, 10), win(2, 20), win(3, 20), dialog(4, 30), dialog(5, 40)];
    m.update(world(&windows, None));
    let pins = |p: &[(&str, usize)]| Rules::new(p.iter().map(|(b, n)| ((*b).to_string(), ws(*n))).collect(), vec![]);
    // App 20 now opens on 3 (the DELL), app 30 on 2 (hidden), app 40 on 3: the float sent to
    // a hidden workspace keeps its frame, the one sent to the DELL is centred there.
    let p = [("com.example.p20", 3), ("com.example.p30", 2), ("com.example.p40", 3)];
    m.configure(screen_pins(), pins(&p));
    m.update(world(&windows, None));
    assert_eq!((tiles(&m, 1), tiles(&m, 3)), (vec![1], vec![2, 3]));
    assert_eq!(m.workspaces().workspace_of(4), Some(ws(2)));
    let moves = m.moves(&windows, &BTreeSet::new());
    assert_eq!(moves.hide, [4]);
    let floats: Vec<_> = moves.place.iter().filter(|(w, _)| *w > 3).collect();
    assert_eq!(floats, [&(5, Rect { x: 1850.0, y: 400.0, w: 300.0, h: 200.0 })]);
    // Unchanged pins move nothing: 2 moved by hand stays. A pin that goes away moves nothing.
    m.focus_window(2);
    m.move_display(Dir::Left, &windows);
    m.configure(screen_pins(), pins(&[("com.example.p20", 3)]));
    m.update(world(&windows, None));
    assert_eq!((tiles(&m, 1), tiles(&m, 3)), (vec![1, 2], vec![3]));
    assert_eq!(m.workspaces().workspace_of(4), Some(ws(2)));
    // Two reloads before a sync: the pin that holds at the sync wins; one undone moves nothing.
    m.configure(screen_pins(), pins(&[("com.example.p10", 4), ("com.example.p20", 1)]));
    m.configure(screen_pins(), pins(&[("com.example.p10", 4), ("com.example.p20", 3)]));
    m.update(world(&windows, None));
    assert_eq!((tiles(&m, 1), tiles(&m, 4)), (vec![2], vec![1]));
}
