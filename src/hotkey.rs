//! Global hotkey bindings: the launcher toggle, each module's hotkeys, and the armed
//! transient layer's (`core::layer`). Feature-blind: the controller supplies the bindings and
//! receives the presses.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::platform::hotkeys::{self, Hotkey};

/// What a hotkey runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Show root search, or hide the launcher.
    Launcher,
    /// Module `.0`'s hotkey `.1`.
    Module(&'static str, String),
    /// A slot of the armed layer: `module`'s hotkey `key` (none for a bare end key), then
    /// the layer ends if `ends`.
    Layer { module: &'static str, key: Option<String>, ends: bool },
}

/// Where registrations go: Carbon, or a fake in tests.
trait Keys {
    fn register(&mut self, hotkey: Hotkey) -> Result<(), String>;
    fn unregister(&mut self, hotkey: Hotkey);
}

struct Carbon;

impl Keys for Carbon {
    fn register(&mut self, hotkey: Hotkey) -> Result<(), String> {
        hotkeys::register(hotkey)
    }

    fn unregister(&mut self, hotkey: Hotkey) {
        hotkeys::unregister(hotkey);
    }
}

/// The registered hotkeys by id.
#[derive(Default)]
struct Table {
    bound: HashMap<u32, (Hotkey, Target)>,
    /// The armed layer's hotkeys; a press finds them before `bound`.
    layer: HashMap<u32, (Hotkey, Target)>,
    /// Always-on hotkeys with a layer hotkey's spec (Hyper+h focus under the prefix's Hyper+h
    /// swap), unregistered until the layer ends.
    displaced: Vec<Hotkey>,
}

impl Table {
    fn target(&self, id: u32) -> Option<Target> {
        self.layer.get(&id).or_else(|| self.bound.get(&id)).map(|(_, t)| t.clone())
    }

    /// Replace the always-on hotkeys with `wanted`, ending any layer first.
    fn bind(&mut self, keys: &mut dyn Keys, wanted: Wanted) -> Result<(), String> {
        self.disarm(keys);
        for (_, (hotkey, _)) in self.bound.drain() {
            keys.unregister(hotkey);
        }
        each(wanted, |spec, hotkey, target| {
            if self.bound.contains_key(&hotkey.id()) {
                return Err(format!("\"{spec}\" is bound twice"));
            }
            keys.register(hotkey).map_err(|e| format!("Can't register \"{spec}\": {e}"))?;
            self.bound.insert(hotkey.id(), (hotkey, target));
            Ok(())
        })
    }

    /// Register layer hotkeys `wanted` over the always-on ones, ending any layer first.
    fn arm(&mut self, keys: &mut dyn Keys, wanted: Wanted) -> Result<(), String> {
        self.disarm(keys);
        each(wanted, |spec, hotkey, target| {
            if self.layer.contains_key(&hotkey.id()) {
                return Err(format!("\"{spec}\" is bound twice in the layer"));
            }
            if let Some((under, _)) = self.bound.get(&hotkey.id()) {
                keys.unregister(*under);
                self.displaced.push(*under);
            }
            keys.register(hotkey).map_err(|e| format!("Can't register \"{spec}\": {e}"))?;
            self.layer.insert(hotkey.id(), (hotkey, target));
            Ok(())
        })
    }

    /// Unregister the layer's hotkeys and give the displaced ones back.
    fn disarm(&mut self, keys: &mut dyn Keys) {
        for (_, (hotkey, _)) in self.layer.drain() {
            keys.unregister(hotkey);
        }
        for hotkey in self.displaced.drain(..) {
            if let Err(e) = keys.register(hotkey) {
                eprintln!("flick: restoring a hotkey after a layer: {e}");
            }
        }
    }
}

type Wanted = Vec<(String, Result<Target, String>)>;

/// Parse each spec and hand it to `f`, in order; the errors joined.
fn each(
    wanted: Wanted,
    mut f: impl FnMut(&str, Hotkey, Target) -> Result<(), String>,
) -> Result<(), String> {
    let errors: Vec<String> = wanted
        .into_iter()
        .filter_map(|(spec, target)| {
            let parsed = |t| {
                let hotkey = spec.parse().map_err(|e| format!("Bad hotkey \"{spec}\": {e}"))?;
                f(&spec, hotkey, t)
            };
            target.and_then(parsed).err()
        })
        .collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(Table::default());
}

pub fn init() -> Result<(), String> {
    hotkeys::init(dispatch)
}

fn dispatch(id: u32) {
    match TABLE.with(|t| t.borrow().target(id)) {
        Some(Target::Launcher) => crate::app::toggle(),
        Some(Target::Module(module, key)) => crate::app::hotkey(module, &key),
        Some(Target::Layer { module, key, ends }) => {
            crate::app::layer_press(module, key.as_deref(), ends);
        }
        None => {}
    }
}

/// Run `f` on the table with Carbon, unless driven (`flick --drive` binds none). Then the
/// ctrl layer follows the new set (flick-1271).
fn with_table(
    f: impl FnOnce(&mut Table, &mut dyn Keys) -> Result<(), String>,
) -> Result<(), String> {
    if crate::platform::app::is_driven() {
        return Ok(());
    }
    if !hotkeys::is_initialized() {
        return Err("Hotkey manager not initialized".into());
    }
    let result = TABLE.with(|t| f(&mut t.borrow_mut(), &mut Carbon));
    hotkeys::refresh_ctrl_layer();
    result
}

/// Replace all hotkeys with `wanted`, `(spec, target)` pairs bound in order, ending any armed
/// layer. Registers what it can and reports the rest.
pub fn register(wanted: Wanted) -> Result<(), String> {
    with_table(|t, keys| t.bind(keys, wanted))
}

/// Register an armed layer's hotkeys over the always-on ones with the same spec, which come
/// back at `disarm`. Replaces a layer still armed. Registers what it can and reports the rest.
pub fn arm(wanted: Wanted) -> Result<(), String> {
    with_table(|t, keys| t.arm(keys, wanted))
}

/// End the armed layer's hotkeys and restore the ones it displaced.
pub fn disarm() {
    _ = with_table(|t, keys| {
        t.disarm(keys);
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records registrations; refuses ids in `refuse`.
    #[derive(Default)]
    struct Fake {
        on: Vec<u32>,
        refuse: Vec<u32>,
    }

    impl Keys for Fake {
        fn register(&mut self, hotkey: Hotkey) -> Result<(), String> {
            if self.refuse.contains(&hotkey.id()) {
                return Err("taken".into());
            }
            self.on.push(hotkey.id());
            Ok(())
        }

        fn unregister(&mut self, hotkey: Hotkey) {
            self.on.retain(|&id| id != hotkey.id());
        }
    }

    fn id(spec: &str) -> u32 {
        spec.parse::<Hotkey>().unwrap().id()
    }

    fn module(key: &str) -> Target {
        Target::Module("tile", key.into())
    }

    fn slot(key: Option<&str>) -> Target {
        Target::Layer { module: "tile", key: key.map(Into::into), ends: true }
    }

    const HYPER_H: &str = "cmd+ctrl+alt+shift+KeyH";
    const HYPER_SEMI: &str = "cmd+ctrl+alt+shift+Semicolon";

    #[test]
    fn a_layer_takes_a_spec_over_while_armed_and_gives_it_back() {
        let (mut t, mut keys) = (Table::default(), Fake::default());
        let base =
            vec![(HYPER_SEMI.into(), Ok(module("prefix"))), (HYPER_H.into(), Ok(module("focus")))];
        t.bind(&mut keys, base).unwrap();
        assert_eq!(t.target(id(HYPER_H)), Some(module("focus")));
        // Hyper+; armed the prefix: Hyper+h and bare h swap.
        let layer = vec![
            ("KeyH".into(), Ok(slot(Some("swap")))),
            (HYPER_H.into(), Ok(slot(Some("swap")))),
            ("Escape".into(), Ok(slot(None))),
        ];
        t.arm(&mut keys, layer).unwrap();
        assert_eq!(t.target(id(HYPER_H)), Some(slot(Some("swap"))));
        assert_eq!(t.target(id("KeyH")), Some(slot(Some("swap"))));
        assert_eq!(keys.on.iter().filter(|&&i| i == id(HYPER_H)).count(), 1);
        // The press ended it: Hyper+h alone focuses again; bare h is free.
        t.disarm(&mut keys);
        assert_eq!(t.target(id(HYPER_H)), Some(module("focus")));
        assert_eq!(t.target(id("KeyH")), None);
        assert_eq!(t.target(id("Escape")), None);
        let mut on = keys.on.clone();
        on.sort_unstable();
        let mut want = vec![id(HYPER_SEMI), id(HYPER_H)];
        want.sort_unstable();
        assert_eq!(on, want);
    }

    #[test]
    fn errors_name_their_spec_and_the_rest_still_bind() {
        let (mut t, mut keys) =
            (Table::default(), Fake { refuse: vec![id("cmd+KeyJ")], ..Fake::default() });
        let wanted = vec![
            ("cmd+KeyK".into(), Ok(module("a"))),
            ("cmd+KeyK".into(), Ok(module("b"))),
            ("nonsense+".into(), Ok(module("c"))),
            ("cmd+KeyL".into(), Err("unknown action".into())),
            ("cmd+KeyJ".into(), Ok(module("d"))),
        ];
        let err = t.bind(&mut keys, wanted).unwrap_err();
        assert!(err.starts_with("\"cmd+KeyK\" is bound twice; Bad hotkey \"nonsense+\""), "{err}");
        assert!(err.ends_with("; unknown action; Can't register \"cmd+KeyJ\": taken"), "{err}");
        assert_eq!(keys.on, [id("cmd+KeyK")]);
        let twice = vec![("KeyH".into(), Ok(slot(None))), ("KeyH".into(), Ok(slot(None)))];
        assert_eq!(t.arm(&mut keys, twice).unwrap_err(), "\"KeyH\" is bound twice in the layer");
        // A rebind ends the layer.
        t.bind(&mut keys, vec![]).unwrap();
        assert!(keys.on.is_empty() && t.target(id("KeyH")).is_none());
    }
}
