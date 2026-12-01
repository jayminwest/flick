//! `tile ls`: the trees, floats and loose windows, as text and JSON.

use serde_json::json;

use super::*;

#[test]
fn ls_shows_the_trees_floats_and_loose_windows() {
    let dialog = WinInfo { subrole: Some("AXDialog".into()), title: String::new(), ..win(9, 5.0) };
    let anonymous = WinInfo { app: AppInfo { pid: 77, bundle_id: None, hidden: false }, ..win(3, 0.0) };
    let popup = WinInfo { title_buttons: false, level: Some(3), ..win(8, 0.0) };
    let minimized = WinInfo { minimized: true, ..win(4, 0.0) };
    with_tile(vec![win(1, 0.0), dialog, win(2, 300.0), popup, minimized], |t, cx| {
        assert_eq!(run(t, cx, &["ls"]).unwrap_err(), NOT_RUNNING);
        t.on_event(Event::Started, cx);
        run(t, cx, &["ws", "2"]).unwrap();
        push(anonymous);
        changed(t, cx);
        assert_eq!(
            run(t, cx, &["ls"]).unwrap(),
            "1\n  tiles h\n         1  com.example.w1  5000,0 500x800 parked  Window 1\n\
             \x20        2  com.example.w2  5000,0 500x800 parked  Window 2\n\
             \x20 float      9  com.example.w9  5000,25 800x600 parked  \n\
             \x20 off      4  com.example.w4  0,25 800x600  Window 4\n\
             2* [Display 1]\n  tiles h\n         3  pid 77  0,0 1000x800  Window 3\n\
             -\n       8  com.example.w8  0,25 800x600  Window 8"
        );
        cx.json = true;
        let rows: serde_json::Value = serde_json::from_str(&run(t, cx, &["ls"]).unwrap()).unwrap();
        assert_eq!(
            rows[0],
            json!({
                "workspace": 1, "kind": "tile", "id": 1, "pid": 41, "app": "com.example.w1",
                "title": "Window 1", "frame": { "x": 5000.0, "y": 0.0, "w": 500.0, "h": 800.0 },
                "parked": true,
            })
        );
        assert_eq!((rows[1]["kind"].clone(), rows[3]["workspace"].clone()), (json!("float"), json!(null)));
        cx.json = false;
        // A window winman stopped reporting, and no windows at all.
        set_windows(vec![]);
        GONE.with(|g| g.borrow_mut().extend([3, 4, 8]));
        changed(t, cx);
        assert!(run(t, cx, &["ls"]).unwrap().contains("     1  (not reported)"));
        let mut empty = Tile::new(FAKE);
        empty.running = true;
        assert_eq!(empty.ls(false).unwrap(), "no windows");
    });
}

#[test]
fn nested_containers_are_listed_indented() {
    with_tile(vec![win(1, 0.0), win(2, 0.0), win(3, 0.0)], |t, cx| {
        t.on_event(Event::Started, cx);
        let one = workspace::Ws::new(1).unwrap();
        let mut tree = t.model.tree(one).clone();
        tree.join(3, tree::Orientation::H, false);
        tree.set_layout(1, tree::Layout::Accordion);
        let mut out = vec![];
        ls_container(&tree, &mut out);
        assert_eq!(out, ["  accordion h", "    1", "    tiles v", "      2", "      3"]);
    });
}

fn ls_container(tree: &tree::Tree, out: &mut Vec<String>) {
    crate::modules::tile::ls::container_for_test(tree.root(), out);
}
