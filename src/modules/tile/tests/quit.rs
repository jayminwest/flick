//! Putting parked windows back at quit and when a reload turns tile off.

use super::*;

#[test]
fn put_back_waits_for_the_apps_before_forgetting_rows() {
    with_tile(vec![win(1, PARK_X)], |_, cx| {
        cx.store.parked_put(&[parked(1, 11.0), parked(9, 99.0)]).unwrap();
        HUNG.set(true);
        put_back(cx.store, &FAKE, Duration::ZERO);
        assert_eq!(calls(), ["place 1", "log an app did not answer; its windows go back at the next start"]);
        assert_eq!(stored(cx), [1, 9]);
        HUNG.set(false);
        put_back(cx.store, &FAKE, Duration::ZERO);
        // 9 is a window winman does not know: its row waits for the next start.
        assert_eq!(stored(cx), [9]);
        assert_eq!(x_of(1), Some(11.0));
        calls();
        set_windows(vec![]);
        put_back(cx.store, &FAKE, Duration::ZERO);
        assert!(calls().is_empty());
    });
}

#[test]
fn dropping_a_started_module_puts_windows_back_and_stops() {
    with_tile(vec![], |t, cx| {
        drop(std::mem::replace(t, Tile::new(FAKE)));
        assert!(calls().is_empty());
        t.on_event(Event::Started, cx);
        calls();
        drop(std::mem::replace(t, Tile::new(FAKE)));
        // An in-memory store has no file to reopen.
        assert_eq!(calls(), ["stop"]);
    });
    let path = std::env::temp_dir().join(format!("flick-tile-{}.db", std::process::id()));
    let store = Store::open(&path).unwrap();
    let mut ranker = crate::core::Ranker::new();
    let mut cx = Cx { query: "", store: &store, ranker: &mut ranker, hide: || {}, json: false, remote: false };
    let mut t = Tile::new(FAKE);
    t.on_event(Event::Started, &mut cx);
    calls();
    drop(t);
    assert_eq!(calls(), [format!("put_back flick-tile-{}.db", std::process::id()), "stop".into()]);
    drop(store);
    let _ = std::fs::remove_file(&path);
}
