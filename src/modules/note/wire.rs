//! What `note` reads from and does to the system: the home folder, the clipboard, the app
//! macOS opens a file with, and Finder. `Env::default()` is the real thing; tests swap in
//! plain functions.

use std::path::{Path, PathBuf};

use crate::platform::{pasteboard, workspace};

pub struct Env {
    /// The home folder a leading `~/` expands to.
    pub home: Option<PathBuf>,
    /// The clipboard's text, when it holds some.
    pub clipboard: fn() -> Option<String>,
    /// Open a file in the app macOS picks for it.
    pub open: fn(&Path),
    /// Show a file selected in a Finder window.
    pub reveal: fn(&Path),
}

impl Default for Env {
    fn default() -> Self {
        Env {
            home: dirs::home_dir(),
            clipboard: pasteboard::copied_text,
            open: workspace::open_file,
            reveal: workspace::reveal,
        }
    }
}
