//! tile's actions, the hotkeys that run them and the words its verbs take. Every action has a
//! default hotkey on Hyper (`cmd+ctrl+alt+shift`, what `[keys] hyper` makes Caps Lock send),
//! so under secure input the hotkeys' ctrl layer still fires them (flick-1271);
//! `[tile.keys]` overrides one per action, and an empty spec unbinds it. Pure Rust.

use std::collections::BTreeMap;

use super::nav::Dir;
use super::workspace::{COUNT, Ws};
use crate::core::Binding;

/// The modifiers of every default hotkey.
const HYPER: &str = "cmd+ctrl+alt+shift";

/// Where a workspace switch goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Go {
    To(Ws),
    /// The next workspace, wrapping around.
    Next,
    Prev,
    /// The workspace focused before this one.
    Back,
}

/// What a tile hotkey or verb does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Focus the window that way, crossing to the next screen at the edge.
    Focus(Dir),
    Workspace(Go),
    /// Move the focused window to the screen that way; focus follows it.
    MoveDisplay(Dir),
}

impl Action {
    /// Every action, in binding order.
    pub fn all() -> Vec<Action> {
        let mut all: Vec<Action> = Dir::ALL.into_iter().map(Action::Focus).collect();
        all.extend(Ws::all().map(|ws| Action::Workspace(Go::To(ws))));
        all.extend([Go::Next, Go::Prev, Go::Back].map(Action::Workspace));
        all.extend(Dir::ALL.map(Action::MoveDisplay));
        all
    }

    /// Its `[tile.keys]` name, also its hotkey key: `focus-left`, `ws-3`, `ws-next`,
    /// `move-display-up`.
    pub fn slug(self) -> String {
        match self {
            Action::Focus(dir) => format!("focus-{}", dir_word(dir)),
            Action::Workspace(go) => format!("ws-{}", go_word(go)),
            Action::MoveDisplay(dir) => format!("move-display-{}", dir_word(dir)),
        }
    }

    pub fn from_slug(slug: &str) -> Option<Action> {
        Action::all().into_iter().find(|a| a.slug() == slug)
    }

    /// Hyper plus h/j/k/l to focus, 1-8 for a workspace, n/p for next and previous, Tab for
    /// back-and-forth, an arrow to move to a display.
    fn default_spec(self) -> String {
        let key = match self {
            Action::Focus(dir) => format!("Key{}", vim_key(dir)),
            Action::Workspace(Go::To(ws)) => format!("Digit{}", ws.number()),
            Action::Workspace(Go::Next) => "KeyN".into(),
            Action::Workspace(Go::Prev) => "KeyP".into(),
            Action::Workspace(Go::Back) => "Tab".into(),
            Action::MoveDisplay(dir) => format!("Arrow{}", arrow(dir)),
        };
        format!("{HYPER}+{key}")
    }
}

fn dir_word(dir: Dir) -> &'static str {
    match dir {
        Dir::Left => "left",
        Dir::Down => "down",
        Dir::Up => "up",
        Dir::Right => "right",
    }
}

fn vim_key(dir: Dir) -> char {
    match dir {
        Dir::Left => 'H',
        Dir::Down => 'J',
        Dir::Up => 'K',
        Dir::Right => 'L',
    }
}

fn arrow(dir: Dir) -> &'static str {
    match dir {
        Dir::Left => "Left",
        Dir::Down => "Down",
        Dir::Up => "Up",
        Dir::Right => "Right",
    }
}

fn go_word(go: Go) -> String {
    match go {
        Go::To(ws) => ws.number().to_string(),
        Go::Next => "next".into(),
        Go::Prev => "prev".into(),
        Go::Back => "back".into(),
    }
}

/// A direction verb word: `left`, `down`, `up`, `right`, or `h`, `j`, `k`, `l`.
pub fn dir(word: &str) -> Result<Dir, String> {
    let mut chars = word.chars();
    let vim = chars.next().filter(|_| chars.next().is_none()).and_then(Dir::from_key);
    vim.or_else(|| Dir::ALL.into_iter().find(|d| dir_word(*d) == word))
        .ok_or_else(|| format!("tile: expected left, down, up or right, not \"{word}\""))
}

