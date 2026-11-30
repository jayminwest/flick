//! Installed application index, and the module that lists, opens, reveals and quits apps.

mod actions;
mod leftovers;
mod running;
mod uninstall;
mod wire;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::core::{Action, Cx, Event, Icon, Item, ItemId, ListView, Module, Outcome, unknown_verb};
use crate::platform::{app, events, files, workspace};

#[derive(Clone)]
pub struct App {
    pub name: String,
    pub path: PathBuf,
}

const ROOTS: [&str; 4] = [
    "/Applications",
    "/System/Applications",
    "/System/Applications/Utilities",
    "/Applications/Utilities",
];

/// `command` verbs that take an app name.
const NAME_VERBS: [&str; 4] = ["open", "reveal", "quit", "force-quit"];

/// How uninstall removes a path. Tests get one that refuses, so no test can reach the Trash.
const TRASH: fn(&Path) -> Result<PathBuf, String> =
    if cfg!(test) { |_| Err("tests never use the Trash".into()) } else { files::trash };

/// Called on the uninstall sizing thread when the sizes are in: the review view is stale.
/// Tests read the sizes themselves and post nothing to the main queue.
const SIZED: fn() =
    if cfg!(test) { || {} } else { || events::post(Event::ModuleChanged { module: "app" }) };

/// Scan the standard app folders, one level into subfolders (e.g. "/Applications/Adobe Photoshop/").
pub fn scan() -> Vec<App> {
    let mut apps = Vec::new();
    let home_apps = dirs::home_dir().map(|h| h.join("Applications"));
    let roots = ROOTS.iter().map(PathBuf::from).chain(home_apps);
    for root in roots {
        scan_dir(&root, 1, &mut apps);
    }
    apps.push(App {
        name: "Finder".into(),
        path: "/System/Library/CoreServices/Finder.app".into(),
    });
    apps.sort_by(|a, b| a.path.cmp(&b.path));
    apps.dedup_by(|a, b| a.name == b.name);
    apps
}

fn scan_dir(dir: &Path, depth: u32, out: &mut Vec<App>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "app") {
            if let Some(name) = path.file_stem().and_then(|s| s.to_str()) {
                out.push(App { name: name.to_string(), path });
            }
        } else if depth > 0 && entry.file_type().is_ok_and(|t| t.is_dir()) {
            scan_dir(&path, depth - 1, out);
        }
    }
}

/// Module `app`: one root item per installed app; ids are `app:<bundle path>`. Root item
/// `app:quit` opens the Quit Applications view (`running`).
#[expect(clippy::struct_field_names, reason = "`apps` is the index; renaming it churns every use")]
pub struct Apps {
    apps: Vec<App>,
    /// Flick's own bundle, which offers no Quit or Uninstall.
    own: Option<PathBuf>,
    /// The user's home, whose `~/Library` holds the leftovers an uninstall finds.
    home: PathBuf,
    /// The uninstall waiting for its confirmation; its paths are exactly what was shown.
    pending: Option<uninstall::Plan>,
    /// Bundles of the running apps (`workspace::running_bundles`), for the action menu. Read
    /// on the first menu after an app launched or quit or the launcher opened, never per
    /// render; `None` until then.
    running: Option<HashSet<PathBuf>>,
    /// How an app is opened and how a job is put on the main queue (`wire`).
    sys: wire::Sys,
}

impl Apps {
    pub fn new(apps: Vec<App>) -> Apps {
        Self::with_sys(apps, wire::REAL)
    }

    /// The module with `sys` in place of the real system calls (tests).
    fn with_sys(apps: Vec<App>, sys: wire::Sys) -> Apps {
        let home = dirs::home_dir().unwrap_or_default();
        Apps { apps, own: app::own_bundle(), home, pending: None, running: None, sys }
    }

    /// Open the app bundle at `path`. The launcher is already hidden by the caller, and the
    /// launch starts on the next main-queue turn, so `NSWorkspace` (asynchronous) never runs
    /// in this one: a downloaded app's Gatekeeper prompt waits for the user with no panel
    /// above it and Flick's main thread free.
    fn launch(&self, path: &Path) {
        let (sys, path) = (self.sys, path.to_path_buf());
        (sys.later)(Box::new(move || (sys.open)(&path)));
    }

