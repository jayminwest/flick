//! The armed hotkey layer (`core::layer`, flick-b2e6): applies what modules asked through
//! `Cx::arm_layer` and `Cx::end_layer` once their call returns, runs a layer's presses, and
//! ends a one-shot layer at its timeout. `hotkey` swaps the Carbon registrations.

use std::cell::RefCell;

use super::{toggle, with_state};
use crate::core::layer::{self, Ask, ONE_SHOT_SECS, Session, Slot};
use crate::hotkey::{self, Target};
use crate::platform::timer;

thread_local! {
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
}

/// Apply what modules asked since the last call, in order. The state must be free.
pub(super) fn settle() {
    for ask in layer::take() {
        match ask {
            Ask::Arm(name) => arm(&name),
            Ask::End => {
                if SESSION.with(|s| s.borrow_mut().end()) {
                    hotkey::disarm();
                }
            }
        }
    }
}

/// Bind layer `name`, replacing an armed one; a one-shot layer ends by itself after
/// `ONE_SHOT_SECS` unless something ends or replaces it first.
fn arm(name: &str) {
    let Some((module, found)) = with_state(|s| s.registry.layer(name)).flatten() else {
        eprintln!("flick: no hotkey layer \"{name}\"");
        return;
    };
    let wanted = layer::plan(&found)
        .into_iter()
        .map(|Slot { spec, key, ends }| {
            let key = key.map_or(Ok(None), |k| k.map(Some));
            (spec, key.map(|key| Target::Layer { module, key, ends }))
        })
        .collect();
    let at = SESSION.with(|s| s.borrow_mut().arm(module, found.name));
    if let Err(e) = hotkey::arm(wanted) {
        eprintln!("flick: hotkey layer \"{name}\": {e}");
    }
    if found.one_shot {
        timer::after(ONE_SHOT_SECS, move || end_at(at));
    }
}

/// End the layer if generation `at` is still the armed one.
fn end_at(at: u64) {
    if SESSION.with(|s| s.borrow_mut().end_if(at)) {
        hotkey::disarm();
    }
}

/// A press of an armed layer's hotkey: `module`'s hotkey `key` runs first (like an
/// always-on press), then the layer ends if `ends`, unless that press armed another.
pub fn layer_press(module: &'static str, key: Option<&str>, ends: bool) {
    let at = SESSION.with(|s| s.borrow().current());
    if let Some(key) = key {
        toggle::hotkey(module, key);
    }
    if let Some(at) = at.filter(|_| ends) {
        end_at(at);
    }
}
