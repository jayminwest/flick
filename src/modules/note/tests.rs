//! Module tests over a temp notes folder and a fake clipboard: they never read or write the
//! real `~/Notes` or the real pasteboard.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;
use crate::config::parse;
use crate::core::test_cx;

thread_local! {
    static CLIPBOARD: RefCell<Option<String>> = const { RefCell::new(None) };
    static OPENED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static REVEALED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn clipboard() -> Option<String> {
    CLIPBOARD.with(|c| c.borrow().clone())
}

/// What the clipboard holds for the next append.
fn copied(text: Option<&str>) {
    CLIPBOARD.with(|c| *c.borrow_mut() = text.map(str::to_string));
}

fn opened() -> Vec<PathBuf> {
    OPENED.with(|o| o.borrow_mut().clone())
}

fn revealed() -> Vec<PathBuf> {
    REVEALED.with(|r| r.borrow_mut().clone())
}

fn forget_calls() {
    OPENED.with(|o| o.borrow_mut().clear());
    REVEALED.with(|r| r.borrow_mut().clear());
}

/// A fresh temp notes folder; each test gets its own.
fn folder() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flick-note-{}-{n}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// What note `name` in `dir` holds.
fn content(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(files::path(dir, name)).unwrap()
}

/// A module on the folder `dir` names, over a fake home folder.
fn configured(dir: &str) -> Notes {
    let config = format!("[note]\ndir = \"{dir}\"");
    let mut m = Notes {
        env: Env {
            home: Some(PathBuf::from("/Users/me")),
            clipboard,
            open: |path| OPENED.with(|o| o.borrow_mut().push(path.to_path_buf())),
            reveal: |path| REVEALED.with(|r| r.borrow_mut().push(path.to_path_buf())),
        },
        dir: PathBuf::new(),
        listed: vec![],
    };
    let table = parse(&config).unwrap().section("note").unwrap().unwrap();
    m.configure(&table).unwrap();
    m
}

/// A module on the temp folder `dir`.
fn notes(dir: &Path) -> Notes {
    configured(&dir.display().to_string())
}

/// Form `name` with its fields set to `values`, in field order.
fn form_with(m: &mut Notes, name: &str, values: &[&str]) -> Form {
    let mut form = test_cx("", |cx| m.form(name, cx)).unwrap();
    for (i, value) in values.iter().enumerate() {
        form.set_value(i, *value);
    }
    form
}

/// The rows of view `append` for `query`.
fn rows(m: &mut Notes, query: &str) -> Vec<Item> {
    test_cx(query, |cx| {
        let mut view = m.open(APPEND, cx).unwrap();
        m.refresh(&mut view, cx);
        view.items
    })
}

/// The launcher opened on root search: the module reads the folder for `items` and `direct`.
fn launch(m: &mut Notes) {
    test_cx("", |cx| m.on_event(Event::LauncherOpened, cx));
}

fn ids(items: &[Item]) -> Vec<String> {
    items.iter().map(|i| i.id.to_string()).collect()
}

#[test]
fn names_keep_letters_digits_spaces_dashes_and_underscores() {
    assert_eq!(files::name("  Ideas  ").as_deref(), Some("Ideas"));
    assert_eq!(files::name("my note-2_ok").as_deref(), Some("my note-2_ok"));
    // `.` and `!` are not kept; a dot is only refused at the start.
    assert_eq!(files::name("a.b!").as_deref(), Some("ab"));
    let long = "x".repeat(80);
    assert_eq!(files::name(&long).map(|n| n.chars().count()), Some(files::NAME_MAX));
    for bad in ["", "   ", "a/b", "notes/", ".secret", "!?!"] {
        assert_eq!(files::name(bad), None, "{bad:?}");
    }
}

#[test]
fn the_folder_is_the_setting_with_a_leading_home() {
    let home = Path::new("/Users/me");
    assert_eq!(files::dir(" ~/Notes ", Some(home)), home.join("Notes"));
    assert_eq!(files::dir("~", Some(home)), home.to_path_buf());
    assert_eq!(files::dir("/tmp/notes", Some(home)), PathBuf::from("/tmp/notes"));
    assert_eq!(files::dir("~/Notes", None), PathBuf::from("~/Notes"));
    assert_eq!(files::dir("~other/n", Some(home)), PathBuf::from("~other/n"));
    // The default folder is `~/Notes`, expanded with the home folder at registration.
    assert!(Notes::default().dir.ends_with("Notes"));
    assert_eq!(configured("~/Notes").dir, home.join("Notes"));
}

#[test]
fn an_empty_folder_is_a_config_error() {
    let table = parse("[note]\ndir = \" \"").unwrap().section("note").unwrap().unwrap();
    let mut m = Notes::default();
    assert_eq!(m.configure(&table).unwrap_err(), "[note]: dir must be a folder");
}

#[test]
fn notes_list_newest_first_and_skip_other_files() {
    let dir = folder();
    assert!(files::list(&dir).is_empty());
    std::fs::create_dir_all(&dir).unwrap();
    write(&files::path(&dir, "Older"), "one\n");
    std::thread::sleep(Duration::from_millis(10));
    write(&files::path(&dir, "Newer"), "two\n");
    write(&dir.join("skip.txt"), "not a note");
    write(&dir.join(".hidden.md"), "hidden");
    std::fs::create_dir_all(dir.join("Folder.md")).unwrap();
    let names: Vec<String> = files::list(&dir).into_iter().map(|n| n.name).collect();
    assert_eq!(names, ["Newer", "Older"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_append_rule_leaves_a_blank_line_between() {
    assert_eq!(files::appended("", "new"), "new\n");
    assert_eq!(files::appended("\n\n", "new"), "new\n");
    assert_eq!(files::appended("old", "new"), "old\n\nnew\n");
    assert_eq!(files::appended("old\n", "new"), "old\n\nnew\n");
    assert_eq!(files::appended("old\n\n", "new"), "old\n\nnew\n");
    // A pasted text keeps its lines and loses the newline the clipboard adds.
    assert_eq!(files::appended("old\n", "a\nb\n"), "old\n\na\nb\n");
}

#[test]
fn appending_creates_the_folder_and_the_note() {
    let dir = folder();
    assert!(files::append(&dir, "Ideas", "first").is_ok());
    assert_eq!(content(&dir, "Ideas"), "first\n");
    assert!(files::append(&dir, "Ideas", "second").is_ok());
    assert_eq!(content(&dir, "Ideas"), "first\n\nsecond\n");
    // A note whose file lost its trailing newline gains one, then the blank line.
    write(&files::path(&dir, "Raw"), "no newline");
    assert!(files::append(&dir, "Raw", "more").is_ok());
    assert_eq!(content(&dir, "Raw"), "no newline\n\nmore\n");
    // A name that could leave the folder never reaches the disk.
    assert_eq!(
        files::append(&dir, "../escape", "x").unwrap_err(),
        "note: \"../escape\" is not a note name"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn root_items_are_the_new_and_append_commands_and_the_notes() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    // A root refresh reads no disk: the folder is read when the launcher opens.
    assert_eq!(ids(&test_cx("", |cx| m.items(cx))), ["note:new", "note:append"]);
    launch(&mut m);
    let items = test_cx("", |cx| m.items(cx));
    assert_eq!(ids(&items), ["note:new", "note:append", "note:open/Ideas"]);
    assert_eq!(items[0].title, "New Note");
    assert_eq!(&*items[0].verb, "Write Note");
    assert_eq!(items[0].keywords, ["note", "new"]);
    assert_eq!((items[0].subtitle.as_str(), items[0].accessory.as_str()), ("Notes", "Command"));
    assert_eq!(items[1].title, "Append Clipboard to Note");
    assert_eq!((items[1].subtitle.as_str(), items[1].accessory.as_str()), ("Notes", "Command"));
    assert_eq!((items[2].title.as_str(), items[2].subtitle.as_str()), ("Ideas", "Note"));
    assert_eq!(&*items[2].verb, "Edit Note");
    assert_eq!(items[2].keywords, ["note"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn note_and_a_name_puts_the_note_first() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    launch(&mut m);
    // "note <name>" puts a note first, above the ranked results.
    let direct = test_cx("note ideas", |cx| m.direct(cx));
    assert_eq!(ids(&direct), ["note:open/Ideas"]);
    assert_eq!(ids(&test_cx("note IDEAS", |cx| m.direct(cx))), ["note:open/Ideas"]);
    assert!(test_cx("note nope", |cx| m.direct(cx)).is_empty());
    assert!(test_cx("note", |cx| m.direct(cx)).is_empty());
    assert!(test_cx("ideas", |cx| m.direct(cx)).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_append_view_lists_notes_and_offers_a_new_one() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    test_cx("", |cx| {
        let view = m.open(APPEND, cx).unwrap();
        assert_eq!(view.placeholder, "Append to which note?…");
        assert_eq!(view.empty, "Type a name for a new note");
    });
    assert_eq!(ids(&rows(&mut m, "")), ["note:to/Ideas"]);
    // A note that exists appends to it: no new-note row.
    assert_eq!(ids(&rows(&mut m, "ideas")), ["note:to/Ideas"]);
    // An unknown valid name gets the first row, and only it.
    assert_eq!(ids(&rows(&mut m, "Trip")), ["note:new/Trip"]);
    let new = rows(&mut m, "  Trip  ");
    assert_eq!(new[0].title, "New Note “Trip”");
    assert_eq!((new[0].subtitle.as_str(), &*new[0].verb), ("Note", "Create Note"));
    // A name that is a prefix of an existing note comes before it.
    write(&files::path(&dir, "Trip plans"), "old\n");
    assert_eq!(ids(&rows(&mut m, "Trip")), ["note:new/Trip", "note:to/Trip plans"]);
    // A name that is not a note name offers no new note.
    assert!(rows(&mut m, "a/b").is_empty());
    assert!(rows(&mut m, ".secret").is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn enter_on_a_note_opens_the_form_that_reads_it() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    forget_calls();
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", "open/Ideas"), cx));
    assert!(matches!(out, Outcome::Form { module: "note", name } if name == "edit/Ideas"));
    // Enter no longer hands the file to another app.
    assert!(opened().is_empty());
    // A note whose file went away says so and stays.
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", "open/Gone"), cx));
    assert!(matches!(out, Outcome::Stay(Some(s)) if s == "No note \"Gone\""));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_commands_open_their_form_and_view() {
    let dir = folder();
    let mut m = notes(&dir);
    // New Note opens the form that writes one.
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", NEW_NOTE), cx));
    assert!(matches!(out, Outcome::Form { module: "note", name } if name == NEW_NOTE));
    // The append command pushes the view.
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", APPEND), cx));
    assert!(matches!(out, Outcome::Push(view) if view.is("note", APPEND)));
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", "other"), cx));
    assert!(matches!(out, Outcome::Stay(None)));
}

#[test]
fn the_new_note_form_has_a_title_and_a_body() {
    let dir = folder();
    let mut m = notes(&dir);
    let form = test_cx("", |cx| m.form("new", cx)).unwrap();
    let keys: Vec<&str> = form.fields.iter().map(|f| &*f.key).collect();
    assert_eq!(keys, ["title", "body"]);
    assert_eq!((form.title.as_str(), form.submit_label.as_str()), ("New Note", "Save Note"));
    assert_eq!(form.submit_hint(), "Save Note  ⌘↵");
    assert!(form.fields[0].required && !form.fields[0].multiline);
    assert!(form.fields[1].multiline && !form.fields[1].required);
    assert_eq!(form.fields[0].placeholder, "Note title");
    assert_eq!(form.fields[1].placeholder, "Write the note");
    assert_eq!(form.value("title"), Some(""));
    assert!(test_cx("", |cx| m.form("other", cx)).is_none());
}

#[test]
fn the_new_note_form_writes_a_note() {
    let dir = folder();
    let mut m = notes(&dir);
    // Submitting writes <title>.md with the body, making the folder.
    let form = form_with(&mut m, "new", &[" Ideas ", "first line\nsecond line\n"]);
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap(), "Saved note Ideas");
    assert_eq!(content(&dir, "Ideas"), "first line\nsecond line\n");
    // The note is a root item at once, without the launcher opening again.
    assert_eq!(ids(&test_cx("", |cx| m.items(cx))), ["note:new", "note:append", "note:open/Ideas"]);
    // An empty body is a note with no text.
    let form = form_with(&mut m, "new", &["Blank", ""]);
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap(), "Saved note Blank");
    assert_eq!(content(&dir, "Blank"), "");
    // A name a note already has is refused, and the file keeps its text.
    let form = form_with(&mut m, "new", &["Ideas", "clobber"]);
    assert_eq!(
        test_cx("", |cx| m.submit(&form, cx)).unwrap_err(),
        "A note named \"Ideas\" already exists"
    );
    assert_eq!(content(&dir, "Ideas"), "first line\nsecond line\n");
    // A title that is not a note name never reaches the disk.
    let form = form_with(&mut m, "new", &["a/b", "x"]);
    assert_eq!(
        test_cx("", |cx| m.submit(&form, cx)).unwrap_err(),
        "note: \"a/b\" is not a note name"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_edit_form_rewrites_and_renames_the_note() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "one\ntwo\n");
    write(&files::path(&dir, "Plans"), "plans\n");
    let mut m = notes(&dir);
    let form = test_cx("", |cx| m.form("edit/Ideas", cx)).unwrap();
    assert_eq!((form.title.as_str(), form.submit_label.as_str()), ("Edit Note", "Save Note"));
    assert_eq!((form.value("title"), form.value("body")), (Some("Ideas"), Some("one\ntwo\n")));
    // The body is written back to the same file.
    let form = form_with(&mut m, "edit/Ideas", &["Ideas", "one\nthree\n"]);
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap(), "Saved note Ideas");
    assert_eq!(content(&dir, "Ideas"), "one\nthree\n");
    // A new, free title moves the file and keeps its text.
    let form = form_with(&mut m, "edit/Ideas", &["  Trip  ", "one\nthree\n"]);
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap(), "Saved note Trip");
    assert_eq!(content(&dir, "Trip"), "one\nthree\n");
    assert!(!files::path(&dir, "Ideas").exists());
    // A title another note has is refused: nothing is moved or written.
    let form = form_with(&mut m, "edit/Trip", &["Plans", "clobber"]);
    assert_eq!(
        test_cx("", |cx| m.submit(&form, cx)).unwrap_err(),
        "A note named \"Plans\" already exists"
    );
    assert_eq!(content(&dir, "Plans"), "plans\n");
    assert_eq!(content(&dir, "Trip"), "one\nthree\n");
    // A title that only changes the case is the same file, so it is written, not refused.
    let form = form_with(&mut m, "edit/Trip", &["trip", "case"]);
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap(), "Saved note trip");
    assert_eq!(files::read(&dir, "trip").as_deref(), Some("case"));
    // A note that went away while its form was open is refused, and one that is gone has none.
    let form = test_cx("", |cx| m.form("edit/Plans", cx)).unwrap();
    std::fs::remove_file(files::path(&dir, "Plans")).unwrap();
    assert_eq!(test_cx("", |cx| m.submit(&form, cx)).unwrap_err(), "No note \"Plans\"");
    assert!(test_cx("", |cx| m.form("edit/Plans", cx)).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn appending_writes_the_clipboard_to_the_note() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    copied(Some("copied text"));
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", "to/Ideas"), cx));
    assert!(matches!(out, Outcome::Hide));
    assert_eq!(content(&dir, "Ideas"), "old\n\ncopied text\n");
    // A new note's row creates the file.
    let out = test_cx("", |cx| m.activate(&ItemId::new("note", "new/Fresh"), cx));
    assert!(matches!(out, Outcome::Hide));
    assert_eq!(content(&dir, "Fresh"), "copied text\n");
    // No text: nothing is written and the launcher stays.
    for none in [None, Some("   ")] {
        copied(none);
        let out = test_cx("", |cx| m.activate(&ItemId::new("note", "to/Ideas"), cx));
        assert!(matches!(out, Outcome::Stay(Some(s)) if s == "Clipboard has no text"));
    }
    assert_eq!(content(&dir, "Ideas"), "old\n\ncopied text\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_note_actions_open_append_and_reveal_the_file() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    forget_calls();
    copied(Some("more"));
    let id = ItemId::new("note", "open/Ideas");
    let actions = test_cx("", |cx| m.actions(&id, cx));
    let keys: Vec<&str> = actions.iter().map(|a| &*a.key).collect();
    let titles: Vec<&str> = actions.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(keys, ["open", "append", "reveal"]);
    assert_eq!(titles, ["Open in Default App", "Append Clipboard", "Reveal in Finder"]);
    // Open in Default App is what Enter used to do: the file goes to the app macOS picks.
    let out = test_cx("", |cx| m.act(&id, "open", cx));
    assert!(matches!(out, Outcome::Hide));
    assert_eq!(opened(), [files::path(&dir, "Ideas")]);
    let out = test_cx("", |cx| m.act(&id, "append", cx));
    assert!(matches!(out, Outcome::Hide));
    assert_eq!(content(&dir, "Ideas"), "old\n\nmore\n");
    let out = test_cx("", |cx| m.act(&id, "reveal", cx));
    assert!(matches!(out, Outcome::Hide));
    assert_eq!(revealed(), [files::path(&dir, "Ideas")]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_gone_note_and_an_unknown_action_do_nothing() {
    let dir = folder();
    write(&files::path(&dir, "Ideas"), "old\n");
    let mut m = notes(&dir);
    let id = ItemId::new("note", "open/Ideas");
    // A note that is gone offers nothing, and an unknown action does nothing.
    let gone = ItemId::new("note", "open/Gone");
    assert!(test_cx("", |cx| m.actions(&gone, cx)).is_empty());
    assert!(matches!(test_cx("", |cx| m.act(&gone, "append", cx)), Outcome::Stay(None)));
    assert!(matches!(test_cx("", |cx| m.act(&id, "delete", cx)), Outcome::Stay(None)));
    assert!(test_cx("", |cx| m.actions(&ItemId::new("note", APPEND), cx)).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_verbs_list_append_and_name_a_path() {
    let dir = folder();
    write(&files::path(&dir, "Older"), "one\n");
    std::thread::sleep(Duration::from_millis(10));
    write(&files::path(&dir, "Newer"), "two\n");
    let mut m = notes(&dir);
    let run = |m: &mut Notes, words: &[&str]| {
        let args: Vec<String> = words.iter().map(|w| (*w).to_string()).collect();
        test_cx("", |cx| m.command(&args, cx))
    };
    assert_eq!(run(&mut m, &["list"]).unwrap(), "Newer\nOlder");
    assert_eq!(run(&mut m, &["append", "Older", "one", "more"]).unwrap(), "Appended to Older");
    assert_eq!(content(&dir, "Older"), "one\n\none more\n");
    let path = files::path(&dir, "Older").display().to_string();
    assert_eq!(run(&mut m, &["path", "Older"]).unwrap(), path);
    let usage = "usage: flick note append <name> <text...>";
    assert_eq!(run(&mut m, &["append", "Older"]).unwrap_err(), usage);
    assert_eq!(run(&mut m, &["append"]).unwrap_err(), usage);
    let bad = "note: \"a/b\" is not a note name";
    assert_eq!(run(&mut m, &["append", "a/b", "x"]).unwrap_err(), bad);
    assert_eq!(run(&mut m, &["path"]).unwrap_err(), "usage: flick note path <name>");
    assert_eq!(run(&mut m, &["path", "a/b"]).unwrap_err(), bad);
    assert_eq!(run(&mut m, &["nope"]).unwrap_err(), "note: unknown command \"nope\"");
    assert_eq!(run(&mut m, &[]).unwrap_err(), "note: missing command");
    assert_eq!(m.verbs(), "note list | note append <name> <text...> | note path <name>");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_example_config_lists_every_key() {
    crate::config::example::assert_documents::<Settings>("note");
}
