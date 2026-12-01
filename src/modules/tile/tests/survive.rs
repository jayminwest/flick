//! Lock, sleep and display changes: the layout is the same afterwards (flick-6e88).

use super::*;

fn ws(n: usize) -> workspace::Ws {
    workspace::Ws::new(n).unwrap()
}

fn frames(ids: &[WinId]) -> Vec<Option<f64>> {
    ids.iter().map(|id| x_of(*id)).collect()
}

#[test]
fn windows_ax_loses_while_locked_come_back_to_their_places() {
    with_tile(vec![win(1, 0.0), win(2, 0.0), win(3, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        let before = frames(&[1, 2, 3]);
        assert!(!t.on_event(Event::Locked, cx));
        // AX reports every window destroyed; the window server still has them.
        let all = WINDOWS.with(RefCell::take);
        changed(t, cx);
        assert_eq!((ws_of(t, 1), ws_of(t, 3)), (Some(1), Some(1)));
        // Unlocked: AX has not reported them yet, they are still held.
        assert!(!t.on_event(Event::Unlocked, cx));
        assert_eq!(ws_of(t, 2), Some(1));
        calls();
        // They come back in another order: each goes back to its place.
        set_windows(vec![all[2].clone(), all[0].clone(), all[1].clone()]);
        changed(t, cx);
        assert_eq!(t.model.tree(ws(1)).windows(), [1, 2, 3]);
        assert_eq!(frames(&[1, 2, 3]), before);
        assert_eq!(calls(), ["drain"]);
    });
}

#[test]
fn a_minimized_tile_goes_back_where_it_was() {
    with_tile(vec![win(1, 0.0), win(2, 0.0), win(3, 0.0)], |t, cx| {
        FRONT.set(Some(43));
        WINDOWS.with(|w| w.borrow_mut()[2].focus.focused = true);
        t.on_event(Event::Started, cx);
        let before = frames(&[1, 2, 3]);
        WINDOWS.with(|w| w.borrow_mut()[1].minimized = true);
        changed(t, cx);
        assert_eq!(t.model.tree(ws(1)).windows(), [1, 3]);
        WINDOWS.with(|w| w.borrow_mut()[1].minimized = false);
        changed(t, cx);
        assert_eq!(t.model.tree(ws(1)).windows(), [1, 2, 3]);
        assert_eq!(frames(&[1, 2, 3]), before);
    });
}

#[test]
fn a_display_that_leaves_and_returns_takes_its_workspace_with_it() {
    let pins = "[tile]\nworkspaces = [{ screens = [\"built-in\"] }, {}, { screens = [\"secondary\"] }, \
                { screens = [\"secondary\"] }]\n[tile.pins]\n\"com.example.w2\" = 3\n\"com.example.w3\" = 4";
    with_tile(vec![win(1, 0.0), win(2, 1100.0), win(3, 1200.0)], |t, cx| {
        SCREENS.with(|s| s.borrow_mut().push(screen(2, DELL)));
        t.configure(&table(pins)).unwrap();
        t.on_event(Event::Started, cx);
        assert_eq!(frames(&[1, 2, 3]), [Some(0.0), Some(1000.0), Some(PARK_X)]);
        calls();
        // Unplugged: workspace 3 falls back to the laptop, hidden behind 1. Parked 3 goes
        // to the laptop's corner.
        SCREENS.with(|s| s.borrow_mut().truncate(1));
        assert!(!t.on_event(Event::DisplaysChanged, cx));
        assert_eq!(calls(), ["hide 2", "hide 3"]);
        assert_eq!(t.model.workspaces().home(ws(3)), Some(0));
        // Plugged back in: workspace 3 returns to it, as it was.
        SCREENS.with(|s| s.borrow_mut().push(screen(2, DELL)));
        t.on_event(Event::DisplaysChanged, cx);
        assert_eq!(calls(), ["place 2", "hide 3"]);
        assert_eq!(frames(&[1, 2, 3]), [Some(0.0), Some(1000.0), Some(PARK_X)]);
        assert_eq!(t.model.workspaces().shown_on(1), Some(ws(3)));
    });
}

#[test]
fn a_float_parked_while_its_display_was_unplugged_comes_back_on_its_screen_now() {
    let pins = "[tile]\nworkspaces = [{ screens = [\"built-in\"] }, {}, { screens = [\"secondary\"] }]\n\
                [tile.pins]\n\"com.example.w2\" = 3";
    let dialog = WinInfo { subrole: Some("AXDialog".into()), ..win(2, 1100.0) };
    with_tile(vec![win(1, 0.0), dialog], |t, cx| {
        SCREENS.with(|s| s.borrow_mut().push(screen(2, DELL)));
        t.configure(&table(pins)).unwrap();
        t.on_event(Event::Started, cx);
        assert_eq!(x_of(2), Some(1100.0));
        // Unplugged: workspace 3 goes behind 1 on the laptop, the float with it.
        SCREENS.with(|s| s.borrow_mut().truncate(1));
        t.on_event(Event::DisplaysChanged, cx);
        assert_eq!(x_of(2), Some(PARK_X));
        // Shown on the laptop: centred there, not at its old place on the DELL.
        run(t, cx, &["ws", "3"]).unwrap();
        let frame = WINDOWS.with(|w| w.borrow().iter().find(|w| w.id == 2).map(|w| w.frame));
        assert_eq!(frame, Some(Rect { x: 100.0, y: 100.0, w: 800.0, h: 600.0 }));
        // On a screen that holds it, a float comes back where it was.
        run(t, cx, &["ws", "1"]).unwrap();
        assert_eq!(x_of(2), Some(PARK_X));
        run(t, cx, &["ws", "3"]).unwrap();
        assert_eq!(x_of(2), Some(100.0));
    });
}

#[test]
fn a_tab_switch_during_the_unlock_grace_takes_over_at_once() {
    with_tile(vec![win(1, 0.0), win(2, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        t.on_event(Event::Locked, cx);
        t.on_event(Event::Unlocked, cx);
        // 2's app shows another tab within the grace: 3 takes 2's place, no hole, no third tile.
        WINDOWS.with(|w| w.borrow_mut()[1].id = 3);
        calls();
        changed(t, cx);
        assert_eq!(t.model.tree(ws(1)).windows(), [1, 3]);
        assert_eq!((ws_of(t, 2), ws_of(t, 3)), (None, Some(1)));
        assert_eq!(calls(), ["drain"], "nothing moves");
    });
}
