//! The key cheatsheet (flick-afb8): tile's hotkeys and its layers' keys as bound now, one
//! row per group of bindings that do the same thing with the same modifiers ("Hyper+H/J/K/L
//! Focus the window that way"), in the order each group first binds. Built from `keys::bindings` and `keys::layers`, so the sheet
//! and the bindings never disagree. Pure Rust.

use std::collections::BTreeMap;

use super::keys::{Action, Go, HYPER, Mode, Sheet, Size};
use super::tree::Layout;
use crate::core::Binding;
use crate::core::layer::Layer;

/// One line of the sheet.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    /// What to press: `Hyper+H/J/K/L`, `Hyper+; then ⇧H/J/K/L`.
    pub keys: String,
    pub what: &'static str,
    /// The first binding's action slug, unique per row.
    pub slug: String,
}

/// The sheet for `hotkeys` (always on) and `layers`. A layer's rows start with the keys
/// that arm it; a layer nothing arms has no rows. Each layer ends with how to leave it.
pub fn rows(hotkeys: &[Binding], layers: &[Layer]) -> Vec<Row> {
    let mut out = group("", hotkeys);
    let mut reach: BTreeMap<&str, String> = BTreeMap::new();
    arms(&mut reach, "", hotkeys);
    for l in layers {
        let Some(chain) = reach.get(l.name).cloned() else { continue };
        let lead = format!("{chain} then ");
        out.extend(group(&lead, &l.bindings));
        let (end, what) = if l.one_shot { ("Esc", "Cancel") } else { ("Esc/↵", "Done") };
        out.push(Row { keys: format!("{lead}{end}"), what, slug: format!("{}-end", l.name) });
        arms(&mut reach, &format!("{chain} "), &l.bindings);
    }
    out
}

/// Note the keys (after `chain`) that arm each layer `bindings` arm.
fn arms(reach: &mut BTreeMap<&str, String>, chain: &str, bindings: &[Binding]) {
    for (b, a) in actions(bindings) {
        if let Action::Arm(mode) = a {
            reach.entry(mode.layer()).or_insert_with(|| format!("{chain}{}", press(&b.spec)));
        }
    }
}

fn actions(bindings: &[Binding]) -> impl Iterator<Item = (&Binding, Action)> {
    bindings.iter().filter_map(|b| Some((b, Action::from_slug(b.key.as_ref().ok()?)?)))
}

