//! The note folder: names, paths, the list and the append. Pure: every function takes the
//! folder as a `&Path`, so tests use a temp dir and nothing here reads config or macOS.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Longest note name, in characters.
pub const NAME_MAX: usize = 64;
/// The extension of a note file.
const EXT: &str = "md";

/// A note in the folder: its name (the file stem) and when it was last written.
pub struct Note {
    pub name: String,
    pub modified: SystemTime,
}

/// `name` as a note name: letters, digits, spaces, `-` and `_`, trimmed, at most
/// [`NAME_MAX`] characters. `None` when nothing is left, or for a name with `/` or a leading
/// `.` (it would leave the folder or hide the file).
pub fn name(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.starts_with('.') || raw.contains('/') {
        return None;
    }
    let kept: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(*c, ' ' | '-' | '_'))
        .collect();
    let kept: String = kept.trim().chars().take(NAME_MAX).collect();
    let kept = kept.trim_end();
    (!kept.is_empty()).then(|| kept.to_string())
}

/// The folder `raw` names, a leading `~/` under `home` (unchanged without one).
pub fn dir(raw: &str, home: Option<&Path>) -> PathBuf {
    let raw = raw.trim();
    match (raw.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(raw),
    }
}

/// The file of note `name` in `dir`.
pub fn path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXT}"))
}

/// The notes in `dir`, newest written first (ties by name). A missing folder lists none.
pub fn list(dir: &Path) -> Vec<Note> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    let mut notes: Vec<Note> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some(EXT) {
                return None;
            }
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_string();
            if name.is_empty() || name.starts_with('.') {
                return None;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some(Note { name, modified })
        })
        .collect();
    notes.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    notes
}

/// Append `text` to note `name`, creating the folder and the file when they are missing.
/// `name` must be one [`name`] returned: a name that could leave the folder or hide the file
/// is refused.
pub fn append(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    check(name)?;
    let file = path(dir, name);
    fs::create_dir_all(dir).map_err(|e| format!("note: cannot make the notes folder: {e}"))?;
    let old = match fs::read_to_string(&file) {
        Ok(old) => old,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("note: cannot read {name}: {e}")),
    };
    fs::write(&file, appended(&old, text)).map_err(|e| format!("note: cannot write {name}: {e}"))
}

/// `old` with `text` appended: a blank line between them, then `text` and one newline. A
/// missing or blank `old` leaves no blank line before the first text.
pub fn appended(old: &str, text: &str) -> String {
    let text = text.trim_end();
    let old = old.trim_end_matches('\n');
    if old.is_empty() {
        return format!("{text}\n");
    }
    format!("{old}\n\n{text}\n")
}

/// The text of note `name`, or `None` when there is no such note.
pub fn read(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(path(dir, name)).ok()
}

/// Write `text` as the whole of note `name`, replacing the file that is there. The folder is
/// made when it is missing. `name` must be one [`name`] returned.
pub fn write(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    check(name)?;
    fs::create_dir_all(dir).map_err(|e| format!("note: cannot make the notes folder: {e}"))?;
    fs::write(path(dir, name), text).map_err(|e| format!("note: cannot write {name}: {e}"))
}

/// Create note `name` with `text`. A note of that name that is already there is left alone
/// and refused.
pub fn create(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    if path(dir, name).is_file() {
        return Err(exists(name));
    }
    write(dir, name, text)
}

/// Give note `old` the name `new` and the text `text`. A new name another note has is refused
/// before anything is written; a name that only changes case is the same file, so it is not
/// refused.
pub fn rewrite(dir: &Path, old: &str, new: &str, text: &str) -> Result<(), String> {
    check(old)?;
    check(new)?;
    let file = path(dir, old);
    if !file.is_file() {
        return Err(format!("No note \"{old}\""));
    }
    if new != old {
        let target = path(dir, new);
        if target.is_file() && !new.eq_ignore_ascii_case(old) {
            return Err(exists(new));
        }
        fs::rename(&file, &target).map_err(|e| format!("note: cannot rename {old}: {e}"))?;
    }
    write(dir, new, text)
}

/// `name` as a note name, or the error a name that could leave the folder or hide the file
/// gets.
fn check(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.starts_with('.') || name.contains('/') {
        return Err(format!("note: \"{name}\" is not a note name"));
    }
    Ok(())
}

/// The error a note name that another note already has gets.
fn exists(name: &str) -> String {
    format!("A note named \"{name}\" already exists")
}