    /// The indexed app named `name`, any case.
    fn named(&self, name: &str) -> Result<&App, String> {
        let app = self.apps.iter().find(|a| a.name.eq_ignore_ascii_case(name));
        app.ok_or_else(|| format!("app: no app named \"{name}\""))
    }
}

impl Module for Apps {
    fn id(&self) -> &'static str {
        "app"
    }

    fn items(&mut self, _cx: &mut Cx) -> Vec<Item> {
        self.apps
            .iter()
            .map(|a| Item {
                accessory: "Application".into(),
                ..Item::new(
                    ItemId::new("app", a.path.display()),
                    a.name.clone(),
                    "Open Application",
                    Icon::File(a.path.clone()),
                )
            })
            // An index that is not scanned yet (`Started` fills it) has no root items at all.
            .chain((!self.apps.is_empty()).then(running::root_item))
            .collect()
    }

    fn open(&mut self, view: &str, _cx: &mut Cx) -> Option<ListView> {
        match view {
            running::VIEW => Some(running::view()),
            uninstall::VIEW => Some(uninstall::view()),
            _ => None,
        }
    }

    fn refresh(&mut self, view: &mut ListView, cx: &mut Cx) {
        if view.name == running::VIEW {
            self.running = None;
            running::refresh(view, &running::running(self.own.as_deref()), cx);
        } else if view.name == uninstall::VIEW {
            self.refresh_uninstall(view);
        }
    }

    /// `app:<path>` opens the app; with arg `quit` (the running view) asks it to quit; with
    /// arg `uninstall` (the uninstall review view) asks to confirm the pending uninstall.
    fn activate(&mut self, id: &ItemId, cx: &mut Cx) -> Outcome {
        if id.key() == running::ROOT_KEY {
            return Outcome::Push(running::view());
        }
        match id.arg() {
            Some(running::QUIT_ARG) => {
                Outcome::Stay(Some(self.quit(Path::new(id.key()), false).unwrap_or_else(|e| e)))
            }
            Some(uninstall::ARG) => self.confirm_pending(),
            _ => {
                cx.hide();
                self.launch(Path::new(id.key()));
                Outcome::Hide
            }
        }
    }

    /// The uninstall review rows (leftover folders among them) have no actions.
    fn actions(&mut self, id: &ItemId, _cx: &mut Cx) -> Vec<Action> {
        if id.arg() == Some(uninstall::ARG) {
            return vec![];
        }
        self.menu(Path::new(id.key()))
    }

    fn act(&mut self, id: &ItemId, key: &str, cx: &mut Cx) -> Outcome {
        self.run_action(Path::new(id.key()), key, cx)
    }

    fn confirmed(&mut self, token: &str, _cx: &mut Cx) -> Outcome {
        self.confirm_uninstall(token, TRASH)
    }

    /// Rescans on `LauncherOpened` and `Wake`, so new apps show up, and on `Started` when it
    /// has no index yet (a config reload enabled it). Root search re-ranks on every
    /// keystroke. `AppActivated` and `AppTerminated` make the running view stale: an app
    /// launched or quit. `ModuleChanged` for `app` is the uninstall sizing thread: the review
    /// view is stale.
    fn on_event(&mut self, event: Event, _cx: &mut Cx) -> bool {
        if event == (Event::ModuleChanged { module: "app" }) {
            return true;
        }
        if let Event::AppActivated { .. } | Event::AppTerminated { .. } = event {
            self.running = None;
            return true;
        }
        if let Event::LauncherOpened | Event::Wake = event {
            self.running = None;
        }
        let rescan = match event {
            Event::LauncherOpened | Event::Wake => true,
            Event::Started => self.apps.is_empty(),
            _ => false,
        };
        if rescan {
            self.apps = scan();
        }
        false
    }

    fn verbs(&self) -> &'static str {
        "app list | app open|quit|force-quit|reveal <name> | app running | app uninstall <name> --dry-run|--yes"
    }

    /// `list`: `<name>\t<path>` per app. `open|quit|force-quit|reveal <name>`: act on the app
    /// with that name, any case; `quit` prints the status, e.g. "Asked Safari to quit".
    /// `running`: `<pid>\t<name>\t<path>` per running app. `uninstall <name> --dry-run|--yes`:
    /// see `uninstall_command`.
    fn command(&mut self, args: &[String], _cx: &mut Cx) -> Result<String, String> {
        match args {
            [verb] if verb == "list" => Ok(self
                .apps
                .iter()
                .map(|a| format!("{}\t{}", a.name, a.path.display()))
                .collect::<Vec<_>>()
                .join("\n")),
            [verb] if verb == "running" => Ok(running::lines(&running::running(self.own.as_deref()))),
            [verb, rest @ ..] if verb == "uninstall" => self.uninstall_command(rest, TRASH),
            [verb, name @ ..] if !name.is_empty() && NAME_VERBS.contains(&verb.as_str()) => {
                let path = self.named(&name.join(" "))?.path.clone();
                match verb.as_str() {
                    "open" => self.launch(&path),
                    "reveal" => workspace::reveal(&path),
                    quit => {
                        let force = quit == "force-quit";
                        return self.quit(&path, force).map_err(|e| format!("app: {e}"));
                    }
                }
                Ok(String::new())
            }
            _ => Err(unknown_verb("app", args)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::core::test_cx;

    thread_local! {
        /// What the stub `Sys` was asked to do, in order.
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        /// Jobs the stub `later` queued, for `run_later`.
        static LATER: RefCell<Vec<Box<dyn FnOnce() + Send>>> = const { RefCell::new(Vec::new()) };
    }

    fn call(step: String) {
        CALLS.with(|c| c.borrow_mut().push(step));
    }

    fn calls() -> Vec<String> {
        CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
    }

    /// Run the jobs the stub `later` queued, as the main queue would after the current call.
    fn run_later() {
        for job in LATER.with(|l| std::mem::take(&mut *l.borrow_mut())) {
            job();
        }
    }

    /// The real calls, recorded: no test opens an app.
    static STUB: wire::Sys = wire::Sys {
        open: |path| call(format!("open {}", path.display())),
        later: |job| LATER.with(|l| l.borrow_mut().push(job)),
    };

    /// A module with the stub system calls and the one app `Safari`.
    fn stubbed() -> Apps {
        let safari = App { name: "Safari".into(), path: "/A/Safari.app".into() };
        Apps::with_sys(vec![safari], STUB)
    }

    #[test]
    fn opening_an_app_hides_the_launcher_and_launches_on_the_next_turn() {
        let mut apps = stubbed();
        test_cx("", |cx| {
            cx.hide = || call("hide".into());
            let id = ItemId::new("app", "/A/Safari.app");
            assert!(matches!(apps.activate(&id, cx), Outcome::Hide));
            // Hidden first, and nothing launched in this turn: the launch waits for the next
            // main-queue turn, so `NSWorkspace` never runs (and never blocks) in the turn
            // that hides the panel.
            assert_eq!(calls(), ["hide"]);
            run_later();
            assert_eq!(calls(), ["open /A/Safari.app"]);
        });
    }

    #[test]
    fn the_open_action_hides_the_launcher_and_launches_on_the_next_turn() {
        let mut apps = stubbed();
        test_cx("", |cx| {
            cx.hide = || call("hide".into());
            let id = ItemId::new("app", "/A/Safari.app");
            assert!(matches!(apps.act(&id, "open", cx), Outcome::Hide));
            assert_eq!(calls(), ["hide"]);
            run_later();
            assert_eq!(calls(), ["open /A/Safari.app"]);
        });
    }

    #[test]
    fn the_open_verb_launches_on_the_next_turn() {
        let mut apps = stubbed();
        test_cx("", |cx| {
            assert!(apps.command(&["open".into(), "Safari".into()], cx).unwrap().is_empty());
            assert!(calls().is_empty(), "the verb only asks for the launch");
            run_later();
            assert_eq!(calls(), ["open /A/Safari.app"]);
        });
    }

    #[test]
    fn commands_list_apps_and_reject_unknown_ones() {
        let mut apps = Apps::new(vec![App { name: "Safari".into(), path: "/A/Safari.app".into() }]);
        test_cx("", |cx| {
            assert_eq!(apps.command(&["list".into()], cx).unwrap(), "Safari\t/A/Safari.app");
            let err = apps.command(&["open".into(), "No".into(), "Such".into()], cx).unwrap_err();
            assert_eq!(err, "app: no app named \"No Such\"");
            assert_eq!(
                apps.command(&["open".into()], cx).unwrap_err(),
                "app: unknown command \"open\""
            );
        });
    }

    #[test]
    fn started_scans_only_an_empty_index() {
        let safari = App { name: "Safari".into(), path: "/A/Safari.app".into() };
        let names = |a: &Apps| a.apps.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        let mut kept = Apps::new(vec![safari]);
        let mut fresh = Apps::new(vec![]);
        test_cx("", |cx| {
            assert!(!kept.on_event(Event::Started, cx));
            assert!(!fresh.on_event(Event::Started, cx));
        });
        assert_eq!(names(&kept), ["Safari"]);
        // A scan always finds Finder.
        assert!(names(&fresh).contains(&"Finder".to_string()));
    }

    #[test]
    fn wake_rescans_and_other_events_do_not() {
        let gone = App { name: "Gone".into(), path: "/nowhere/Gone.app".into() };
        let mut apps = Apps::new(vec![gone]);
        let has_gone = |a: &Apps| a.apps.iter().any(|a| a.name == "Gone");
        test_cx("", |cx| {
            for event in [Event::DisplaysChanged, Event::PasteboardChanged, Event::Active] {
                assert!(!apps.on_event(event, cx));
            }
            assert!(has_gone(&apps));
            assert!(!apps.on_event(Event::Wake, cx));
        });
        assert!(!has_gone(&apps));
    }

    #[test]
    fn quit_applications_opens_the_running_view() {
        let mut apps = Apps::new(vec![App { name: "Safari".into(), path: "/A/Safari.app".into() }]);
        test_cx("", |cx| {
            let ids: Vec<_> = apps.items(cx).into_iter().map(|i| i.id.to_string()).collect();
            assert_eq!(ids, ["app:/A/Safari.app", "app:quit"]);
            let pushed = apps.activate(&ItemId::new("app", "quit"), cx);
            assert!(matches!(pushed, Outcome::Push(v) if v.is("app", "running")));
            let mut view = apps.open("running", cx).unwrap();
            apps.refresh(&mut view, cx);
            assert!(view.items.iter().all(|i| i.id.arg() == Some("quit")));
            assert!(apps.open("other", cx).is_none());
            // A quit for an app that does not run asks nothing of anyone.
            let id = ItemId::new("app", "/nonexistent/flick/Nope.app").with_arg("quit");
            assert!(matches!(apps.activate(&id, cx), Outcome::Stay(Some(s)) if s == "Nope is not running"));
            // Enter on Flick's own row (were it listed) never quits Flick.
            let own = "/nonexistent/flick/Flick.app";
            let mut flick = Apps { own: Some(own.into()), ..Apps::new(vec![]) };
            let id = ItemId::new("app", own).with_arg("quit");
            assert!(matches!(flick.activate(&id, cx), Outcome::Stay(Some(s)) if s.contains("is Flick")));
            assert!(apps.command(&["running".into()], cx).is_ok());
        });
    }

    #[test]
    fn app_launches_and_quits_make_the_running_view_stale() {
        let mut apps = Apps::new(vec![]);
        test_cx("", |cx| {
            for event in [
                Event::AppActivated { pid: 1 },
                Event::AppTerminated { pid: 1 },
                Event::LauncherOpened,
            ] {
                apps.running = Some(HashSet::new());
                let stale = apps.on_event(event, cx);
                assert_eq!(stale, event != Event::LauncherOpened);
                assert!(apps.running.is_none(), "{event:?} forgets the running apps");
            }
        });
    }
}
