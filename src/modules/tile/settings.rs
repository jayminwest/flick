//! The `[tile]` table: each workspace's screen pin, app pins, apps that float, and hotkey
//! overrides. Nothing else: no gaps, normalization options or modes.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::rules::Rules;
use super::workspace::{COUNT, Match, Ws};
use crate::config::Section;

#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Workspaces 1 to 8 in order (fewer: the rest have no pin).
    workspaces: Vec<Workspace>,
    /// Bundle id to the workspace its new windows open on.
    pins: BTreeMap<String, usize>,
    /// Bundle ids whose windows float, besides Flick's own and System Settings.
    float: Vec<String>,
    /// Action name to hotkey spec (`keys::bindings`).
    keys: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
struct Workspace {
    /// Screen matches, first found wins: `built-in`, `main`, `secondary`, or part of a
    /// display name. Empty: the workspace shows on the focused screen.
    screens: Vec<String>,
}

/// What `[tile]` sets, checked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub pins: [Vec<Match>; COUNT],
    pub rules: Rules,
    pub keys: BTreeMap<String, String>,
}

/// Read and check `table`.
pub fn parse(table: &Section) -> Result<Config, String> {
    let s: Settings = table.get()?;
    if s.workspaces.len() > COUNT {
        return Err(format!("[tile] workspaces: at most {COUNT}"));
    }
    let mut pins: [Vec<Match>; COUNT] = Default::default();
    for (pin, ws) in pins.iter_mut().zip(&s.workspaces) {
        *pin = ws.screens.iter().map(|m| Match::parse(m)).collect();
    }
    let apps = s
        .pins
        .into_iter()
        .map(|(bundle, n)| match Ws::new(n) {
            Some(ws) => Ok((bundle, ws)),
            None => Err(format!("[tile.pins] {bundle}: expected a workspace 1-{COUNT}")),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Config { pins, rules: Rules::new(apps, s.float), keys: s.keys })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Section {
        crate::config::parse(text).unwrap().section("tile").unwrap().unwrap()
    }

    #[test]
    fn a_table_sets_pins_rules_and_keys() {
        let c = parse(&table(
            "[tile]\nworkspaces = [{ screens = [\"built-in\"] }, {}, { screens = [\"DELL\", \"secondary\"] }]\n\
             float = [\"com.example.float\"]\n\
             [tile.pins]\n\"com.tinyspeck.slackmacgap\" = 5\n\
             [tile.keys]\nws-1 = \"cmd+Digit1\"",
        ))
        .unwrap();
        assert_eq!(c.pins[0], [Match::BuiltIn]);
        assert!(c.pins[1].is_empty() && c.pins[7].is_empty());
        assert_eq!(c.pins[2], [Match::Name("dell".into()), Match::Secondary]);
        assert_eq!(c.rules.pin("com.tinyspeck.slackmacgap"), Ws::new(5));
        assert_eq!(
            c.rules,
            Rules::new(vec![("com.tinyspeck.slackmacgap".into(), Ws::new(5).unwrap())], vec!["com.example.float".into()])
        );
        assert_eq!(c.keys["ws-1"], "cmd+Digit1");
        assert_eq!(parse(&table("")).unwrap(), Config::default());
    }

    #[test]
    fn bad_tables_say_what_is_wrong() {
        let nine = format!("[tile]\nworkspaces = [{}]", ["{}"; 9].join(", "));
        assert_eq!(parse(&table(&nine)).unwrap_err(), "[tile] workspaces: at most 8");
        for n in [0, 9] {
            let text = format!("[tile.pins]\n\"com.example.app\" = {n}");
            assert_eq!(
                parse(&table(&text)).unwrap_err(),
                "[tile.pins] com.example.app: expected a workspace 1-8"
            );
        }
        assert!(parse(&table("[tile]\nworkspaces = 8")).unwrap_err().starts_with("[tile]: invalid type"));
        assert!(parse(&table("[tile]\ngaps = 0")).unwrap_err().starts_with("[tile]: unknown field"));
        crate::config::example::assert_documents::<Settings>("tile");
    }
}
