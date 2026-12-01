//! Item ids are written to the `usage` table; a changed id loses that item's history.

use super::legacy_view::Config;
use crate::core::{Item, ListView, test_cx};
use crate::modules::apps::App;
use crate::modules::quicklinks::Quicklink;
use crate::modules::with_apps;
use crate::root::root_items;

fn app(name: &str, path: &str) -> App {
    App { name: name.into(), path: path.into() }
}

fn ids(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.id.as_str()).collect()
}

#[test]
fn app_ids_are_the_bundle_path() {
    let apps = [
        app("Safari", "/Applications/Safari.app"),
        app("Adobe Photoshop 2025", "/Applications/Adobe Photoshop 2025/Adobe Photoshop 2025.app"),
        app("Finder", "/System/Library/CoreServices/Finder.app"),
    ];
    let items = root_items(&apps, &[]);
    assert_eq!(
        ids(&items[..3]),
        [
            "app:/Applications/Safari.app",
            "app:/Applications/Adobe Photoshop 2025/Adobe Photoshop 2025.app",
            "app:/System/Library/CoreServices/Finder.app",
        ]
    );
    assert_eq!(items[0].title, "Safari");
}

#[test]
fn window_ids_are_the_command_title() {
    let items = root_items(&[], &[]);
    let windows: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("window:")).collect();
    assert_eq!(
        windows,
        [
            "window:Left Half",
            "window:Right Half",
            "window:Top Half",
            "window:Bottom Half",
            "window:Top Left Quarter",
            "window:Top Right Quarter",
            "window:Bottom Left Quarter",
            "window:Bottom Right Quarter",
            "window:First Third",
            "window:Center Third",
            "window:Last Third",
            "window:First Two Thirds",
            "window:Last Two Thirds",
            "window:Maximize",
            "window:Almost Maximize",
            "window:Center",
            "window:Next Display",
            "window:Previous Display",
            "window:Display Left",
            "window:Display Right",
            "window:Display Above",
            "window:Display Below",
            "window:Minimize",
            "window:Hide",
        ]
    );
}

#[test]
fn quicklink_ids_are_the_name() {
    let links = [
        Quicklink {
            name: "Google".into(),
            url: "https://g.co/?q={query}".into(),
            keyword: None,
            app: None,
        },
        Quicklink {
            name: "My Repo".into(),
            url: "~/Projects".into(),
            keyword: Some("r".into()),
            app: None,
        },
    ];
    let items = root_items(&[], &links);
    let quick: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("quicklink:")).collect();
    assert_eq!(quick, ["quicklink:Google", "quicklink:My Repo"]);
    let defaults = root_items(&[], &Config::default().quicklinks);
    let quick: Vec<&str> =
        ids(&defaults).into_iter().filter(|id| id.starts_with("quicklink:")).collect();
    assert_eq!(
        quick,
        ["quicklink:Google", "quicklink:GitHub Search", "quicklink:YouTube", "quicklink:Projects"]
    );
}

#[test]
fn builtin_ids_are_the_title() {
    let items = root_items(&[], &[]);
    let builtins: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("builtin:")).collect();
    assert_eq!(
        builtins,
        [
            "builtin:Clipboard History",
            "builtin:Switch Windows",
            "builtin:Create Quicklink",
            "builtin:Snippets",
            "builtin:Open Flick Config",
            "builtin:Reload Flick Config",
            "builtin:Quit Flick",
        ]
    );
}

#[test]
fn root_items_are_apps_then_windows_then_quicklinks_then_builtins() {
    let apps = [app("Zed", "/Applications/Zed.app")];
    let links = [Quicklink {
        name: "Docs".into(),
        url: "https://docs.rs".into(),
        keyword: None,
        app: None,
    }];
    let items = root_items(&apps, &links);
    // Only these modules' items; a new module's root items are its own to pin.
    let known = ["app", "window", "quicklink", "builtin"];
    let prefixes: Vec<&str> =
        items.iter().filter_map(|i| i.id.split(':').next()).filter(|p| known.contains(p)).collect();
    // Apps: one per app plus "Quit Applications" (app:quit, flick-91a6).
    assert_eq!(prefixes.len(), 2 + 24 + 1 + 7);
    let mut runs = prefixes.clone();
    runs.dedup();
    assert_eq!(runs, known);
}

