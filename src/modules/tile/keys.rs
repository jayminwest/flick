//! tile's actions, the hotkeys and layers that run them and the words its verbs take.
//!
//! Every always-on action has a default hotkey on Hyper (`cmd+ctrl+alt+shift`, what `[keys]
//! hyper` makes Caps Lock send), so under secure input the hotkeys' ctrl layer still fires
//! them (flick-1271); `[tile.keys]` overrides one per action, and an empty spec unbinds it.
//! Hyper+; arms the one-shot prefix layer (flick-c2ea), whose keys act on the focused window.
//! Layer keys also fire with Hyper held (`core::layer::plan`) and are not configurable. Pure
//! Rust.

use std::collections::BTreeMap;

use super::nav::Dir;
use super::tree::Layout;
use super::workspace::{COUNT, Ws};
use crate::core::Binding;
use crate::core::layer::Layer;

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

/// A hotkey layer tile arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One key, then back to normal.
    Prefix,
}

impl Mode {
    /// Its layer's name, unique across modules.
    pub fn layer(self) -> &'static str {
        match self {
            Mode::Prefix => "tile-prefix",
        }
    }
}

/// What a tile hotkey or verb does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Focus the window that way, crossing to the next screen at the edge.
    Focus(Dir),
    Workspace(Go),
    /// Move the focused window to the screen that way; focus follows it.
    MoveDisplay(Dir),
    /// Arm a hotkey layer.
    Arm(Mode),
    /// Swap the focused tile with its neighbour that way.
    Swap(Dir),
    /// Nest the focused tile with its neighbour that way in a new split.
    Join(Dir),
    /// Send the focused window to a workspace; focus stays.
    Send(Ws),
    /// Stack (`Accordion`) or tile the focused tile's container; again flips orientation.
    Layout(Layout),
    /// The focused tile takes the whole workspace, or gives it back.
    Zoom,
    /// The focused window floats, or tiles again.
    Float,
    Close,
    /// Equal sizes on the focused workspace.
    Balance,
    /// Flatten the focused workspace's tree.
    Reset,
}

/// The prefix's actions without an argument, by verb and key.
const BARE: [(Action, &str); 7] = [
    (Action::Layout(Layout::Accordion), "KeyS"),
    (Action::Layout(Layout::Tiles), "KeyT"),
    (Action::Zoom, "KeyZ"),
    (Action::Float, "KeyF"),
    (Action::Close, "KeyX"),
    (Action::Balance, "Equal"),
    (Action::Reset, "Backspace"),
];

impl Action {
    /// Every always-on action, in binding order.
    pub fn all() -> Vec<Action> {
        let mut all: Vec<Action> = Dir::ALL.into_iter().map(Action::Focus).collect();
        all.extend(Ws::all().map(|ws| Action::Workspace(Go::To(ws))));
        all.extend([Go::Next, Go::Prev, Go::Back].map(Action::Workspace));
        all.extend(Dir::ALL.map(Action::MoveDisplay));
        all.push(Action::Arm(Mode::Prefix));
        all
    }

    /// Its `[tile.keys]` name, also its hotkey key: `focus-left`, `ws-3`, `ws-next`,
    /// `move-display-up`, `prefix`, `swap-left`, `send-3`, `stack`.
    pub fn slug(self) -> String {
        match self {
            Action::Focus(dir) => format!("focus-{}", dir_word(dir)),
            Action::Workspace(go) => format!("ws-{}", go_word(go)),
            Action::MoveDisplay(dir) => format!("move-display-{}", dir_word(dir)),
            Action::Arm(Mode::Prefix) => "prefix".into(),
            Action::Swap(dir) => format!("swap-{}", dir_word(dir)),
            Action::Join(dir) => format!("join-{}", dir_word(dir)),
            Action::Send(ws) => format!("send-{}", ws.number()),
            Action::Layout(Layout::Accordion) => "stack".into(),
            Action::Layout(Layout::Tiles) => "tiles".into(),
            Action::Zoom => "zoom".into(),
            Action::Float => "float".into(),
            Action::Close => "close".into(),
            Action::Balance => "balance".into(),
            Action::Reset => "reset".into(),
        }
    }

    /// The action a hotkey key names: an always-on one or a layer's.
    pub fn from_slug(slug: &str) -> Option<Action> {
        Action::all().into_iter().chain(layer_actions()).find(|a| a.slug() == slug)
    }

