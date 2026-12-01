//! tile's launcher views (flick-afb8). `keys` (Hyper+/) is the cheatsheet of the keys bound
//! now (`sheet`), a read-only title view. `windows` (Hyper+W) lists every window tile
//! manages, grouped by workspace: a row per workspace, then its windows by app and title;
//! Enter on a window switches to its workspace and focuses it, on a workspace switches there.
//! Root items **Tile Keys** and **Tile Windows** open them. Ids: `tile:keys`, `tile:windows`
//! (root), `tile:key/<slug>`, `tile:ws:<n>` and `tile:win:<cgwindowid>` (rows, which do not
//! record use).

use std::collections::BTreeMap;

use super::commands::Done;
use super::keys::{self, Action, Go, Sheet};
use super::reconcile::Model;
use super::rules::Kind;
use super::workspace::Ws;
use super::{ID, NOT_RUNNING, Tile, WinId, sheet};
use crate::core::{Cx, Icon, Item, ItemId, ListView, Outcome, Tone};
use crate::platform::winman::WinInfo;

const KEY: &str = "key/";
const WS: &str = "ws:";
const WIN: &str = "win:";

/// The id of window `w`'s row.
pub fn win_id(w: WinId) -> ItemId {
    ItemId::new(ID, format!("{WIN}{w}"))
}

/// **Tile Keys** and **Tile Windows**.
pub fn root_items() -> Vec<Item> {
    let item = |sheet: Sheet, title: &str, subtitle: &str, symbol: &'static str| Item {
        subtitle: subtitle.into(),
        accessory: "Command".into(),
        keywords: vec!["tile tiling window workspace aerospace".into()],
        ..Item::new(ItemId::new(ID, sheet.view()), title, "Open", Icon::symbol(symbol))
    };
    vec![
        item(Sheet::Keys, "Tile Keys", "Window and workspace cheatsheet", "keyboard"),
        item(Sheet::Windows, "Tile Windows", "Every window by workspace", "macwindow.on.rectangle"),
    ]
}

/// View `keys` or `windows`.
pub fn open(view: &str) -> Option<ListView> {
    let v = ListView::new(ID, view);
    Some(if view == Sheet::Keys.view() {
        ListView {
            title: Some("Tile Keys".into()),
            footer: "Tile Keys  ·  as bound now  ·  esc to close".into(),
            escape_hides: true,
            ..v
        }
    } else if view == Sheet::Windows.view() {
        ListView {
            placeholder: "Search windows or workspace…".into(),
            footer: "Tile Windows  ·  ↵ focuses  ·  esc to close".into(),
            escape_hides: true,
            ..v
        }
    } else {
        return None;
    })
}

impl Tile {
    pub(super) fn refresh_view(&self, view: &mut ListView, cx: &mut Cx) {
        let items = if view.name == Sheet::Keys.view() {
            key_items(&sheet::rows(&keys::bindings(&self.keys), &keys::layers()))
        } else if self.running {
            let windows = (self.hooks.snapshot)();
            window_items(&self.model, &windows, self.hooks.app_name)
        } else {
            view.empty = NOT_RUNNING.into();
            vec![]
        };
        // Keep the listed order for equal scores.
        let order: BTreeMap<String, usize> = items.iter().enumerate().map(|(i, it)| (it.id.to_string(), i)).collect();
        view.items = cx.ranker.rank(cx.query, items, |it| -(order[it.id.as_str()] as f64) * 1e-3);
    }