#[test]
fn capture_ids_are_fixed_keys() {
    let items = root_items(&[], &[]);
    let capture: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("capture:")).collect();
    let want = [
        "capture:area",
        "capture:window",
        "capture:screen",
        "capture:area-annotate",
        "capture:draw",
        "capture:cursor",
        "capture:recent",
    ];
    assert_eq!(capture, want);
    // `capture:clear` (Clear Drawing) shows only while shapes are on the screen.
    // Recent Captures rows are `capture:shot/<row id>`.
    let file = std::env::temp_dir().join(format!("flick-char-{}-shot.png", std::process::id()));
    std::fs::write(&file, b"png").unwrap();
    let mut registry = with_apps(&crate::config::Config::default(), vec![]).unwrap();
    let shots = test_cx("", |cx| {
        registry.migrate(cx.store).unwrap();
        cx.store
            .conn()
            .execute(
                "INSERT INTO capture_shots (id, path, kind, width, height, taken) VALUES (7, ?1, 'area', 1, 1, 0)",
                [file.display().to_string()],
            )
            .unwrap();
        let mut view = registry.open(&ListView::new("capture", "recent"), cx).unwrap();
        registry.refresh(&mut view, cx);
        view.items.into_iter().map(|i| i.id.to_string()).collect::<Vec<_>>()
    });
    std::fs::remove_file(file).unwrap();
    assert_eq!(shots, ["capture:shot/7"]);
}

#[test]
fn task_ids_are_fixed_keys() {
    // While no task runs; a running task swaps `task:start` for `task:stop` and `task:switch`.
    // Rows in `task/pick`, `task/list` and `task/today` are `task:run/<id>`, `task:new` and
    // `task:project/<name>`; those views do not record use.
    let items = root_items(&[], &[]);
    let task: Vec<&str> = ids(&items).into_iter().filter(|id| id.starts_with("task:")).collect();
    assert_eq!(task, ["task:start", "task:list", "task:today"]);
}

#[test]
fn feedback_ids_are_fixed_keys() {
    // `feedback:save` is the `fb <text>` row (the text rides in the arg); Recent Feedback rows
    // are `feedback:entry/<n>` and Resolved Feedback rows are `feedback:resolved/<n>`; neither
    // view records use.
    let items = root_items(&[], &[]);
    let feedback: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("feedback:")).collect();
    assert_eq!(feedback, ["feedback:new", "feedback:list", "feedback:resolved"]);
}

#[test]
fn activity_ids_are_fixed_keys() {
    // While recording is off and no agent grant is live; the titles change, the ids do not.
    // Rows in `activity/today` are `activity:row/<kind>/<name>` and do not record use.
    let items = root_items(&[], &[]);
    let activity: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("activity:")).collect();
    assert_eq!(activity, ["activity:record", "activity:today", "activity:remote"]);
}

#[test]
fn remote_ids_are_fixed_keys() {
    // While network access is off; turning it on changes the title, not the id.
    let items = root_items(&[], &[]);
    let remote: Vec<&str> =
        ids(&items).into_iter().filter(|id| id.starts_with("remote:")).collect();
    assert_eq!(remote, ["remote:network"]);
}

#[test]
fn help_ids_are_fixed_keys() {
    // Rows in `help/topics` are `help:topic/<slug>` and in `help/keys/<slug>`
    // `help:key/<slug>/<n>`; those views do not record use.
    let items = root_items(&[], &[]);
    let help: Vec<&str> = ids(&items).into_iter().filter(|id| id.starts_with("help:")).collect();
    assert_eq!(help, ["help:index"]);
}

