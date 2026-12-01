//! Transient hotkey layers (flick-b2e6): bindings a module declares in `Module::layers` and
//! arms from a call (`Cx::arm_layer`), bound only while armed. A one-shot layer ends at its
//! first press, Escape or `ONE_SHOT_SECS`; a modal one at Escape or Enter. Pure bookkeeping:
//! the controller (`app::layer`, `hotkey`) registers what `plan` lists and keeps a `Session`.

use std::cell::RefCell;

use super::Binding;

/// The modifiers a layer adds to each bare key, so Hyper (Caps Lock) may stay held.
pub const HYPER: &str = "cmd+ctrl+alt+shift";
/// A one-shot layer with no press ends after this long.
pub const ONE_SHOT_SECS: f64 = 5.0;
/// Ends every layer.
pub const ESCAPE: &str = "Escape";
/// Also ends a modal layer.
pub const ENTER: &str = "Enter";

/// A set of bindings a module arms for a while, e.g. a prefix after Hyper+;.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    /// Unique across modules: `Cx::arm_layer` names it.
    pub name: &'static str,
    /// Ends at its first press (or Escape, or the timeout); else modal, until Escape or Enter.
    pub one_shot: bool,
    /// A bare key (`KeyH`) binds both itself and Hyper+key; a spec with modifiers binds as is.
    pub bindings: Vec<Binding>,
}

/// One hotkey an armed layer registers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub spec: String,
    /// The module hotkey key a press runs; `None` for an end key the layer does not bind.
    /// `Err` reports a binding the module cannot map.
    pub key: Option<Result<String, String>>,
    /// A press ends the layer, after its key runs.
    pub ends: bool,
}

/// What a module asked for through `Cx`, for the controller to apply after the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Arm(String),
    End,
}

