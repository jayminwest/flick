//! Module `note`: plain Markdown notes in a folder, the append that puts copied text at the
//! end of one, and the forms that write and edit a note in the launcher panel. Ids are
//! `note:new` (**New Note**, whose Enter opens form `new`), `note:append` (**Append Clipboard
//! to Note**, which pushes view `append`), `note:open/<name>` (a note in root search, whose
//! Enter opens form `edit/<name>`), `note:to/<name>` (a row of view `append` for a note that
//! exists) and `note:new/<name>` (its row for one that does not). Table `[note]`: `dir`, the
//! folder, default `~/Notes`.

mod editor;
mod files;
#[cfg(test)]
mod tests;
mod wire;

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;

use crate::config::Section;
use crate::core::{
    Action, Cx, Event, Form, Icon, Item, ItemId, ListView, Module, Outcome, unknown_verb,
};
use files::Note;
use wire::Env;

/// The root command: write a new note in form `new`.
const NEW_NOTE: &str = "new";
/// View `append`: pick the note the clipboard goes to.
const APPEND: &str = "append";
/// Root note items: `open/<name>`.
const OPEN: &str = "open/";
/// Rows of view `append` for a note that exists: `to/<name>`.
const TO: &str = "to/";
/// Rows of view `append` for a note that does not exist yet: `new/<name>`.
const NEW: &str = "new/";
/// The word before a note name in root search.
const KEYWORD: &str = "note";

/// Table `[note]`: `dir`, the folder notes live in.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    /// The folder; a leading `~/` is the home folder.
    dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { dir: "~/Notes".into() }
    }
}

pub struct Notes {
    env: Env,
    /// The folder, `~/` expanded.
    dir: PathBuf,
    /// The notes, read when the launcher opens and when view `append` opens, so `items` and
    /// `direct` never touch the disk (a root refresh runs on every keystroke).
    listed: Vec<Note>,
}

impl Default for Notes {
    fn default() -> Self {
        let env = Env::default();
        let dir = files::dir(&Settings::default().dir, env.home.as_deref());
        Notes { env, dir, listed: vec![] }
    }
}

impl Notes {
    /// The root command: write a note in the launcher panel.
    fn new_note_item() -> Item {
        Item {
            subtitle: "Notes".into(),
            accessory: "Command".into(),
            keywords: vec![KEYWORD.into(), "new".into()],
            ..Item::new(
                ItemId::new("note", NEW_NOTE),
                "New Note",
                "Write Note",
                Icon::symbol("square.and.pencil"),
            )
        }
    }

    /// The root command: append the clipboard to a note.
    fn append_item() -> Item {
        Item {
            subtitle: "Notes".into(),
            accessory: "Command".into(),
            keywords: vec![KEYWORD.into(), "clipboard".into()],
            ..Item::new(
                ItemId::new("note", APPEND),
                "Append Clipboard to Note",
                "Choose Note",
                Icon::symbol("note.text"),
            )
        }
    }

    /// The root item of note `note`: Enter reads and edits it.
    fn note_item(note: &Note) -> Item {
        let name = &note.name;
        Item {
            subtitle: "Note".into(),
            keywords: vec![KEYWORD.into()],
            ..Item::new(
                ItemId::new("note", format!("{OPEN}{name}")),
                name.clone(),
                "Edit Note",
                Icon::symbol("doc.plaintext"),
            )
        }
    }

    /// A row of view `append`: append the clipboard to the note `name`.
    fn to_item(name: &str) -> Item {
        Item {
            subtitle: "Note".into(),
            ..Item::new(
                ItemId::new("note", format!("{TO}{name}")),
                name.to_string(),
                "Append",
                Icon::symbol("doc.badge.plus"),
            )
        }
    }

    /// View `append`'s row for a note that does not exist yet.
    fn new_item(name: &str) -> Item {
        Item {
            subtitle: "Note".into(),
            ..Item::new(
                ItemId::new("note", format!("{NEW}{name}")),
                format!("New Note “{name}”"),
                "Create Note",
                Icon::symbol("doc.badge.plus"),
            )
        }
    }