    pub(super) fn activate_item(&mut self, id: &ItemId, cx: &mut Cx) -> Outcome {
        let key = id.key();
        if let Some(sheet) = [Sheet::Keys, Sheet::Windows].into_iter().find(|s| s.view() == key) {
            return Outcome::Push(ListView::new(ID, sheet.view()));
        }
        let ws = key.strip_prefix(WS).and_then(|n| Ws::new(n.parse().ok()?));
        let win = key.strip_prefix(WIN).and_then(|w| w.parse::<WinId>().ok());
        // Ok: a workspace row; Err: a window row.
        let Some(row) = ws.map(Ok).or(win.map(Err)) else { return Outcome::Stay(None) };
        if !self.running {
            return Outcome::Stay(Some(NOT_RUNNING.into()));
        }
        cx.hide();
        let done = match row {
            Ok(ws) => self.act(Action::Workspace(Go::To(ws)), cx).map(drop),
            Err(w) => self.change(cx, |m, _| reveal(m, w)).map(drop),
        };
        if let Err(e) = done {
            self.log(&e);
        }
        Outcome::Hide
    }
}

/// Switch to window `w`'s workspace and focus it.
fn reveal(m: &mut Model, w: WinId) -> Done {
    let Some(ws) = m.ws.workspace_of(w) else { return Done::default() };
    let switched = m.ws.focused() != ws;
    m.ws.switch(ws);
    m.focus_window(w);
    Done { focus: Some(w), switched, ..Done::default() }
}

fn key_items(rows: &[sheet::Row]) -> Vec<Item> {
    rows.iter()
        .map(|r| Item {
            accessory: r.keys.clone(),
            keywords: vec![r.keys.clone(), r.slug.clone()],
            ..Item::new(ItemId::new(ID, format!("{KEY}{}", r.slug)), r.what, "", Icon::symbol("keyboard"))
        })
        .collect()
}

/// A row per workspace that has windows, then its windows by app and title. The focused
/// workspace's rows are green.
fn window_items(m: &Model, windows: &[WinInfo], app_name: fn(i32) -> String) -> Vec<Item> {
    let wss = m.workspaces();
    let mut out = vec![];
    for ws in Ws::all() {
        let on = wss.windows_on(ws);
        let mut here: Vec<(String, &WinInfo)> = windows
            .iter()
            .filter(|w| on.contains(&w.id))
            .map(|w| (name(w, app_name), w))
            .collect();
        if here.is_empty() {
            continue;
        }
        here.sort_by(|(a, x), (b, y)| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| x.title.cmp(&y.title)));
        let n = ws.number();
        let screen = wss.screen_of(ws).or_else(|| wss.home(ws)).and_then(|i| wss.screens().get(i));
        let place = screen.map(|s| format!("Workspace {n} · {}", s.name)).unwrap_or(format!("Workspace {n}"));
        let focused = ws == wss.focused();
        let tone = if focused { Tone::Ok } else { Tone::Neutral };
        let mark = if focused { " ●" } else { "" };
        let keywords = vec![n.to_string(), format!("ws{n}")];
        out.push(Item {
            subtitle: format!("{} windows", here.len()),
            accessory: format!("{n}{mark}"),
            keywords: keywords.clone(),
            tone,
            ..Item::new(ItemId::new(ID, format!("{WS}{n}")), place.clone(), "Switch to Workspace", Icon::symbol("rectangle.3.group"))
        });
        out.extend(here.into_iter().map(|(app, w)| {
            let float = if m.kind(w.id) == Some(Kind::Float) { " · float" } else { "" };
            let title = if w.title.is_empty() { app.clone() } else { format!("{app} — {}", w.title) };
            Item {
                subtitle: format!("{place}{float}"),
                accessory: format!("{n}{mark}"),
                keywords: [keywords.clone(), vec![app]].concat(),
                tone,
                ..Item::new(win_id(w.id), title, "Focus Window", Icon::symbol("macwindow"))
            }
        }));
    }
    out
}

/// The app's name, else its bundle id, else its pid.
fn name(w: &WinInfo, app_name: fn(i32) -> String) -> String {
    let name = app_name(w.app.pid);
    if !name.is_empty() {
        return name;
    }
    w.app.bundle_id.clone().unwrap_or_else(|| format!("pid {}", w.app.pid))
}
