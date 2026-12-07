//! The note forms: **New Note** (`new`) writes a `<title>.md` in the notes folder, and
//! `edit/<name>` reads a note's text into the form and writes it back, renaming the file when
//! the title changes. Both save through `files`, so nothing here touches config or macOS.

use super::{Notes, files};
use crate::core::{Field, Form};

/// Form `new`: a title and a body, written to a new note.
pub(super) const NEW_FORM: &str = "new";
/// Form `edit/<name>`: that note's title and text, written back on submit.
pub(super) const EDIT: &str = "edit/";

impl Notes {
    /// Form `new`, or `edit/<name>` filled with that note's text. `None` for any other name,
    /// and for a note that went away.
    pub(super) fn editor_form(&self, name: &str) -> Option<Form> {
        let (title, note, body) = match name.strip_prefix(EDIT) {
            Some(old) => ("Edit Note", old, files::read(&self.dir, old)?),
            None if name == NEW_FORM => ("New Note", "", String::new()),
            None => return None,
        };
        let fields = vec![
            Field::new("title", "Title").required().value(note).placeholder("Note title"),
            Field::new("body", "Body").multiline().value(body).placeholder("Write the note"),
        ];
        Some(Form { fields, submit_label: "Save Note".into(), ..Form::new("note", name, title) })
    }

    /// Save form `name`: the new note it describes, or the note `edit/<name>` names, whose file
    /// moves when the title changed. The launcher's items are read again, so the note is there
    /// at once.
    pub(super) fn submit_form(&mut self, form: &Form) -> Result<String, String> {
        let field = |key| form.value(key).unwrap_or_default();
        let name = Self::checked(field("title"))?;
        let body = field("body");
        match form.name.strip_prefix(EDIT) {
            Some(old) => files::rewrite(&self.dir, old, &name, body)?,
            None if form.name == NEW_FORM => files::create(&self.dir, &name, body)?,
            None => return Err("note: no such form".into()),
        }
        self.reread();
        Ok(format!("Saved note {name}"))
    }
}
