//! Mouse drags through winman's changes (flick-8bbb).

use super::*;

fn frame_of(id: WinId) -> Option<Rect> {
    WINDOWS.with(|w| w.borrow().iter().find(|w| w.id == id).map(|w| w.frame))
}

fn set_frame(id: WinId, f: Rect) {
    moved(&[(id, f)]);
}

/// Window `id` (of app `40 + id`) is the one macOS has focused.
fn focus(id: WinId) {
    FRONT.set(Some(40 + id as i32));
    WINDOWS.with(|w| w.borrow_mut().iter_mut().for_each(|w| w.focus.focused = w.id == id));
}

fn drain_next(changes: Vec<Change>) {
    CHANGES.with(|c| *c.borrow_mut() = changes);
}

#[test]
fn a_dropped_tile_swaps_and_a_resized_one_moves_its_neighbour() {
    with_tile(vec![win(1, 0.0), win(2, 300.0)], |t, cx| {
        focus(1);
        t.on_event(Event::Started, cx);
        calls();
        // 1 dragged over 2: left where the mouse puts it until the button goes up.
        set_frame(1, Rect { x: 600.0, ..LAPTOP });
        drain_next(vec![Change::Moved { id: 1, drag: true }]);
        changed(t, cx);
        assert_eq!(calls(), ["drain"]);
        drain_next(vec![Change::MouseUp]);
        CURSOR.set(Some((700.0, 300.0)));
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 1,2"]);
        assert_eq!((x_of(1), x_of(2)), (Some(500.0), Some(0.0)));
        // 2's right edge dragged 100 px out: 1 gives the room at once, and keeps it after.
        focus(2);
        changed(t, cx);
        set_frame(2, Rect { w: 600.0, ..LAPTOP });
        drain_next(vec![Change::Resized { id: 2, drag: true }]);
        changed(t, cx);
        assert_eq!(frame_of(1), Some(Rect { x: 600.0, w: 400.0, ..LAPTOP }));
        drain_next(vec![Change::MouseUp]);
        calls();
        changed(t, cx);
        assert_eq!(calls(), ["drain", "place 2"]);
        assert_eq!(frame_of(2), Some(Rect { w: 600.0, ..LAPTOP }));
    });
}