thread_local! {
    static ASKED: RefCell<Vec<Ask>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn ask(ask: Ask) {
    ASKED.with(|a| a.borrow_mut().push(ask));
}

/// What modules asked since the last call, oldest first.
pub fn take() -> Vec<Ask> {
    ASKED.with(|a| std::mem::take(&mut *a.borrow_mut()))
}

/// The hotkeys `layer` registers while armed: each binding (a bare key twice: alone and with
/// Hyper), then Escape, and Enter for a modal layer, unless the layer binds them.
pub fn plan(layer: &Layer) -> Vec<Slot> {
    let ends = |spec: &str| layer.one_shot || is_end(spec, false);
    let mut slots: Vec<Slot> = layer
        .bindings
        .iter()
        .flat_map(|b| {
            let hyper = (!b.spec.contains('+')).then(|| format!("{HYPER}+{}", b.spec));
            [Some(b.spec.clone()), hyper].into_iter().flatten().map(|spec| Slot {
                ends: ends(&b.spec),
                key: Some(b.key.clone()),
                spec,
            })
        })
        .collect();
    for end in [ESCAPE, ENTER].into_iter().filter(|e| is_end(e, layer.one_shot)) {
        if layer.bindings.iter().all(|b| b.spec != end) {
            slots.push(Slot { spec: end.into(), key: None, ends: true });
        }
    }
    slots
}

/// Whether bare `spec` ends a layer by itself: Escape always, Enter in a modal layer.
fn is_end(spec: &str, one_shot: bool) -> bool {
    spec == ESCAPE || (spec == ENTER && !one_shot)
}

/// The armed layer, if any. Each arm gets a new generation, so a press or a timer that
/// belongs to an older arm can tell.
#[derive(Default, Debug)]
pub struct Session {
    armed: Option<Armed>,
    generation: u64,
}

/// Its module and name, for `Debug`.
#[derive(Debug, PartialEq, Eq)]
struct Armed {
    module: &'static str,
    name: &'static str,
    generation: u64,
}

impl Session {
    /// Arm `name` of `module`, replacing any armed layer. Returns its generation.
    pub fn arm(&mut self, module: &'static str, name: &'static str) -> u64 {
        self.generation += 1;
        self.armed = Some(Armed { module, name, generation: self.generation });
        self.generation
    }

    /// The armed layer's generation, or `None`.
    pub fn current(&self) -> Option<u64> {
        self.armed.as_ref().map(|a| a.generation)
    }

    /// End the layer when generation `at` is still armed (a press that did not arm another
    /// layer, or a timeout that nothing outran). True when it ended.
    pub fn end_if(&mut self, at: u64) -> bool {
        if self.current() != Some(at) {
            return false;
        }
        self.armed = None;
        true
    }

    /// End whatever layer is armed. True when one was.
    pub fn end(&mut self) -> bool {
        self.armed.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Cx, ListView, Module, Registry, test_cx};

    /// Its "prefix" hotkey arms its prefix layer, "cancel" ends it.
    struct Toy;

    impl Module for Toy {
        fn id(&self) -> &'static str {
            "toy"
        }

        fn layers(&self) -> Vec<Layer> {
            vec![Layer { name: "prefix", one_shot: true, bindings: vec![bind("KeyH", "swap")] }]
        }

        fn hotkey(&mut self, key: &str, cx: &mut Cx) -> Option<ListView> {
            match key {
                "prefix" => cx.arm_layer("prefix"),
                "cancel" => cx.end_layer(),
                _ => {}
            }
            None
        }
    }

    /// Implements nothing but its id.
    struct Bare;

    impl Module for Bare {
        fn id(&self) -> &'static str {
            "bare"
        }
    }

    #[test]
    fn a_toy_layer_arms_fires_once_and_disarms() {
        let mut r = Registry::new(vec![Box::new(Bare), Box::new(Toy)]);
        let mut session = Session::default();
        test_cx("", |cx| {
            // Hyper+; runs the module's "prefix" hotkey, which asks to arm its layer.
            assert!(r.hotkey("toy", "prefix", cx).is_none());
            assert_eq!(take(), [Ask::Arm("prefix".into())]);
            let (module, prefix) = r.layer("prefix").unwrap();
            assert_eq!((module, prefix.name), ("toy", "prefix"));
            let at = session.arm(module, prefix.name);
            // Then h: its slot runs "swap" and ends the one-shot layer.
            let slot = plan(&prefix).remove(0);
            assert_eq!((slot.spec.as_str(), slot.ends), ("KeyH", true));
            r.hotkey(module, &slot.key.unwrap().unwrap(), cx);
            assert!(take().is_empty());
            assert!(session.end_if(at));
            assert_eq!(session.current(), None);
            r.hotkey("toy", "cancel", cx);
            assert_eq!(take(), [Ask::End]);
        });
        assert!(r.layer("nobody").is_none());
        assert!(Bare.layers().is_empty());
    }

    fn bind(spec: &str, key: &str) -> Binding {
        Binding { spec: spec.into(), key: Ok(key.into()) }
    }

    fn slot(spec: &str, key: Option<&str>, ends: bool) -> Slot {
        Slot { spec: spec.into(), key: key.map(|k| Ok(k.into())), ends }
    }

    #[test]
    fn a_one_shot_layer_binds_bare_and_hyper_keys_and_every_press_ends_it() {
        let prefix = Layer {
            name: "prefix",
            one_shot: true,
            bindings: vec![bind("KeyH", "swap-left"), bind("shift+KeyH", "join-left")],
        };
        assert_eq!(
            plan(&prefix),
            [
                slot("KeyH", Some("swap-left"), true),
                slot("cmd+ctrl+alt+shift+KeyH", Some("swap-left"), true),
                slot("shift+KeyH", Some("join-left"), true),
                slot("Escape", None, true),
            ]
        );
    }

    #[test]
    fn a_modal_layer_ends_only_at_escape_or_enter() {
        let resize = Layer {
            name: "resize",
            one_shot: false,
            bindings: vec![bind("KeyH", "narrower"), bind("Enter", "done")],
        };
        assert_eq!(
            plan(&resize),
            [
                slot("KeyH", Some("narrower"), false),
                slot("cmd+ctrl+alt+shift+KeyH", Some("narrower"), false),
                slot("Enter", Some("done"), true),
                slot("cmd+ctrl+alt+shift+Enter", Some("done"), true),
                slot("Escape", None, true),
            ]
        );
    }

    #[test]
    fn asks_queue_until_taken() {
        assert_eq!(take(), []);
        ask(Ask::Arm("prefix".into()));
        ask(Ask::End);
        assert_eq!(take(), [Ask::Arm("prefix".into()), Ask::End]);
        assert_eq!(take(), []);
    }

    #[test]
    fn a_session_ends_only_the_generation_still_armed() {
        let mut s = Session::default();
        assert_eq!(s.current(), None);
        let prefix = s.arm("tile", "prefix");
        assert_eq!(s.armed, Some(Armed { module: "tile", name: "prefix", generation: prefix }));
        // The prefix's r arms resize: the prefix press must not end resize.
        let resize = s.arm("tile", "resize");
        assert!(!s.end_if(prefix));
        assert_eq!(s.current(), Some(resize));
        assert!(s.end_if(resize));
        assert!(!s.end_if(resize));
        assert!(!s.end());
        s.arm("tile", "prefix");
        assert!(s.end());
    }
}