/// A workspace verb word: `1`-`8`, `next`, `prev` or `back`.
pub fn go(word: &str) -> Result<Go, String> {
    let to = word.parse().ok().and_then(Ws::new).map(Go::To);
    to.or_else(|| [Go::Next, Go::Prev, Go::Back].into_iter().find(|g| go_word(*g) == word))
        .ok_or_else(|| format!("tile: ws: expected 1-{COUNT}, next, prev or back"))
}

/// The hotkeys: each action's default spec unless `overrides` (`[tile.keys]`, action name
/// to spec) gives another; an empty spec binds nothing. An override naming no action binds
/// nothing and reports it.
pub fn bindings(overrides: &BTreeMap<String, String>) -> Vec<Binding> {
    let mut out: Vec<Binding> = Action::all()
        .into_iter()
        .map(|a| {
            let spec = overrides.get(&a.slug()).cloned().unwrap_or_else(|| a.default_spec());
            Binding { spec, key: Ok(a.slug()) }
        })
        .filter(|b| !b.spec.is_empty())
        .collect();
    out.extend(overrides.iter().filter(|(name, _)| Action::from_slug(name).is_none()).map(
        |(name, spec)| Binding {
            spec: spec.clone(),
            key: Err(format!("[tile.keys]: unknown action \"{name}\"")),
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::hotkeys::Hotkey;

    #[test]
    fn every_action_has_a_slug_and_a_hyper_default() {
        let all = Action::all();
        assert_eq!(all.len(), 4 + COUNT + 3 + 4);
        for a in &all {
            assert_eq!(Action::from_slug(&a.slug()), Some(*a));
            assert!(a.default_spec().starts_with("cmd+ctrl+alt+shift+"), "{a:?}");
        }
        assert_eq!(Action::from_slug("ws-9"), None);
        let specs: Vec<String> = bindings(&BTreeMap::new()).into_iter().map(|b| b.spec).collect();
        for spec in &specs {
            assert!(spec.parse::<Hotkey>().is_ok(), "{spec}");
        }
        let short: Vec<&str> = specs.iter().map(|s| &s[HYPER.len() + 1..]).collect();
        assert_eq!(
            short,
            [
                "KeyH", "KeyJ", "KeyK", "KeyL", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5",
                "Digit6", "Digit7", "Digit8", "KeyN", "KeyP", "Tab", "ArrowLeft", "ArrowDown",
                "ArrowUp", "ArrowRight"
            ]
        );
    }

    #[test]
    fn overrides_replace_unbind_or_report() {
        let overrides: BTreeMap<String, String> = [
            ("focus-left", "ctrl+alt+KeyH"),
            ("ws-back", ""),
            ("warp", "cmd+KeyW"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
        let b = bindings(&overrides);
        assert_eq!(b.len(), Action::all().len());
        assert_eq!(b[0], Binding { spec: "ctrl+alt+KeyH".into(), key: Ok("focus-left".into()) });
        assert!(!b.iter().any(|b| b.key == Ok("ws-back".into())));
        assert_eq!(
            b.last().unwrap(),
            &Binding {
                spec: "cmd+KeyW".into(),
                key: Err("[tile.keys]: unknown action \"warp\"".into())
            }
        );
    }

    #[test]
    fn verb_words_name_directions_and_workspaces() {
        assert_eq!(dir("h"), Ok(Dir::Left));
        assert_eq!(dir("right"), Ok(Dir::Right));
        for bad in ["x", "hj", ""] {
            assert_eq!(dir(bad), Err(format!("tile: expected left, down, up or right, not \"{bad}\"")));
        }
        assert_eq!(go("3"), Ok(Go::To(Ws::new(3).unwrap())));
        assert_eq!((go("next"), go("prev"), go("back")), (Ok(Go::Next), Ok(Go::Prev), Ok(Go::Back)));
        for bad in ["0", "9", "last"] {
            assert_eq!(go(bad), Err("tile: ws: expected 1-8, next, prev or back".into()));
        }
    }
}