/// `bindings` grouped by description and modifiers, as rows led by `lead`.
fn group(lead: &str, bindings: &[Binding]) -> Vec<Row> {
    let mut runs: Vec<(&'static str, &str, Vec<&str>, String)> = vec![];
    for (b, a) in actions(bindings) {
        let (mods, key) = split(&b.spec);
        match runs.iter_mut().find(|(what, m, _, _)| *what == describe(a) && *m == mods) {
            Some((_, _, keys, _)) => keys.push(key),
            None => runs.push((describe(a), mods, vec![key], a.slug())),
        }
    }
    runs.into_iter()
        .map(|(what, mods, keys, slug)| Row { keys: format!("{lead}{}{}", modifiers(mods), join(&keys)), what, slug })
        .collect()
}

/// A spec's modifiers and its key: `cmd+KeyH` is `("cmd", "KeyH")`.
fn split(spec: &str) -> (&str, &str) {
    spec.rsplit_once('+').unwrap_or(("", spec))
}

fn press(spec: &str) -> String {
    let (mods, key) = split(spec);
    format!("{}{}", modifiers(mods), key_name(key))
}

/// `Hyper+` for all four, else the macOS glyphs.
fn modifiers(mods: &str) -> String {
    if mods == HYPER {
        return "Hyper+".into();
    }
    let glyph = |m: &str| match m {
        "cmd" | "command" => "⌘".to_string(),
        "ctrl" | "control" => "⌃".into(),
        "alt" | "option" | "opt" => "⌥".into(),
        "shift" => "⇧".into(),
        other => format!("{other}+"),
    };
    mods.split('+').filter(|m| !m.is_empty()).map(glyph).collect()
}

/// Keys of one run: `1-8` for three or more digits in a row, else joined with `/`.
fn join(keys: &[&str]) -> String {
    let names: Vec<String> = keys.iter().map(|k| key_name(k)).collect();
    let digits: Vec<u32> = names.iter().filter_map(|n| n.parse().ok()).collect();
    let in_a_row = digits.windows(2).all(|p| p[1] == p[0] + 1);
    match (digits.first(), digits.last()) {
        (Some(a), Some(b)) if digits.len() == names.len() && names.len() > 2 && in_a_row => format!("{a}-{b}"),
        _ => names.join("/"),
    }
}

/// What a key code shows as: `KeyH` H, `Digit1` 1, `ArrowLeft` ←, `Semicolon` ;.
fn key_name(key: &str) -> String {
    let named = match key {
        "Semicolon" => ";",
        "Slash" => "/",
        "Equal" => "=",
        "Backspace" => "⌫",
        "ArrowLeft" => "←",
        "ArrowDown" => "↓",
        "ArrowUp" => "↑",
        "ArrowRight" => "→",
        _ => return key.strip_prefix("Key").or_else(|| key.strip_prefix("Digit")).unwrap_or(key).into(),
    };
    named.into()
}

/// What an action does, the same for every argument it takes.
fn describe(a: Action) -> &'static str {
    match a {
        Action::Focus(_) => "Focus the window that way",
        Action::Workspace(Go::To(_)) => "Go to workspace",
        Action::Workspace(Go::Next) => "Next workspace",
        Action::Workspace(Go::Prev) => "Previous workspace",
        Action::Workspace(Go::Back) => "Last workspace (back and forth)",
        Action::MoveDisplay(_) => "Move the window to the display that way",
        Action::Arm(Mode::Prefix) => "Prefix: one key on the focused window",
        Action::Arm(Mode::Resize) => "Resize mode",
        Action::Show(Sheet::Keys) => "These keys",
        Action::Show(Sheet::Windows) => "Windows by workspace",
        Action::Swap(_) => "Swap the window that way",
        Action::Join(_) => "Join the window that way in a new split",
        Action::Send(_) => "Send the window to workspace",
        Action::Layout(Layout::Accordion) => "Stack (again flips the orientation)",
        Action::Layout(Layout::Tiles) => "Tiles (again flips the orientation)",
        Action::Zoom => "Zoom (again unzooms)",
        Action::Float => "Float or tile",
        Action::Close => "Close the window",
        Action::Balance => "Balance sizes",
        Action::Reset => "Reset this workspace's layout",
        Action::Resize(Size::Narrower | Size::Wider) => "Narrower / wider",
        Action::Resize(Size::Taller | Size::Shorter) => "Taller / shorter",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::tile::keys::{bindings, layers};

    fn sheet(overrides: &[(&str, &str)]) -> Vec<(String, &'static str)> {
        let overrides = overrides.iter().map(|(a, s)| ((*a).to_string(), (*s).to_string())).collect();
        rows(&bindings(&overrides), &layers()).into_iter().map(|r| (r.keys, r.what)).collect()
    }

    /// The default sheet: the lines of the `AeroSpace` trial's header comment, and the views.
    #[test]
    fn the_default_sheet_lists_every_binding_once() {
        let s = sheet(&[]);
        let want = [
            ("Hyper+H/J/K/L", "Focus the window that way"),
            ("Hyper+1-8", "Go to workspace"),
            ("Hyper+N", "Next workspace"),
            ("Hyper+P", "Previous workspace"),
            ("Hyper+Tab", "Last workspace (back and forth)"),
            ("Hyper+←/↓/↑/→", "Move the window to the display that way"),
            ("Hyper+;", "Prefix: one key on the focused window"),
            ("Hyper+/", "These keys"),
            ("Hyper+W", "Windows by workspace"),
            ("Hyper+; then H/J/K/L", "Swap the window that way"),
            ("Hyper+; then ⌃H/J/K/L", "Swap the window that way"),
            ("Hyper+; then ⇧H/J/K/L", "Join the window that way in a new split"),
        ];
        let got: Vec<(&str, &str)> = s.iter().take(want.len()).map(|(k, w)| (k.as_str(), *w)).collect();
        assert_eq!(got, want);
        let tail: Vec<(&str, &str)> = s.iter().skip(want.len()).map(|(k, w)| (k.as_str(), *w)).collect();
        assert_eq!(
            tail,
            [
                ("Hyper+; then 1-8", "Send the window to workspace"),
                ("Hyper+; then S", "Stack (again flips the orientation)"),
                ("Hyper+; then T", "Tiles (again flips the orientation)"),
                ("Hyper+; then Z", "Zoom (again unzooms)"),
                ("Hyper+; then F", "Float or tile"),
                ("Hyper+; then X", "Close the window"),
                ("Hyper+; then =", "Balance sizes"),
                ("Hyper+; then ⌫", "Reset this workspace's layout"),
                ("Hyper+; then R", "Resize mode"),
                ("Hyper+; then Esc", "Cancel"),
                ("Hyper+; R then H/L", "Narrower / wider"),
                ("Hyper+; R then J/K", "Taller / shorter"),
                ("Hyper+; R then Esc/↵", "Done"),
            ]
        );
    }

    #[test]
    fn overrides_show_as_bound_and_an_unbound_prefix_hides_its_layers() {
        let s = sheet(&[("focus-up", "cmd+alt+KeyK"), ("ws-3", "ctrl+shift+Digit3"), ("prefix", ""), ("warp", "KeyW")]);
        let keys: Vec<&str> = s.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "Hyper+H/J/L", "⌘⌥K", "Hyper+1/2/4/5/6/7/8", "⌃⇧3", "Hyper+N", "Hyper+P",
                "Hyper+Tab", "Hyper+←/↓/↑/→", "Hyper+/", "Hyper+W"
            ]
        );
    }

    #[test]
    fn keys_and_modifiers_read_as_pressed() {
        assert_eq!(press("fn+hyper+F5"), "fn+hyper+F5");
        assert_eq!(press("Escape"), "Escape");
        assert_eq!(join(&["Digit1", "Digit3", "Digit4"]), "1/3/4");
        assert_eq!(join(&["Digit1", "Digit2"]), "1/2");
        assert_eq!(join(&["Digit1", "KeyA", "Digit2"]), "1/A/2");
    }
}
