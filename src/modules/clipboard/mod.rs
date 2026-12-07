//! Module `clip`: records copied text, shows the clipboard history view and pastes a clip.
//! Ids are `clip:<row id>`.

pub(super) mod store;

use std::collections::HashMap;

use crate::core::{Action, Cx, Event, Icon, Item, ItemId, ListView, Module, Outcome, unknown_verb};
use crate::platform::{ax, pasteboard, timer};
use crate::core::store::now;
use store::{Clips, MIGRATIONS};

pub struct Clipboard;

fn relative_time(ts: i64) -> String {
    let secs = (now() - ts).max(0);
    match secs {
        0..60 => "Just now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86_400 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

/// Put `text` on the pasteboard. A unit test would clobber the real clipboard, so there it
/// does nothing (the tests pin the outcome, not the pasteboard).
fn copy_to_pasteboard(text: &str) {
    if !cfg!(test) {
        pasteboard::set_text(text);
    }
}

impl Module for Clipboard {
    fn id(&self) -> &'static str {
        "clip"
    }

    fn migrations(&self) -> &'static [&'static str] {
        MIGRATIONS
    }

    /// View `history`.
    fn open(&mut self, view: &str, _cx: &mut Cx) -> Option<ListView> {
        (view == "history").then(|| ListView {
            placeholder: "Search clipboard history…".into(),
            footer: "Clipboard History  ·  esc to go back".into(),
            ..ListView::new("clip", view)
        })
    }

    fn refresh(&mut self, view: &mut ListView, cx: &mut Cx) {
        let items: Vec<Item> = cx
            .store
            .clips()
            .iter()
            .map(|c| {
                let mut lines = c.text.trim().lines();
                let first: String = lines.next().unwrap_or("").trim().chars().take(100).collect();
                let more = lines.count();
                Item {
                    subtitle: if more > 0 { format!("+{more} lines") } else { String::new() },
                    accessory: relative_time(c.ts),
                    keywords: vec![c.text.chars().take(2000).collect()],
                    ..Item::new(ItemId::new("clip", c.id), first, "Paste", Icon::symbol("doc.text"))
                }
            })
            .collect();
        // Bonus keeps newest-first order for equal scores.
        let order: HashMap<String, usize> =
            items.iter().enumerate().map(|(i, item)| (item.id.to_string(), i)).collect();
        view.items = cx.ranker.rank(cx.query, items, |i| -(order[i.id.as_str()] as f64) * 1e-3);
        view.empty =
            if cx.query.is_empty() { "Clipboard history is empty" } else { "No Results" }.into();
    }

    fn activate(&mut self, id: &ItemId, cx: &mut Cx) -> Outcome {
        let Some(text) = id.key().parse().ok().and_then(|id| cx.store.clip_text(id)) else {
            return Outcome::Stay(None);
        };
        copy_to_pasteboard(&text);
        cx.hide();
        // Give focus a moment to return to the previous app, then paste there.
        if ax::ensure_trusted() {
            timer::after(0.08, ax::send_paste);
        }
        Outcome::Hide
    }

    /// ⌘K on a clip: **Append to Note…** puts the clip on the pasteboard and pushes the note
    /// module's `append` view (by name: the modules never import each other), and **Delete
    /// from History** takes it out of the history, e.g. a secret that was copied.
    fn actions(&mut self, id: &ItemId, cx: &mut Cx) -> Vec<Action> {
        let exists = id.key().parse::<i64>().is_ok_and(|n| cx.store.clip_text(n).is_some());
        if !exists {
            return vec![];
        }
        vec![
            Action::new("append-note", "Append to Note…", Icon::symbol("note.text")),
            Action::new("delete", "Delete from History", Icon::symbol("trash")),
        ]
    }

    fn act(&mut self, id: &ItemId, key: &str, cx: &mut Cx) -> Outcome {
        let clip = id.key().parse::<i64>().ok();
        match (key, clip) {
            // The note module reads the pasteboard: a clip's text reaches a note without the
            // two modules knowing each other.
            ("append-note", Some(clip)) => match cx.store.clip_text(clip) {
                Some(text) => {
                    copy_to_pasteboard(&text);
                    Outcome::Push(ListView::new("note", "append"))
                }
                None => Outcome::Stay(None),
            },
            ("delete", Some(clip)) if cx.store.delete_clip(clip) => {
                Outcome::Stay(Some("Clip deleted".into()))
            }
            _ => Outcome::Stay(None),
        }
    }

    /// Record new clipboard text. Skips content that password managers mark as concealed or
    /// transient.
    fn on_event(&mut self, event: Event, cx: &mut Cx) -> bool {
        if event != Event::PasteboardChanged {
            return false;
        }
        let Some(text) = pasteboard::copied_text() else { return false };
        cx.store.add_clip(&text);
        true
    }

    fn verbs(&self) -> &'static str {
        "clip list | clip get <id> | clip delete <id>"
    }

    /// `list`: `<id>\t<first line>`, newest first. `get <id>`: that clip's full text.
    /// `delete <id>`: remove that clip from the history.
    fn command(&mut self, args: &[String], cx: &mut Cx) -> Result<String, String> {
        match args {
            [verb] if verb == "list" => Ok(cx
                .store
                .clips()
                .iter()
                .map(|c| format!("{}\t{}", c.id, c.text.trim().lines().next().unwrap_or("")))
                .collect::<Vec<_>>()
                .join("\n")),
            [verb, id] if verb == "get" => id
                .parse()
                .ok()
                .and_then(|id| cx.store.clip_text(id))
                .ok_or_else(|| format!("clip: no clip {id}")),
            [verb, id] if verb == "delete" => match id.parse::<i64>() {
                Ok(clip) if cx.store.delete_clip(clip) => Ok(format!("Deleted clip {clip}")),
                _ => Err(format!("clip: no clip {id}")),
            },
            _ => Err(unknown_verb("clip", args)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::test_cx;

    #[test]
    fn commands_list_and_get_clips() {
        test_cx("", |cx| {
            cx.store.migrate("clip", MIGRATIONS).unwrap();
            cx.store.add_clip("one\nmore");
            cx.store.add_clip("two");
            let mut run = |w: &[&str]| {
                Clipboard.command(&w.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(), cx)
            };
            let list = run(&["list"]).unwrap();
            assert_eq!(
                list.lines().map(|l| l.split('\t').nth(1).unwrap()).collect::<Vec<_>>(),
                ["two", "one"]
            );
            let id = list.lines().nth(1).unwrap().split('\t').next().unwrap().to_string();
            assert_eq!(run(&["get", &id]).unwrap(), "one\nmore");
            assert_eq!(run(&["get", "x"]).unwrap_err(), "clip: no clip x");
            assert_eq!(run(&["paste"]).unwrap_err(), "clip: unknown command \"paste\"");
        });
    }

    #[test]
    fn commands_delete_a_clip() {
        test_cx("", |cx| {
            cx.store.migrate("clip", MIGRATIONS).unwrap();
            cx.store.add_clip("one");
            cx.store.add_clip("secret");
            let id = cx.store.clips()[0].id.to_string();
            let args = |id: &str| vec!["delete".to_string(), id.to_string()];
            assert_eq!(Clipboard.command(&args(&id), cx).unwrap(), format!("Deleted clip {id}"));
            assert_eq!(
                Clipboard.command(&args(&id), cx).unwrap_err(),
                format!("clip: no clip {id}")
            );
            assert_eq!(Clipboard.command(&args("x"), cx).unwrap_err(), "clip: no clip x");
            let left = cx.store.clips();
            assert_eq!(left.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["one"]);
        });
    }

    #[test]
    fn actions_delete_a_clip_from_the_history() {
        test_cx("", |cx| {
            cx.store.migrate("clip", MIGRATIONS).unwrap();
            cx.store.add_clip("secret");
            let item = ItemId::new("clip", cx.store.clips()[0].id);
            let actions = Clipboard.actions(&item, cx);
            assert_eq!(actions.len(), 2);
            let keys: Vec<&str> = actions.iter().map(|a| &*a.key).collect();
            let titles: Vec<&str> = actions.iter().map(|a| a.title.as_str()).collect();
            assert_eq!(keys, ["append-note", "delete"]);
            assert_eq!(titles, ["Append to Note…", "Delete from History"]);
            assert!(matches!(
                Clipboard.act(&item, "delete", cx),
                Outcome::Stay(Some(s)) if s == "Clip deleted"
            ));
            assert!(cx.store.clips().is_empty());
            // The item is gone, so it offers no action and nothing to delete.
            assert!(Clipboard.actions(&item, cx).is_empty());
            assert!(matches!(Clipboard.act(&item, "delete", cx), Outcome::Stay(None)));
            assert!(matches!(Clipboard.act(&item, "paste", cx), Outcome::Stay(None)));
        });
    }

    #[test]
    fn append_to_note_pushes_the_note_modules_view() {
        test_cx("", |cx| {
            cx.store.migrate("clip", MIGRATIONS).unwrap();
            cx.store.add_clip("text to keep");
            let item = ItemId::new("clip", cx.store.clips()[0].id);
            // The clip goes on the pasteboard and the note module's `append` view opens: the
            // two modules meet through the view name, never an import.
            let out = Clipboard.act(&item, "append-note", cx);
            assert!(matches!(out, Outcome::Push(view) if view.is("note", "append")));
            // A clip that is gone pushes nothing.
            cx.store.delete_clip(cx.store.clips()[0].id);
            assert!(matches!(Clipboard.act(&item, "append-note", cx), Outcome::Stay(None)));
        });
    }
}
