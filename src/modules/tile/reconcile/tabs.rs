//! Native macOS tabs: each tab is its own window to the window server, but Accessibility
//! reports only the visible one, so switching, opening or closing a tab swaps the id winman
//! reports for that app. When one window of an app leaves the snapshot and one new window of
//! the same app arrives in the same sync, the new one takes the old one's place: workspace,
//! kind, tree slot and focus (`AeroSpace` `MacApp.swift:376-388`).

use std::collections::BTreeMap;

use super::{Model, facts};
use crate::modules::tile::WinId;
use crate::modules::tile::rules::Kind;
use crate::platform::winman::WinInfo;

impl Model {
    /// Hand each window of `gone` (left the snapshot) that was its app's only one to go
    /// to its app's only window in `fresh` (new in the snapshot), when that one is no popup
    /// and tile does not manage it yet. Returns the rest of `gone`, for `remove`.
    pub fn take_over_tabs(&mut self, gone: &[WinId], fresh: &[&WinInfo], regular: fn(i32) -> bool) -> Vec<WinId> {
        let mut rest = vec![];
        for &old in gone {
            let app = self.pids.get(&old).copied();
            let olds = gone.iter().filter(|g| self.pids.get(g).copied() == app).count();
            let news: Vec<&WinInfo> = fresh.iter().copied().filter(|w| Some(w.app.pid) == app).collect();
            match news[..] {
                [new] if olds == 1 && self.takes_over(new, regular) => self.rename(old, new.id),
                _ => rest.push(old),
            }
        }
        rest
    }

    fn takes_over(&self, new: &WinInfo, regular: fn(i32) -> bool) -> bool {
        !self.kinds.contains_key(&new.id) && self.rules.kind(&facts(new, !regular(new.app.pid))) != Kind::Popup
    }

    /// Window `old`'s id is now `new`.
    fn rename(&mut self, old: WinId, new: WinId) {
        rekey(&mut self.kinds, old, new);
        if self.by_hand.remove(&old) {
            self.by_hand.insert(new);
        }
        rekey(&mut self.pids, old, new);
        rekey(&mut self.asked, old, new);
        rekey(&mut self.observed, old, new);
        self.cache.rename(old, new);
        if let Some(ws) = self.ws.workspace_of(old) {
            self.ws.remove(old);
            self.ws.put(new, ws);
        }
        self.trees.iter_mut().for_each(|t| {
            t.rename(old, new);
        });
        let swap = |w: &mut Option<WinId>| *w = w.map(|id| if id == old { new } else { id });
        swap(&mut self.focus);
        swap(&mut self.native);
        self.pending.iter_mut().filter(|(w, _)| *w == old).for_each(|(w, _)| *w = new);
    }
}

fn rekey<V>(map: &mut BTreeMap<WinId, V>, old: WinId, new: WinId) {
    if let Some(v) = map.remove(&old) {
        map.insert(new, v);
    }
}