    /// The notes, newest written first.
    fn notes(&self) -> &[Note] {
        &self.listed
    }

    /// Read the folder again.
    fn reread(&mut self) {
        self.listed = files::list(&self.dir);
    }

    /// `raw` as a note name, or the error a bad one gets.
    fn checked(raw: &str) -> Result<String, String> {
        files::name(raw).ok_or_else(|| format!("note: \"{raw}\" is not a note name"))
    }

    /// Open note `name` in the app macOS picks for it.
    fn open_note(&self, name: &str, cx: &mut Cx) -> Outcome {
        let path = files::path(&self.dir, name);
        if !path.is_file() {
            return Outcome::Stay(Some(format!("No note \"{name}\"")));
        }
        cx.hide();
        (self.env.open)(&path);
        Outcome::Hide
    }

    /// Append the clipboard's text to note `name`, creating it when it is new.
    fn append_clipboard(&self, name: &str, cx: &mut Cx) -> Outcome {
        let Some(text) = (self.env.clipboard)() else {
            return Outcome::Stay(Some("Clipboard has no text".into()));
        };
        if text.trim().is_empty() {
            return Outcome::Stay(Some("Clipboard has no text".into()));
        }
        match files::append(&self.dir, name, &text) {
            Ok(()) => {
                cx.hide();
                Outcome::Hide
            }
            Err(e) => Outcome::Stay(Some(e)),
        }
    }

    /// Reveal note `name` in Finder.
    fn reveal_note(&self, name: &str, cx: &mut Cx) -> Outcome {
        cx.hide();
        (self.env.reveal)(&files::path(&self.dir, name));
        Outcome::Hide
    }

    /// `list`, `append <name> <text...>`, `path <name>`.
    fn run_verb(&self, args: &[String]) -> Result<String, String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["list"] => {
                let notes = files::list(&self.dir);
                Ok(notes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join("\n"))
            }
            ["append", name, text @ ..] => {
                let name = Self::checked(name)?;
                let text = text.join(" ");
                if text.trim().is_empty() {
                    return Err("usage: flick note append <name> <text...>".into());
                }
                files::append(&self.dir, &name, &text)?;
                Ok(format!("Appended to {name}"))
            }
            ["append"] => Err("usage: flick note append <name> <text...>".into()),
            ["path", name] => {
                let name = Self::checked(name)?;
                Ok(files::path(&self.dir, &name).display().to_string())
            }
            ["path"] => Err("usage: flick note path <name>".into()),
            _ => Err(unknown_verb("note", args)),
        }
    }
}