    /// Hyper plus h/j/k/l to focus, 1-8 for a workspace, n/p for next and previous, Tab for
    /// back-and-forth, an arrow to move to a display, ; for the prefix.
    fn default_spec(self) -> String {
        let key = match self {
            Action::Focus(dir) => format!("Key{}", vim_key(dir)),
            Action::Workspace(Go::To(ws)) => format!("Digit{}", ws.number()),
            Action::Workspace(Go::Next) => "KeyN".into(),
            Action::Workspace(Go::Prev) => "KeyP".into(),
            Action::Workspace(Go::Back) => "Tab".into(),
            Action::MoveDisplay(dir) => format!("Arrow{}", arrow(dir)),
            _ => "Semicolon".into(),
        };
        format!("{HYPER}+{key}")
    }
}

/// A layer's actions, each with its key spec.
type Specs = Vec<(String, Action)>;

/// The prefix's actions with their key specs.
fn layer_specs() -> Specs {
    let mut prefix = vec![];
    for dir in Dir::ALL {
        let key = format!("Key{}", vim_key(dir));
        prefix.push((key.clone(), Action::Swap(dir)));
        prefix.push((format!("ctrl+{key}"), Action::Swap(dir)));
        prefix.push((format!("shift+{key}"), Action::Join(dir)));
    }
    prefix.extend(Ws::all().map(|ws| (format!("Digit{}", ws.number()), Action::Send(ws))));
    prefix.extend(BARE.map(|(a, key)| (key.to_string(), a)));
    prefix
}

fn layer_actions() -> Vec<Action> {
    layer_specs().into_iter().map(|(_, a)| a).collect()
}

/// tile's layer: the prefix (h/j/k/l swap, also with ctrl; shift+h/j/k/l join; 1-8 send;
/// s stack, t tiles, z zoom, f float, x close, = balance, backspace reset).
pub fn layers() -> Vec<Layer> {
    let bind = |specs: Specs| {
        specs.into_iter().map(|(spec, a)| Binding { spec, key: Ok(a.slug()) }).collect()
    };
    vec![Layer { name: Mode::Prefix.layer(), one_shot: true, bindings: bind(layer_specs()) }]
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

/// The action verb `args` names (`focus h`, `ws next`, `swap left`, `send 3`, `zoom`), or `None` for a verb that names none.
pub fn verb(args: &[String]) -> Option<Result<Action, String>> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    Some(match words[..] {
        ["focus", d] => dir(d).map(Action::Focus),
        ["ws", n] => go(n).map(Action::Workspace),
        ["move-display", d] => dir(d).map(Action::MoveDisplay),
        ["swap", d] => dir(d).map(Action::Swap),
        ["join", d] => dir(d).map(Action::Join),
        ["send", n] => n
            .parse()
            .ok()
            .and_then(Ws::new)
            .map(Action::Send)
            .ok_or_else(|| format!("tile: send: expected 1-{COUNT}")),
        [bare] => return BARE.into_iter().map(|(a, _)| a).find(|a| a.slug() == bare).map(Ok),
        _ => return None,
    })
}