#[test]
fn tile_ids_are_fixed_keys_and_the_window_id() {
    // Rows of `tile/windows` are `tile:ws:<n>` and `tile:win:<CGWindowID>`, rows of
    // `tile/keys` `tile:key/<action slug>`; those views do not record use (flick-afb8).
    let config = crate::config::parse("[tile]\nfloat = [\"com.example.x\"]\n").unwrap();
    let mut registry = with_apps(&config, vec![]).unwrap();
    let items = test_cx("", |cx| registry.items(cx));
    let tile: Vec<&str> = ids(&items).into_iter().filter(|id| id.starts_with("tile:")).collect();
    assert_eq!(tile, ["tile:keys", "tile:windows"]);
    assert_eq!(crate::modules::tile_win_id(4242).as_str(), "tile:win:4242");
}

#[test]
fn script_ids_are_the_name() {
    // The typed argument of `<keyword> <text>` rides in the arg, not the id.
    let text = "[[script.commands]]\nname = \"Ask KOTA\"\nkeyword = \"k\"\nshell = \"echo {query}\"\n\
                [[script.commands]]\nname = \"Lock\"\nshell = \"true\"\n";
    let mut registry = with_apps(&crate::config::parse(text).unwrap(), vec![]).unwrap();
    let script = |items: Vec<Item>| {
        items
            .into_iter()
            .map(|i| i.id.to_string())
            .filter(|id| id.starts_with("script:"))
            .collect::<Vec<_>>()
    };
    assert_eq!(script(test_cx("", |cx| registry.items(cx))), ["script:Ask KOTA", "script:Lock"]);
    assert_eq!(script(test_cx("k hi", |cx| registry.direct(cx))), ["script:Ask KOTA"]);
}

#[test]
fn sys_ids_are_fixed_keys() {
    // Hidden with no [[sys.machine]] (the default), so root search above is unchanged; with
    // machines it is `sys:fleet` (flick-9eb1). Rows in `sys/fleet` and `sys/machine` are
    // `sys:machine/<name>`, `sys:service/<machine>/<service>`, `sys:head`, `sys:fact/<n>`,
    // `sys:check/<service>` and `sys:agents`; those views do not record use.
    let sys = |items: Vec<Item>| {
        items
            .into_iter()
            .map(|i| i.id.to_string())
            .filter(|id| id.starts_with("sys:"))
            .collect::<Vec<_>>()
    };
    assert!(sys(root_items(&[], &[])).is_empty());
    let text = "[[sys.machine]]\nname = \"laptop\"\nvia = \"local\"\n";
    let mut registry = with_apps(&crate::config::parse(text).unwrap(), vec![]).unwrap();
    assert_eq!(sys(test_cx("", |cx| registry.items(cx))), ["sys:fleet"]);
}

#[test]
fn ext_ids_are_the_extension_and_its_key() {
    // `ext:<name>/<key>`, for root items and for rows of the extension's views (which
    // record use). The fixture answers each op with one item keyed by the op.
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ext-echo.sh");
    let text = format!("[[ext.extensions]]\nname = \"echo\"\nargv = [{fixture:?}, \"echo\"]\n");
    let mut registry = with_apps(&crate::config::parse(&text).unwrap(), vec![]).unwrap();
    let ext = |items: Vec<Item>| {
        items
            .into_iter()
            .map(|i| i.id.to_string())
            .filter(|id| id.starts_with("ext:"))
            .collect::<Vec<_>>()
    };
    let changed = crate::core::Event::ModuleChanged { module: "ext" };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let (root, view) = test_cx("", |cx| {
        registry.dispatch(crate::core::Event::LauncherOpened, cx);
        let mut view = registry.open(&ListView::new("ext", "echo/inbox"), cx).unwrap();
        let (mut root, mut rows) = (vec![], vec![]);
        while (root.is_empty() || rows.is_empty()) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
            registry.dispatch(changed, cx);
            root = ext(registry.items(cx));
            registry.refresh(&mut view, cx);
            rows = ext(std::mem::take(&mut view.items));
        }
        (root, rows)
    });
    assert_eq!(root, ["ext:echo/root"]);
    assert_eq!(view, ["ext:echo/open"]);
}