impl Module for Notes {
    fn id(&self) -> &'static str {
        "note"
    }

    fn configure(&mut self, table: &Section) -> Result<(), String> {
        let settings = table.get::<Settings>()?;
        if settings.dir.trim().is_empty() {
            return Err("[note]: dir must be a folder".into());
        }
        self.dir = files::dir(&settings.dir, self.env.home.as_deref());
        self.listed = vec![];
        Ok(())
    }

    /// The New Note and append commands, then one item per note.
    fn items(&mut self, _cx: &mut Cx) -> Vec<Item> {
        let mut items = vec![Self::new_note_item(), Self::append_item()];
        items.extend(self.notes().iter().map(Self::note_item));
        items
    }

    /// "note <name>" puts that note first, above the ranked results.
    fn direct(&mut self, cx: &mut Cx) -> Vec<Item> {
        let Some((keyword, rest)) = cx.query.split_once(' ') else { return vec![] };
        if keyword != KEYWORD {
            return vec![];
        }
        let raw = rest.trim();
        self.notes()
            .iter()
            .find(|n| n.name.eq_ignore_ascii_case(raw))
            .map(Self::note_item)
            .into_iter()
            .collect()
    }

    /// View `append`: pick the note the clipboard goes to. Opening it reads the folder again.
    fn open(&mut self, view: &str, _cx: &mut Cx) -> Option<ListView> {
        if view != APPEND {
            return None;
        }
        self.reread();
        Some(ListView {
            placeholder: "Append to which note?…".into(),
            footer: "Append Clipboard  ·  ↵ appends  ·  esc to go back".into(),
            empty: "Type a name for a new note".into(),
            ..ListView::new("note", APPEND)
        })
    }

    fn refresh(&mut self, view: &mut ListView, cx: &mut Cx) {
        if view.name != APPEND {
            return;
        }
        let notes = self.notes();
        let items: Vec<Item> = notes.iter().map(|n| Self::to_item(&n.name)).collect();
        // Bonus keeps newest-written-first order for equal scores.
        let order: HashMap<String, usize> =
            items.iter().enumerate().map(|(i, item)| (item.id.to_string(), i)).collect();
        let bonus = |i: &Item| -(order[i.id.as_str()] as f64) * 1e-3;
        let mut ranked = cx.ranker.rank(cx.query, items, bonus);
        if let Some(name) = files::name(cx.query)
            && !notes.iter().any(|n| n.name.eq_ignore_ascii_case(&name))
        {
            ranked.insert(0, Self::new_item(&name));
        }
        view.items = ranked;
    }

    /// The launcher opened on root search: read the folder for `items` and `direct`.
    fn on_event(&mut self, event: Event, _cx: &mut Cx) -> bool {
        if event == Event::LauncherOpened {
            self.reread();
        }
        false
    }

    /// New Note opens the form that writes a note; Enter on a note opens the form that reads
    /// and rewrites it.
    fn activate(&mut self, id: &ItemId, cx: &mut Cx) -> Outcome {
        let key = id.key();
        if key == NEW_NOTE {
            return Outcome::Form { module: "note", name: editor::NEW_FORM.into() };
        }
        if key == APPEND {
            return Outcome::Push(ListView::new("note", APPEND));
        }
        if let Some(name) = key.strip_prefix(OPEN) {
            if !files::path(&self.dir, name).is_file() {
                return Outcome::Stay(Some(format!("No note \"{name}\"")));
            }
            return Outcome::Form { module: "note", name: format!("{}{name}", editor::EDIT) };
        }
        if let Some(name) = key.strip_prefix(TO).or_else(|| key.strip_prefix(NEW)) {
            return self.append_clipboard(name, cx);
        }
        Outcome::Stay(None)
    }

    fn form(&mut self, name: &str, _cx: &mut Cx) -> Option<Form> {
        self.editor_form(name)
    }

    fn submit(&mut self, form: &Form, _cx: &mut Cx) -> Result<String, String> {
        self.submit_form(form)
    }

    /// ⌘K on a note: **Open in Default App** hands the file to macOS, **Append Clipboard** puts
    /// the clipboard at its end at once, **Reveal in Finder** shows the file.
    fn actions(&mut self, id: &ItemId, _cx: &mut Cx) -> Vec<Action> {
        let Some(name) = id.key().strip_prefix(OPEN) else { return vec![] };
        if !files::path(&self.dir, name).is_file() {
            return vec![];
        }
        vec![
            Action::new("open", "Open in Default App", Icon::symbol("arrow.up.forward.app")),
            Action::new("append", "Append Clipboard", Icon::symbol("doc.badge.plus")),
            Action::new("reveal", "Reveal in Finder", Icon::symbol("folder")),
        ]
    }

    fn act(&mut self, id: &ItemId, key: &str, cx: &mut Cx) -> Outcome {
        let Some(name) = id.key().strip_prefix(OPEN) else { return Outcome::Stay(None) };
        if !files::path(&self.dir, name).is_file() {
            return Outcome::Stay(None);
        }
        match key {
            "open" => self.open_note(name, cx),
            "append" => self.append_clipboard(name, cx),
            "reveal" => self.reveal_note(name, cx),
            _ => Outcome::Stay(None),
        }
    }

    fn command(&mut self, args: &[String], _cx: &mut Cx) -> Result<String, String> {
        self.run_verb(args)
    }

    fn verbs(&self) -> &'static str {
        "note list | note append <name> <text...> | note path <name>"
    }
}