/// The hotkeys: each always-on action's default spec unless `overrides` (`[tile.keys]`,
/// action name to spec) gives another; an empty spec binds nothing. An override naming no
/// always-on action binds nothing and reports it.
pub fn bindings(overrides: &BTreeMap<String, String>) -> Vec<Binding> {
    let all = Action::all();
    let mut out: Vec<Binding> = all
        .iter()
        .map(|a| {
            let spec = overrides.get(&a.slug()).cloned().unwrap_or_else(|| a.default_spec());
            Binding { spec, key: Ok(a.slug()) }
        })
        .filter(|b| !b.spec.is_empty())
        .collect();
    out.extend(overrides.iter().filter(|(name, _)| !all.iter().any(|a| a.slug() == **name)).map(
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
        assert_eq!(all.len(), 4 + COUNT + 3 + 4 + 1);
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
                "ArrowUp", "ArrowRight", "Semicolon"
            ]
        );
    }

    #[test]
    fn overrides_replace_unbind_or_report() {
        let overrides: BTreeMap<String, String> = [
            ("focus-left", "ctrl+alt+KeyH"),
            ("ws-back", ""),
            ("warp", "cmd+KeyW"),
            ("zoom", "cmd+KeyZ"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .into();
        let b = bindings(&overrides);
        // A layer action has no always-on hotkey: `zoom` is unknown here.
        assert_eq!(b.len(), Action::all().len() + 1);
        assert_eq!(b[0], Binding { spec: "ctrl+alt+KeyH".into(), key: Ok("focus-left".into()) });
        assert!(!b.iter().any(|b| b.key == Ok("ws-back".into())));
        assert_eq!(
            b[b.len() - 2..],
            [
                Binding { spec: "cmd+KeyW".into(), key: Err("[tile.keys]: unknown action \"warp\"".into()) },
                Binding { spec: "cmd+KeyZ".into(), key: Err("[tile.keys]: unknown action \"zoom\"".into()) },
            ]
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

    /// The prefix keys of the `AeroSpace` trial's header comment, and what each runs.
    #[test]
    fn the_prefix_binds_every_key_of_the_aerospace_header() {
        let [prefix] = &layers()[..] else { panic!("one layer") };
        assert_eq!((prefix.name, prefix.one_shot), ("tile-prefix", true));
        let keys = |l: &Layer| -> Vec<(String, String)> {
            l.bindings.iter().map(|b| (b.spec.clone(), b.key.clone().unwrap())).collect()
        };
        let has = |l: &Layer, spec: &str, key: &str| keys(l).contains(&(spec.into(), key.into()));
        for (k, d) in [("H", "left"), ("J", "down"), ("K", "up"), ("L", "right")] {
            assert!(has(prefix, &format!("Key{k}"), &format!("swap-{d}")));
            assert!(has(prefix, &format!("ctrl+Key{k}"), &format!("swap-{d}")));
            assert!(has(prefix, &format!("shift+Key{k}"), &format!("join-{d}")));
        }
        for n in 1..=COUNT {
            assert!(has(prefix, &format!("Digit{n}"), &format!("send-{n}")));
        }
        for (spec, key) in [
            ("KeyS", "stack"),
            ("KeyT", "tiles"),
            ("KeyZ", "zoom"),
            ("KeyF", "float"),
            ("KeyX", "close"),
            ("Equal", "balance"),
            ("Backspace", "reset"),
        ] {
            assert!(has(prefix, spec, key), "{spec}");
        }
        assert_eq!(prefix.bindings.len(), 12 + COUNT + 7);
    }

    #[test]
    fn every_prefix_key_parses_with_and_without_hyper() {
        for b in &layers()[0].bindings {
            assert!(b.spec.parse::<Hotkey>().is_ok(), "{}", b.spec);
            assert!(format!("{HYPER}+{}", b.spec).parse::<Hotkey>().is_ok(), "{}", b.spec);
            let a = Action::from_slug(b.key.as_ref().unwrap()).unwrap();
            assert_eq!(a.slug(), *b.key.as_ref().unwrap());
        }
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn verbs_name_actions() {
        let ok = |text: &str| verb(&words(text)).unwrap().unwrap();
        assert_eq!(ok("focus h"), Action::Focus(Dir::Left));
        assert_eq!(ok("ws back"), Action::Workspace(Go::Back));
        assert_eq!(ok("move-display up"), Action::MoveDisplay(Dir::Up));
        assert_eq!(ok("swap l"), Action::Swap(Dir::Right));
        assert_eq!(ok("join down"), Action::Join(Dir::Down));
        assert_eq!(ok("send 4"), Action::Send(Ws::new(4).unwrap()));
        assert_eq!(ok("stack"), Action::Layout(Layout::Accordion));
        assert_eq!(ok("tiles"), Action::Layout(Layout::Tiles));
        for bare in ["zoom", "float", "close", "balance", "reset"] {
            assert_eq!(ok(bare).slug(), bare);
        }
    }

    #[test]
    fn verbs_report_bad_words_and_name_no_layer() {
        let err = |text: &str| verb(&words(text)).unwrap().unwrap_err();
        assert_eq!(err("send 9"), "tile: send: expected 1-8");
        assert_eq!(err("send x"), "tile: send: expected 1-8");
        assert_eq!(err("swap x"), "tile: expected left, down, up or right, not \"x\"");
        // Layers arm only from hotkeys; unknown words and arities name nothing.
        for none in ["prefix", "warp", "zoom now", "send", ""] {
            assert_eq!(verb(&words(none)), None, "{none}");
        }
        assert_eq!(Action::from_slug("prefix"), Some(Action::Arm(Mode::Prefix)));
    }
}
