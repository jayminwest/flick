# Local model chat

The `llm` module chats with OpenAI-compatible model servers on your tailnet, such as mlx-serve or ollama on the Mac Pro. You type in a floating chat window and the reply streams in. Chats are kept in flick.db unless you turn history off.

The module is opt-in. Flick does not register it until `[llm]` sets at least one key, so a Mac without the table has no launcher item, hotkey, help topic or `flick llm` verb. Nothing runs until `[[llm.servers]]` lists a server. Without one there is no launcher item, the chat hotkey is not bound, and no request is made.

## Set up

Add a server and, if you like, a hotkey to `config.toml`, then run **Reload Flick Config**:

```toml
[llm]
hotkey = "cmd+ctrl+alt+shift+KeyL" # shows or hides the chat window; unbound by default
default_server = ""                # "" for the first server
default_model = ""                 # "" for the first model the server lists
system_prompt = ""                 # sent first in every chat; "" for none
history = true                     # keep chats in flick.db
max_threads = 100                  # the most chats kept; saving one past it drops the oldest (1 to 10000)
max_tokens = 0                     # token cap per reply; 0 for the server's default
context_chars = 48000              # most characters of the chat sent per prompt; 0 for all
timeout_secs = 300                 # seconds one reply may take (1 to 3600)

[[llm.servers]]
name = "mlx"
url = "https://my-desktop.example.ts.net:11234" # with or without /v1

[[llm.servers]]
name = "ollama"
url = "http://100.64.0.2:11434"
api_key = ""                       # sent as "Authorization: Bearer <key>"; "" for none
```

`api_key` is for a server behind an OpenAI-style key check. Flick never puts the key in curl's arguments, so `ps` does not show it. For each request it writes a curl config file that holds only the `Authorization` header, with mode 0600, in `flick-llm` (a 0700 directory in your temp dir), and removes it when curl exits, fails to start or is stopped. The key is printable ASCII without spaces, quotes or backslashes. It is stored in plain text in config.toml, so keep that file private.

Check a server from a shell with `flick llm ping mlx`. `flick llm models mlx` lists its models.

## Chat

- Open the window with the `hotkey` or **Local Model Chat** in the launcher. The hotkey hides it again while it has the keyboard. Flick does not take focus from the app you were in; that app gets the keyboard back when the window hides.
- Type and press Return to send. ⇧Return or ⌥Return adds a line. The reply streams into the window. While a reasoning model thinks, its bubble says "Thinking…". The reasoning text itself is not shown or kept.
- ⌘. stops the reply and keeps what had arrived (marked "stopped"). ⌘N starts a new chat. ⌘W or Esc hides the window. One reply runs at a time; a prompt sent while one streams goes back into the input.
- A failed reply shows red with the server's reason. The header dot is orange while a reply or a model list is on its way and red after a failure.
- Each prompt sends the newest part of the chat that fits in `context_chars` characters, after `system_prompt` (which counts too). The prompt itself is always sent, and what is sent starts with one of your prompts, not a reply. When older messages are left out, the notice line says how many were sent, for example "Sent the newest 3 of 5 messages". The window and flick.db keep the whole chat. `context_chars = 0` sends the whole chat every time.
- A kept chat whose server is no longer in the config moves to the default server and `default_model` when you open it or send from it. The notice line says so. With no server left it refuses to send.

## Picking a model

⌘K on **Local Model Chat**, then **Choose Model…**, lists every server's models. The lists are fetched again each time the view opens. Enter on a model makes the open chat use it from the next prompt on, and new chats too. The pick is kept in flick.db (table `llm_pick`, the server and model names only), so it holds after a restart, also with `history = false`. A pick whose server is no longer in the config is ignored. A server that did not answer shows its error; Enter on that row asks it again.

Without a pick, a chat uses `default_server` and `default_model`. When those are empty, it uses the first server and the first model that server lists. The list is fetched when you send the first prompt.

## History

With `history = true` (the default), each prompt and each finished reply is written to flick.db, in tables `llm_threads` and `llm_messages`. A finished reply is one that is done, stopped or failed. Only the newest `max_threads` chats are kept; saving a chat past that drops the oldest along with its messages. ⌘K on **Local Model Chat**, then **Chat History**, lists the kept chats, newest first. Enter reopens one. ⌘K on a chat, then **Delete Chat**, asks first; ⌘Return deletes the chat and its messages from flick.db. If the window shows that chat, a reply on its way is stopped and the window starts a new chat. On launch, the window shows the newest kept chat.

With `history = false`, nothing is written. The chat lives in memory until ⌘N or quit, and **Chat History** is empty. Chats kept earlier stay in flick.db and are not shown.

A reply still streaming when Flick quits is not kept.

## Privacy

- Requests go through `/usr/bin/curl`, one process per request. The prompt goes over curl's stdin, never in its arguments, so `ps` does not show it. An `api_key` goes in a short-lived 0600 file (see above); the prompt never goes in that file.
- Flick never logs prompts or replies. Error lines carry at most 200 characters of a server's error message.
- Chats are stored in plain text in flick.db when `history` is on. The server may keep its own logs; mlx-serve logs the start of every prompt by default.
- Every `flick llm` command is refused over the network: another Mac cannot make this one send requests.

## Commands

```bash
flick llm ping [server]            # does it answer, how fast, how many models
flick llm models [server] [--json] # its models: id, state, context length, capabilities
```

## Manual tests

Run these in the app; unit tests cover the logic with a fake curl and a fake window.

1. With no `[[llm.servers]]`: no **Local Model Chat** item, and the hotkey does nothing.
2. Add a server and a hotkey, reload. Press the hotkey from another app: the window shows under the pointer with the caret in the input, and the other app still looks active.
3. Send "hello". The reply streams in word by word. The header shows the server and model, and the dot is orange, then grey.
4. Ask for something long and press ⌘. midway: the reply stops and is marked "stopped".
5. Press ⌘N, send another prompt, then quit and relaunch Flick. The hotkey shows the newest chat; **Chat History** lists both, and Enter on the older one opens it.
6. **Choose Model…** lists each server's models. Pick another model and send: the reply's header names the new model.
7. Point a server at a dead port and send. With `default_model` empty, the notice line gives the error and the prompt returns to the input. With a `default_model`, the reply shows red with the error.
8. Set `history = false`, reload, and chat. Check that `sqlite3 ~/Library/Application\ Support/Flick/flick.db 'select count(*) from llm_messages'` does not grow.
9. Press Esc and ⌘W: the window hides, and the app you were in gets the keyboard back.
10. In **Chat History**, ⌘K on a chat, **Delete Chat**: a confirmation names the chat; ⌘Return removes it from the list and from flick.db.
11. Set `context_chars = 200`, reload, and chat until the notice says "Sent the newest …": the reply still makes sense for the newest messages.
12. Pick a model, quit and relaunch Flick: **Local Model Chat** still names the picked model.
13. Rename a server in the config and reload, then open a chat kept on the old name: the notice says it now uses the default server, and a prompt gets a reply.
