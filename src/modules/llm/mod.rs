//! Module `llm`: chat with OpenAI-compatible model servers (mlx-serve, ollama) on the
//! tailnet (plan pl-0696, parent flick-6519): settings and the pure wire (flick-9f17), the
//! curl transport and `llm ping|models` (flick-633e), the chat (flick-6a0d). Never imports
//! the `message` module's chat.
//!
//! - `settings.rs`: `[llm]` and `[[llm.servers]]` (`name`, `url`, `api_key`). With no server the module runs nothing.
//! - `openai.rs`: the chat request body, the SSE event reader, error bodies, `/v1/models`.
//! - `transport.rs`: one curl per call, body on stdin, never prompt text in argv; an
//!   `api_key` goes in a 0600 curl config file that `keyfile.rs` writes and removes.
//! - `io.rs`: the threads: model lists, streamed replies into an inbox, cancel, watchdog.
//! - `chat.rs`: the chat window (surface "llm"): summon, send, stream, stop, history;
//!   `view.rs` draws it, pure; `store.rs` keeps it (`llm_threads`, `llm_messages`, and the
//!   model pick in `llm_pick`); `context.rs` trims what a prompt sends to `context_chars`.
//! - `views.rs`: the root item `llm:chat` (only with a server), the `models` picker and the
//!   `threads` list (with Delete Chat).
//!
//! `flick llm ping [server]` and `flick llm models [server] [--json]` fetch a server's
//! `/v1/models`, waiting at most `ASK_WAIT`. Every `llm` verb is denied over the network
//! (`NET_DENIED`): they make this Mac send requests.
//!
//! Nothing here logs prompts or replies; errors carry at most 200 characters of a server's
//! error message.

mod chat;
mod context;
mod io;
mod keyfile;
mod openai;
mod report;
mod settings;
mod store;
#[cfg(test)]
mod testkit;
mod transport;
mod view;
mod views;
mod wire;

use std::sync::Arc;
use std::time::Duration;

use crate::config::Section;
use crate::core::{Action, Binding, Cx, Event, Item, ItemId, ListView, Module, Outcome, unknown_verb};
use io::{Hooks, Models, Shared};
use settings::Settings;

pub const ID: &str = "llm";

/// How long `llm ping|models` waits for the list: curl's budget plus spawn.
const ASK_WAIT: Duration = Duration::from_millis(io::LIST_MAX_TIME * 1_000 + 500);

pub struct Llm {
    settings: Settings,
    shared: Arc<Shared>,
    hooks: Hooks,
    ask_wait: Duration,
    chat: chat::Chat,
}

impl Default for Llm {
    fn default() -> Self {
        Llm::with_hooks(wire::HOOKS, wire::UI)
    }
}

impl Drop for Llm {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

impl Llm {
    fn with_hooks(hooks: Hooks, ui: chat::Ui) -> Llm {
        Llm { settings: Settings::default(), shared: Arc::default(), hooks, ask_wait: ASK_WAIT, chat: chat::Chat::new(ui) }
    }

    /// Fetch `server`'s model list now and wait for it, at most `ask_wait`.
    fn ask(&self, server: &settings::Server) -> Result<(String, Vec<openai::Model>, Duration), String> {
        let seq = io::fetch_models(&self.shared, server, self.hooks);
        let key = server.name.as_str();
        let landed = |st: &io::State| st.models.get(key).is_some_and(|m| m.seq >= seq);
        if !self.shared.wait(self.ask_wait, landed) {
            return Err(format!("llm: {key} did not answer in {} s", self.ask_wait.as_secs()));
        }
        let m: Models = self.shared.lock().models.get(key).cloned().unwrap_or_default();
        let list = m.result.unwrap_or(Err(String::from("no answer"))).map_err(|e| format!("llm: {key}: {e}"))?;
        Ok((key.to_string(), list, m.took))
    }
}

impl Module for Llm {
    fn id(&self) -> &'static str {
        ID
    }

    fn migrations(&self) -> &'static [&'static str] {
        store::MIGRATIONS
    }

    fn configure(&mut self, table: &Section) -> Result<(), String> {
        self.settings = table.get::<Settings>()?.check()?;
        Ok(())
    }

    /// `ModuleChanged` for this module: the threads' results and the window's notes.
    fn on_event(&mut self, event: Event, cx: &mut Cx) -> bool {
        if event == (Event::ModuleChanged { module: ID }) {
            // The one posted event arrived: the threads may post again.
            self.shared.lock().posted = false;
            self.chat_drain(cx);
            return true;
        }
        false
    }

    fn items(&mut self, cx: &mut Cx) -> Vec<Item> {
        self.recall_pick(cx);
        self.root_items()
    }

    fn open(&mut self, view: &str, _cx: &mut Cx) -> Option<ListView> {
        self.view(view)
    }

    fn refresh(&mut self, view: &mut ListView, cx: &mut Cx) {
        self.recall_pick(cx);
        self.fill(view, cx);
    }

    fn activate(&mut self, id: &ItemId, cx: &mut Cx) -> Outcome {
        self.enter(id, cx)
    }

    fn actions(&mut self, id: &ItemId, _cx: &mut Cx) -> Vec<Action> {
        Llm::item_actions(id)
    }

    fn act(&mut self, id: &ItemId, key: &str, cx: &mut Cx) -> Outcome {
        Llm::item_act(id, key, cx)
    }

    /// Delete Chat (a `threads` item's ⌘K) was confirmed.
    fn confirmed(&mut self, token: &str, cx: &mut Cx) -> Outcome {
        self.delete_confirmed(token, cx)
    }

    /// `hotkey` shows or hides the chat window; only with a server.
    fn hotkeys(&self) -> Vec<Binding> {
        let spec = self.settings.hotkey.as_ref().filter(|s| !s.trim().is_empty()).cloned();
        let usable = self.settings.server(None).is_ok();
        spec.filter(|_| usable).map(|spec| Binding { spec, key: Ok(views::CHAT.into()) }).into_iter().collect()
    }

    fn hotkey(&mut self, key: &str, cx: &mut Cx) -> Option<ListView> {
        if key == views::CHAT {
            self.chat_toggle(cx);
        }
        None
    }

    /// `--json` (`cx.json`) makes `models` answer with `report::models_json`.
    fn command(&mut self, args: &[String], cx: &mut Cx) -> Result<String, String> {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["ping" | "models", rest @ ..] if rest.len() <= 1 => {
                let (server, list, took) = self.ask(self.settings.server(rest.first().copied())?)?;
                Ok(match words[0] {
                    "ping" => report::ping_text(&server, &list, took),
                    _ if cx.json => report::models_json(&server, &list, took).to_string(),
                    _ => report::models_text(&server, &list),
                })
            }
            _ => Err(unknown_verb(ID, args)),
        }
    }

    fn verbs(&self) -> &'static str {
        "llm ping [server] | llm models [server]"
    }
}

#[cfg(test)]
mod tests;
