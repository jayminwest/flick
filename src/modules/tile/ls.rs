//! `tile ls`: each workspace's tree, with its floats, then the windows tile leaves alone.
//! `--json` gives one flat row per window instead.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::WinId;
use super::reconcile::Model;
use super::rules::Kind;
use super::tree::{Container, Layout, Node, Orientation};
use super::workspace::Ws;
use crate::platform::winman::WinInfo;

/// The text form: a header per workspace that is visible or has windows (`*` marks the
/// focused one, its screen in brackets), its tree indented, its floats, then `-` and the
/// windows tile does not manage.
pub fn text(model: &Model, windows: &[WinInfo], parked: &BTreeSet<WinId>) -> String {
    let by_id: BTreeMap<WinId, &WinInfo> = windows.iter().map(|w| (w.id, w)).collect();
    let line = |id: WinId| match by_id.get(&id) {
        Some(w) => window(w, parked.contains(&id)),
        None => format!("{id:>6}  (not reported)"),
    };
    let wss = model.workspaces();
    let mut out = vec![];
    for ws in Ws::all() {
        let on = wss.windows_on(ws);
        let screen = wss.screen_of(ws).and_then(|i| wss.screens().get(i));
        if on.is_empty() && screen.is_none() {
            continue;
        }
        let mark = if ws == wss.focused() { "*" } else { "" };
        let name = screen.map(|s| format!(" [{}]", s.name)).unwrap_or_default();
        out.push(format!("{}{mark}{name}", ws.number()));
        let tree = model.tree(ws);
        if !tree.root().children.is_empty() {
            container(tree.root(), 1, &line, &mut out);
        }
        for w in on.into_iter().filter(|w| !tree.contains(*w)) {
            let what = if model.kind(w) == Some(Kind::Float) { "float" } else { "off" };
            out.push(format!("  {what} {}", line(w)));
        }
    }
    let loose: Vec<&WinInfo> = windows.iter().filter(|w| model.kind(w.id).is_none()).collect();
    if !loose.is_empty() {
        out.push("-".into());
        out.extend(loose.into_iter().map(|w| format!("  {}", window(w, false))));
    }
    if out.is_empty() { "no windows".into() } else { out.join("\n") }
}

fn container(c: &Container, depth: usize, line: &impl Fn(WinId) -> String, out: &mut Vec<String>) {
    let pad = "  ".repeat(depth);
    let layout = if c.layout == Layout::Tiles { "tiles" } else { "accordion" };
    let axis = if c.orientation == Orientation::H { "h" } else { "v" };
    out.push(format!("{pad}{layout} {axis}"));
    for child in &c.children {
        match &child.node {
            Node::Window(w) => out.push(format!("{pad}  {}", line(*w))),
            Node::Split(inner) => container(inner, depth + 1, line, out),
        }
    }
}

/// `container` with each window as its id, for tests.
#[cfg(test)]
pub fn container_for_test(c: &Container, out: &mut Vec<String>) {
    container(c, 1, &|w: WinId| w.to_string(), out);
}

fn window(w: &WinInfo, parked: bool) -> String {
    let app = w.app.bundle_id.clone().unwrap_or_else(|| format!("pid {}", w.app.pid));
    let f = w.frame;
    let parked = if parked { " parked" } else { "" };
    format!("{:>6}  {app}  {:.0},{:.0} {:.0}x{:.0}{parked}  {}", w.id, f.x, f.y, f.w, f.h, w.title)
}

/// The JSON form: every window winman knows, with its workspace and kind (`null` for the
/// ones tile leaves alone).
pub fn json(model: &Model, windows: &[WinInfo], parked: &BTreeSet<WinId>) -> String {
    let rows: Vec<Value> = windows
        .iter()
        .map(|w| {
            let f = w.frame;
            let kind = model.kind(w.id).map(|k| if k == Kind::Tile { "tile" } else { "float" });
            json!({
                "workspace": model.workspaces().workspace_of(w.id).map(Ws::number),
                "kind": kind, "id": w.id, "pid": w.app.pid, "app": w.app.bundle_id,
                "title": w.title, "frame": { "x": f.x, "y": f.y, "w": f.w, "h": f.h },
                "parked": parked.contains(&w.id),
            })
        })
        .collect();
    Value::from(rows).to_string()
}
