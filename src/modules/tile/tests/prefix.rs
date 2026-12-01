//! The prefix (Hyper+;) and resize mode through the module: each key of the `AeroSpace`
//! trial's header comment does what it says (flick-c2ea).

use super::*;
use crate::core::layer::{self, Ask};

fn focused_first() -> Vec<WinInfo> {
    let mut first = win(1, 0.0);
    first.focus.focused = true;
    vec![first, win(2, 300.0)]
}

fn press(t: &mut Tile, cx: &mut Cx, key: &str) -> Vec<String> {
    assert!(t.hotkey(key, cx).is_none());
    calls()
}

#[test]
fn hyper_semicolon_arms_the_prefix() {
    with_tile(focused_first(), |t, cx| {
        FRONT.set(Some(41));
        // Not running: nothing arms.
        assert_eq!(press(t, cx, "prefix"), [format!("log {NOT_RUNNING}")]);
        assert!(layer::take().is_empty());
        t.on_event(Event::Started, cx);
        calls();
        let prefix = t.hotkeys().into_iter().find(|b| b.key == Ok("prefix".into())).unwrap();
        assert_eq!(prefix.spec, "cmd+ctrl+alt+shift+Semicolon");
        assert!(press(t, cx, "prefix").is_empty());
        assert_eq!(layer::take(), [Ask::Arm("tile-prefix".into())]);
        let names: Vec<&str> = t.layers().iter().map(|l| l.name).collect();
        assert_eq!(names, ["tile-prefix"]);
    });
}

#[test]
fn prefix_keys_swap_join_send_and_close() {
    with_tile(focused_first(), |t, cx| {
        FRONT.set(Some(41));
        t.on_event(Event::Started, cx);
        calls();
        // h/j/k/l swap: 1 trades places with 2.
        assert_eq!(press(t, cx, "swap-right"), ["place 1,2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(500.0), Some(0.0)));
        // shift+h/j/k/l joins: 1 over 2.
        assert_eq!(press(t, cx, "join-left"), ["place 1,2"]);
        assert_eq!(x_of(1), Some(0.0));
        assert_eq!(run(t, cx, &["join", "left"]).unwrap(), "not a tile, or nothing that way");
        // 1-8 sends the window away; focus stays on workspace 1, on 2.
        assert_eq!(press(t, cx, "send-3"), ["place 2", "hide 1", "focus 2"]);
        assert_eq!((ws_of(t, 1), x_of(1)), (Some(3), Some(PARK_X)));
        // x closes the focused window.
        assert_eq!(press(t, cx, "close"), ["close 2"]);
        assert_eq!(run(t, cx, &["send", "9"]).unwrap_err(), "tile: send: expected 1-8");
    });
}

#[test]
fn prefix_keys_stack_tile_zoom_float_balance_and_reset() {
    with_tile(focused_first(), |t, cx| {
        FRONT.set(Some(41));
        t.on_event(Event::Started, cx);
        calls();
        // s stacks: 1 on top, 2 under it, 30 px in from the left.
        assert_eq!(press(t, cx, "stack"), ["place 1,2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(0.0), Some(30.0)));
        assert_eq!(run(t, cx, &["tiles"]).unwrap(), "layout tiles");
        assert_eq!((x_of(1), x_of(2)), (Some(0.0), Some(500.0)));
        // z zooms within the workspace, z again gives the tile back.
        assert_eq!(run(t, cx, &["zoom"]).unwrap(), "zoomed 1");
        assert_eq!(WINDOWS.with(|w| w.borrow()[0].frame.w), 1000.0);
        assert_eq!(run(t, cx, &["zoom"]).unwrap(), "unzoomed 1");
        // f floats: 2 takes the whole screen, 1 stays where it was.
        calls();
        assert_eq!(press(t, cx, "float"), ["place 2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(0.0), Some(0.0)));
        assert_eq!(run(t, cx, &["float"]).unwrap(), "tiled 1");
        // = balances, backspace resets.
        assert_eq!(run(t, cx, &["balance"]).unwrap(), "balanced workspace 1");
        assert_eq!(run(t, cx, &["reset"]).unwrap(), "reset workspace 1");
        assert_eq!(t.model.tree(workspace::Ws::new(1).unwrap()).windows(), [2, 1]);
    });
}
