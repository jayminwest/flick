//! A reload: new screen pins, app pins and rules (flick-0d9d22, flick-c5924b). Each screen
//! keeps its workspace when that still belongs there. The next `update` re-checks every
//! window's kind, and moves each open window of an app whose pin changed to its new
//! workspace (a float centred on its screen when that shows, flick-9731bd); every other window
//! keeps its workspace.

use super::{Model, centred, facts};
use crate::modules::tile::WinId;
use crate::modules::tile::rules::{Kind, Rules};
use crate::modules::tile::workspace::{COUNT, Match};
use crate::platform::winman::WinInfo;

impl Model {
    /// New pins and rules, for the next `update`. Two reloads before it count as one.
    pub fn configure(&mut self, pins: [Vec<Match>; COUNT], rules: Rules) {
        let old = std::mem::replace(&mut self.rules, rules);
        self.synced.get_or_insert(old);
        self.ws.set_pins(pins);
    }

    /// After a reload: re-check kinds, then move the windows of re-pinned apps; `update` puts
    /// tiles in their trees after. Nothing to do without a reload since the last `update`.
    pub(super) fn reload(&mut self, windows: &[WinInfo], regular: fn(i32) -> bool) {
        let Some(old) = self.synced.take() else { return };
        self.recheck_kinds(windows, regular);
        self.move_repinned(windows, &old);
    }

    /// Each managed window's kind by the rules now: a tile that turns float leaves its tree,
    /// a float that turns tile joins it (`update` puts it in). One the rules now call a popup
    /// keeps its kind, so it stays on its workspace, and one whose kind the user set keeps it.
    fn recheck_kinds(&mut self, windows: &[WinInfo], regular: fn(i32) -> bool) {
        for w in windows {
            let Some(&was) = self.kinds.get(&w.id).filter(|_| !self.by_hand.contains(&w.id)) else {
                continue;
            };
            let kind = self.rules.kind(&facts(w, !regular(w.app.pid)));
            if kind == was || kind == Kind::Popup {
                continue;
            }
            self.kinds.insert(w.id, kind);
            self.untree(w.id);
        }
    }

    /// Every managed window of an app pinned to another workspace than under `old` leaves
    /// its tree and goes to the new one (parked there when that is hidden). A float keeps its
    /// size, centred on the new workspace's screen as `move_display` does, or keeps its frame
    /// when that workspace is hidden. A pin that goes away moves nothing.
    fn move_repinned(&mut self, windows: &[WinInfo], old: &Rules) {
        for w in windows {
            let bundle = w.app.bundle_id.as_deref().unwrap_or_default();
            let Some(ws) = self.rules.pin(bundle).filter(|ws| old.pin(bundle) != Some(*ws)) else { continue };
            if !self.kinds.contains_key(&w.id) || self.ws.workspace_of(w.id) == Some(ws) {
                continue;
            }
            self.untree(w.id);
            self.ws.put(w.id, ws);
            if self.kinds.get(&w.id) != Some(&Kind::Tile)
                && let Some(i) = self.ws.screen_of(ws)
            {
                self.pending.push((w.id, centred(w.frame, self.ws.screens()[i].area)));
            }
        }
    }

    fn untree(&mut self, w: WinId) {
        self.trees.iter_mut().for_each(|t| {
            t.remove(w);
        });
    }
}
