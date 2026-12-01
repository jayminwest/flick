//! The launcher views (flick-afb8): Hyper+/ shows the keys as bound, Hyper+W every window
//! by workspace, and Enter on a window switches to its workspace and focuses it.

use super::*;

fn view(t: &mut Tile, cx: &mut Cx, name: &str) -> ListView {
    let mut v = t.open(name, cx).unwrap();
    t.refresh(&mut v, cx);
    v
}

fn rows(v: &ListView) -> Vec<(String, String, String)> {
    v.items.iter().map(|i| (i.id.to_string(), i.title.clone(), i.accessory.clone())).collect()
}

fn id(key: &str) -> ItemId {
    ItemId::new(ID, key)
}

#[test]
fn hotkeys_show_the_views_and_root_items_open_them() {
    with_tile(vec![], |t, cx| {
        let keys = t.hotkey("show-keys", cx).unwrap();
        assert!(keys.is(ID, "keys") && keys.escape_hides && !keys.record_use);
        assert_eq!(keys.title.as_deref(), Some("Tile Keys"));
        let windows = t.hotkey("show-windows", cx).unwrap();
        assert!(windows.is(ID, "windows") && windows.title.is_none());
        assert!(t.open("trees", cx).is_none());
        let roots = t.items(cx);
        let ids: Vec<&str> = roots.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["tile:keys", "tile:windows"]);
        for (root, name) in [("keys", "keys"), ("windows", "windows")] {
            let Outcome::Push(v) = t.activate(&id(root), cx) else { panic!("{root}") };
            assert!(v.is(ID, name));
        }
        assert!(calls().is_empty());
    });
}

#[test]
fn the_key_sheet_follows_the_bindings() {
    with_tile(vec![], |t, cx| {
        let v = view(t, cx, "keys");
        assert_eq!(
            rows(&v)[..2],
            [
                ("tile:key/focus-left".into(), "Focus the window that way".into(), "Hyper+H/J/K/L".into()),
                ("tile:key/ws-1".into(), "Go to workspace".into(), "Hyper+1-8".into()),
            ]
        );
        assert_eq!(rows(&v).last().unwrap().1, "Done");
        assert!(matches!(t.activate(&id("key/focus-left"), cx), Outcome::Stay(None)));
        t.configure(&table("[tile.keys]\nfocus-left = \"ctrl+KeyH\"\nshow-keys = \"\"")).unwrap();
        let v = view(t, cx, "keys");
        assert_eq!(rows(&v)[..2].iter().map(|r| r.2.as_str()).collect::<Vec<_>>(), ["⌃H", "Hyper+J/K/L"]);
        assert!(!v.items.iter().any(|i| i.title == "These keys"));
    });
}

#[test]
fn the_windows_view_needs_tile_running() {
    with_tile(vec![win(1, 0.0)], |t, cx| {
        TRUSTED.set(false);
        t.on_event(Event::Started, cx);
        let v = view(t, cx, "windows");
        assert!(v.items.is_empty());
        assert_eq!(v.empty, NOT_RUNNING);
        for key in ["ws:2", "win:1"] {
            assert!(matches!(t.activate(&id(key), cx), Outcome::Stay(Some(e)) if e == NOT_RUNNING));
        }
    });
}

/// Windows 1 and 2 (apps 41 and 42), 3 (a float of an app without a name or title) and 4
/// (no name, no bundle id), 5 (app 42 again); 1 sent to workspace 3.
fn with_four(f: impl FnOnce(&mut Tile, &mut Cx)) {
    let mut first = win(1, 0.0);
    first.focus.focused = true;
    let mut nameless = win(3, 600.0);
    nameless.app.pid = ACCESSORY;
    nameless.title = String::new();
    let mut loose = win(4, 700.0);
    (loose.app.pid, loose.app.bundle_id) = (ACCESSORY, None);
    let mut twin = win(5, 800.0);
    (twin.app.pid, twin.title) = (42, "Another".into());
    with_tile(vec![first, win(2, 300.0), nameless, loose, twin], |t, cx| {
        FRONT.set(Some(41));
        t.configure(&table("[tile]\nfloat = [\"com.example.w3\"]")).unwrap();
        t.on_event(Event::Started, cx);
        run(t, cx, &["send", "3"]).unwrap();
        calls();
        f(t, cx);
    });
}

#[test]
fn windows_group_by_workspace() {
    with_four(|t, cx| {
        let v = view(t, cx, "windows");
        let float = |key: &str| v.items.iter().find(|i| i.id == id(key)).unwrap().subtitle.clone();
        assert_eq!(float("win:3"), "Workspace 1 · Display 1 · float");
        assert_eq!(float("win:2"), "Workspace 1 · Display 1");
        assert_eq!(
            rows(&v),
            [
                ("tile:ws:1", "Workspace 1 · Display 1", "1 ●"),
                ("tile:win:5", "App 42 — Another", "1 ●"),
                ("tile:win:2", "App 42 — Window 2", "1 ●"),
                ("tile:win:3", "com.example.w3", "1 ●"),
                ("tile:win:4", "pid 66 — Window 4", "1 ●"),
                ("tile:ws:3", "Workspace 3", "3"),
                ("tile:win:1", "App 41 — Window 1", "3"),
            ]
            .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
        );
        assert_eq!(v.items[0].tone, crate::core::Tone::Ok);
        // Typing filters: "ws3" names workspace 3 and its windows.
        cx.query = "ws3";
        let v = view(t, cx, "windows");
        let ids: Vec<&str> = v.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["tile:ws:3", "tile:win:1"]);
    });
}

#[test]
fn enter_on_a_window_focuses_it_and_on_a_workspace_switches() {
    with_four(|t, cx| {
        // Enter on a window on a hidden workspace switches there and focuses it.
        assert!(matches!(t.activate(&id("win:1"), cx), Outcome::Hide));
        assert_eq!(t.model.workspaces().focused().number(), 3);
        assert_eq!(calls(), ["place 1", "hide 2,3,4,5", "focus 1"]);
        // On a workspace row: the switch; on a window tile does not have: nothing.
        assert!(matches!(t.activate(&id("ws:1"), cx), Outcome::Hide));
        assert_eq!(t.model.workspaces().focused().number(), 1);
        calls();
        assert!(matches!(t.activate(&id("win:99"), cx), Outcome::Hide));
        assert!(calls().is_empty());
        for bad in ["ws:9", "ws:x", "win:x", "nothing"] {
            assert!(matches!(t.activate(&id(bad), cx), Outcome::Stay(None)), "{bad}");
        }
    });
}

#[test]
fn a_failed_row_write_is_logged() {
    set_windows(vec![win(1, 0.0)]);
    TRUSTED.set(true);
    SCREENS.with(|s| *s.borrow_mut() = vec![screen(1, LAPTOP)]);
    test_cx("", |cx| {
        // No migration: parking fails.
        let mut t = Tile::new(FAKE);
        t.configure(&table("[tile.pins]\n\"com.example.w2\" = 2")).unwrap();
        t.on_event(Event::Started, cx);
        push(win(2, 0.0));
        changed(&mut t, cx);
        calls();
        for key in ["win:2", "ws:2"] {
            assert!(matches!(t.activate(&id(key), cx), Outcome::Hide));
            let log = calls();
            assert!(log[0].starts_with("log tile: no such table"), "{log:?}");
        }
    });
}
