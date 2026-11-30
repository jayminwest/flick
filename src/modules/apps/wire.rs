//! What the `app` module does on the system: start an app launch through `platform::workspace`,
//! on a later main-queue turn. `REAL` is the real thing; tests use a stub, so no test opens an
//! app.

use std::path::Path;

use crate::platform::{events, workspace};

/// The macOS calls `Apps` makes: `REAL` in the app, a stub in tests.
#[derive(Clone, Copy)]
pub struct Sys {
    /// Open the file or app bundle at `path`: `workspace::open_file` takes the request and
    /// returns, and `NSWorkspace` answers it asynchronously (a downloaded app's Gatekeeper
    /// prompt waits for the user, not for Flick).
    pub open: fn(&Path),
    /// Run a job on the main queue after the current call returns (`events::on_main`).
    pub later: fn(Box<dyn FnOnce() + Send>),
}

pub static REAL: Sys = Sys { open: workspace::open_file, later: |job| events::on_main(job) };
