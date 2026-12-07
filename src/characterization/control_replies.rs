//! Control socket replies: scripts parse them. Text answers stay `{"ok":"<text>"}` with or
//! without `--json`; a module that reads `Cx::json` and answers a JSON object or array gets
//! `{"ok":<value>}`; errors are `{"error":"<message>"}`. A `--remote` word before `--json`
//! sets `Cx::remote` and changes nothing for modules that ignore it. Over the network
//! (`flick --host`) every request is a remote caller's, and side-effecting requests are
//! refused before any module sees them.

use crate::config::Config;
use crate::control::net::gate;
use crate::control::server::EVENTS_REFUSED;
use crate::core::control::{Flags, Reply, net_policy, split_flags};
use crate::core::{Cx, Module, Registry, test_cx};
use crate::modules::{Clips, with_apps};

/// A module that answers JSON when the request asked for it.
struct Report;

impl Module for Report {
    fn id(&self) -> &'static str {
        "report"
    }

    fn command(&mut self, _args: &[String], cx: &mut Cx) -> Result<String, String> {
        Ok(if cx.json { r#"{"apps": ["Zed"], "secs": 60}"#.into() } else { "Zed 1m".into() })
    }
}

/// A module that refuses remote callers.
struct Private;

impl Module for Private {
    fn id(&self) -> &'static str {
        "private"
    }

    fn command(&mut self, _args: &[String], cx: &mut Cx) -> Result<String, String> {
        if cx.remote {
            return Err("private: remote use not permitted".into());
        }
        Ok(if cx.json { r#"{"n":1}"#.into() } else { "n 1".into() })
    }
}

/// The reply line for request `words`, as the control socket builds it.
fn reply(registry: &mut Registry, words: &[&str], cx: &mut Cx) -> String {
    let (words, flags) = split_flags(words.iter().map(|w| (*w).to_string()).collect());
    cx.json = flags.json;
    cx.remote = flags.remote;
    let result = registry.command(&words, cx);
    Reply::answer(result, flags.json).to_line()
}

#[test]
fn text_replies_keep_their_shape_with_or_without_json() {
    let mut registry = with_apps(&Config::default(), vec![]).unwrap();
    test_cx("", |cx| {
        registry.migrate(cx.store).unwrap();
        cx.store.add_clip("[1, 2]");
        let id = cx.store.clips()[0].id;
        assert_eq!(
            reply(&mut registry, &["clip", "list"], cx),
            format!(r#"{{"ok":"{id}\t[1, 2]"}}"#)
        );
        assert_eq!(
            reply(&mut registry, &["clip", "list", "--json"], cx),
            format!(r#"{{"ok":"{id}\t[1, 2]"}}"#)
        );
        assert_eq!(
            reply(&mut registry, &["clip", "get", &id.to_string()], cx),
            r#"{"ok":"[1, 2]"}"#
        );
        assert_eq!(
            reply(&mut registry, &["clip", "nope", "--json"], cx),
            r#"{"error":"clip: unknown command \"nope\""}"#
        );
        let unknown = reply(&mut registry, &["nope", "--json"], cx);
        assert!(unknown.starts_with(r#"{"error":"unknown module \"nope\" "#), "{unknown}");
    });
}

#[test]
fn json_answers_are_embedded_as_values() {
    let mut registry = Registry::new(vec![Box::new(Report)]);
    test_cx("", |cx| {
        assert_eq!(reply(&mut registry, &["report", "today"], cx), r#"{"ok":"Zed 1m"}"#);
        assert_eq!(
            reply(&mut registry, &["report", "today", "--json"], cx),
            r#"{"ok":{"apps":["Zed"],"secs":60}}"#
        );
        // Only a trailing --json asks; elsewhere it is an argument.
        assert_eq!(reply(&mut registry, &["report", "--json", "today"], cx), r#"{"ok":"Zed 1m"}"#);
    });
}

#[test]
fn capture_ls_json_is_an_array() {
    let mut registry = with_apps(&Config::default(), vec![]).unwrap();
    test_cx("", |cx| {
        registry.migrate(cx.store).unwrap();
        assert_eq!(reply(&mut registry, &["capture", "ls", "--json"], cx), r#"{"ok":[]}"#);
        assert_eq!(reply(&mut registry, &["capture", "ls"], cx), r#"{"ok":""}"#);
        assert_eq!(
            reply(&mut registry, &["capture", "last", "--json"], cx),
            r#"{"error":"capture: no captures yet"}"#
        );
    });
}

#[test]
fn remote_requests_answer_like_local_ones_unless_a_module_checks() {
    let mut registry = with_apps(&Config::default(), vec![]).unwrap();
    test_cx("", |cx| {
        registry.migrate(cx.store).unwrap();
        cx.store.add_clip("x");
        // Modules that ignore Cx::remote: identical replies with and without --remote.
        for request in [&["clip", "list"][..], &["capture", "ls"], &["clip", "nope"]] {
            let local = reply(&mut registry, request, cx);
            let remote = reply(&mut registry, &[request, &["--remote"]].concat(), cx);
            assert_eq!(remote, local, "{request:?}");
            let local = reply(&mut registry, &[request, &["--json"]].concat(), cx);
            let remote = reply(&mut registry, &[request, &["--remote", "--json"]].concat(), cx);
            assert_eq!(remote, local, "{request:?} --json");
        }
        assert_eq!(
            reply(&mut registry, &["capture", "ls", "--remote", "--json"], cx),
            r#"{"ok":[]}"#
        );
        // Activity checks: without the user's grant an agent reads nothing and grants nothing.
        let refused = r#"{"error":"activity: remote use not permitted; the user can run `flick activity remote allow` or choose 'Allow Agents to Read Activity' in Flick"}"#;
        assert_eq!(reply(&mut registry, &["activity", "today", "--remote", "--json"], cx), refused);
        assert_eq!(
            reply(&mut registry, &["activity", "remote", "allow", "--remote", "--json"], cx),
            r#"{"error":"activity: not allowed from an agent session (--remote)"}"#
        );
        assert!(
            reply(&mut registry, &["activity", "today", "--json"], cx).starts_with(r#"{"ok":"#)
        );
    });
}

#[test]
fn a_module_that_checks_remote_sees_only_the_trailing_word() {
    let mut registry = Registry::new(vec![Box::new(Private)]);
    test_cx("", |cx| {
        assert_eq!(reply(&mut registry, &["private", "n"], cx), r#"{"ok":"n 1"}"#);
        assert_eq!(reply(&mut registry, &["private", "n", "--json"], cx), r#"{"ok":{"n":1}}"#);
        let refused = r#"{"error":"private: remote use not permitted"}"#;
        assert_eq!(reply(&mut registry, &["private", "n", "--remote"], cx), refused);
        assert_eq!(reply(&mut registry, &["private", "n", "--remote", "--json"], cx), refused);
        // Elsewhere --remote is an argument, and --json before it is too.
        assert_eq!(reply(&mut registry, &["private", "--remote", "n"], cx), r#"{"ok":"n 1"}"#);
        assert_eq!(reply(&mut registry, &["private", "n", "--json", "--remote"], cx), refused);
    });
}

/// The reply line for `words` from the real registry, run as `run` would on the main thread.
#[expect(clippy::needless_pass_by_value, reason = "matches the transport's handler type")]
fn run(words: Vec<String>, flags: Flags) -> Reply {
    let mut registry = with_apps(&Config::default(), vec![]).unwrap();
    test_cx("", |cx| {
        registry.migrate(cx.store).unwrap();
        cx.json = flags.json;
        cx.remote = flags.remote;
        Reply::answer(registry.command(&words, cx), flags.json)
    })
}

/// The reply line for request `words` sent over the network transport.
fn net_reply(words: &[&str]) -> String {
    gate(words.iter().map(|w| (*w).to_string()).collect(), run).to_line()
}

#[test]
fn network_callers_are_refused_side_effecting_requests() {
    let refused = [
        (&["reload"][..], "reload"),
        (&["flick", "rebuild"], "flick rebuild"),
        (&["flick", "cancel"], "flick cancel"),
        (&["remote", "on"], "remote on"),
        (&["remote", "off"], "remote off"),
        (&["remote"], "remote"),
        (&["keys", "fire", "x"], "keys fire"),
        (&["app", "uninstall", "/Applications/Zed.app"], "app uninstall"),
        (&["quicklink", "add", "x", "https://x"], "quicklink add"),
        (&["quicklink", "remove", "x"], "quicklink remove"),
        (&["capture", "ls"], "capture ls"),
        (&["capture", "screen"], "capture screen"),
        (&["capture"], "capture"),
        // A peer must not take a clip out of this Mac's history (flick-69ed).
        (&["clip", "delete", "1"], "clip delete"),
        (&["clip", "delete"], "clip delete"),
        (&["feedback", "resolve", "x"], "feedback resolve"),
        // A peer must not write a file in this Mac's notes folder (flick-6bc1).
        (&["note", "append", "Ideas", "text"], "note append"),
        (&["note", "append"], "note append"),
        (&["task", "rm", "3"], "task rm"),
        (&["script", "run", "Lock"], "script run"),
        (&["message", "card", "press", "c1", "ok"], "message card press"),
        (&["message", "card", "focus"], "message card focus"),
        // The KOTA chat (flick-eedd): a peer must not pop a key window on this Mac, write its
        // snapshot, or make this Mac ssh a question to KOTA.
        (&["message", "chat"], "message chat"),
        (&["message", "chat", "--thread", "t1"], "message chat"),
        (&["message", "chat", "--snapshot", "/tmp/x.png"], "message chat"),
        (&["message", "ask", "hi"], "message ask"),
        (&["message", "ask", "--thread", "t1", "hi"], "message ask"),
        // Every dictation verb: a peer must never start this Mac's microphone.
        (&["dictation", "start"], "dictation start"),
        (&["dictation", "stop"], "dictation stop"),
        (&["dictation", "cancel"], "dictation cancel"),
        (&["dictation", "last"], "dictation last"),
        (&["dictation", "status"], "dictation status"),
        (&["dictation"], "dictation"),
        // A peer (KOTA included) must not make this Mac ssh text to KOTA.
        (&["kota", "ask", "hi"], "kota ask"),
        (&["kota", "ask"], "kota ask"),
        // Every llm verb: a peer must never make this Mac send requests to model servers.
        (&["llm", "ping"], "llm ping"),
        (&["llm", "models", "mlx"], "llm models"),
        (&["llm"], "llm"),
        // A peer must never restart this Mac's services or read its logs (flick-4a4c); the
        // fleet restarts and tails from the laptop, locally or over ssh.
        (&["sys", "restart", "web"], "sys restart"),
        (&["sys", "restart", "pro", "ollama", "--yes"], "sys restart"),
        (&["sys", "restart"], "sys restart"),
        (&["sys", "tail", "web"], "sys tail"),
        (&["sys", "tail", "pro", "ollama"], "sys tail"),
        // The fleet window (flick-a2ed): a peer must not pop a key window on this Mac or
        // make it write a snapshot PNG.
        (&["sys", "window"], "sys window"),
        (&["sys", "window", "--snapshot", "/tmp/x.png"], "sys window"),
        // Extensions (flick-f594): a peer must not pop the launcher on a view or make this
        // Mac run an extension with a request of its choosing. Nor spawn the extensions at
        // all (flick-96d6): unlike `kota refresh`, `ext refresh` has no rate limit.
        (&["ext", "refresh", "todo"], "ext refresh"),
        (&["ext", "refresh"], "ext refresh"),
        (&["ext", "open", "todo", "inbox"], "ext open"),
        (&["ext", "call", "todo", "{\"op\":\"root\"}"], "ext call"),
        (&["ext", "call"], "ext call"),
        // tile (flick-d330): a peer must not hide or move this Mac's windows.
        (&["tile", "ws", "2"], "tile ws"),
        (&["tile", "restore"], "tile restore"),
        // tile (flick-ac1d): nor focus them.
        (&["tile", "focus", "left"], "tile focus"),
        (&["tile", "move-display", "right"], "tile move-display"),
    ];
    for (words, what) in refused {
        let want = format!(r#"{{"error":"{what}: not allowed over the network"}}"#);
        assert_eq!(net_reply(words), want, "{words:?}");
        assert_eq!(net_reply(&[words, &["--json"]].concat()), want, "{words:?} --json");
    }
    // `["events"]` is refused by the transport unless `[remote] events = true`.
    assert_eq!(
        Reply::Error(EVENTS_REFUSED.into()).to_line(),
        r#"{"error":"events: not allowed over the network"}"#
    );
}

#[test]
fn drive_verbs_answer_only_in_a_driven_instance() {
    // flick-355ef9: `drive key|type|field|scene|shot|wait` drive the launcher of a driven
    // instance (`flick --drive`); flick-33e539 adds `card` and `surface` verbs and a shot of
    // a surface. A normal Flick answers every one with an error (exit 1),
    // and a network caller is refused them all before anything runs.
    let not_driven = r#"{"error":"drive: only a driven instance answers (flick --drive)"}"#;
    let verbs: [&[&str]; 14] = [
        &["drive"],
        &["drive", "key", "enter"],
        &["drive", "type", "tasks"],
        &["drive", "field", "1", "x"],
        &["drive", "scene"],
        &["drive", "shot", "/tmp/x.png"],
        &["drive", "wait", "100"],
        &["drive", "card", "press", "c1", "go"],
        &["drive", "card", "focus"],
        &["drive", "surface", "key", "chat", "cmd-n"],
        &["drive", "surface", "input", "chat", "hi"],
        &["drive", "surface", "submit", "chat"],
        &["drive", "shot", "/tmp/x.png", "chat"],
        &["drive", "nope"],
    ];
    for words in verbs {
        let request: Vec<String> = words.iter().map(|w| (*w).to_string()).collect();
        let local = crate::app::control(&request, Flags::default());
        assert_eq!(Reply::answer(local, false).to_line(), not_driven, "{words:?}");
        let what = words[..words.len().min(2)].join(" ");
        let refused = format!(r#"{{"error":"{what}: not allowed over the network"}}"#);
        assert_eq!(net_reply(words), refused, "{words:?}");
        assert_eq!(net_reply(&[words, &["--json"]].concat()), refused, "{words:?} --json");
    }
}

#[test]
fn network_requests_are_remote_even_without_the_flag() {
    // Activity checks Cx::remote: a network caller is refused without --remote.
    let refused = r#"{"error":"activity: remote use not permitted; the user can run `flick activity remote allow` or choose 'Allow Agents to Read Activity' in Flick"}"#;
    assert_eq!(net_reply(&["activity", "today", "--json"]), refused);
    assert_eq!(net_reply(&["activity", "today"]), refused);
    assert!(
        run(vec!["activity".into(), "today".into()], Flags::default())
            .to_line()
            .starts_with(r#"{"ok":"#)
    );
    // Requests outside the deny table answer as for a local remote caller.
    assert_eq!(
        net_reply(&["capture", "ls"]),
        r#"{"error":"capture ls: not allowed over the network"}"#
    );
    assert!(net_reply(&["task", "ls"]).starts_with(r#"{"ok":"#));
    // Posting a message is what peers are for (`docs/message.md`). Not run here: a post
    // shows the panel, which needs AppKit's main thread.
    let post = ["message", "post", "--reply-to", "k1", "hi"].map(String::from);
    assert_eq!(net_policy(&post), Ok(()));
    assert_eq!(net_reply(&["message", "ls", "--json"]), r#"{"ok":[]}"#);
    // Card verbs other than press and focus are for peers too: posting a card passes the
    // policy (the deny table matches `card press`, not every `card` verb).
    let card = ["message", "card", "post", "{\"id\":\"c1\"}"].map(String::from);
    assert_eq!(net_policy(&card), Ok(()));
    for verb in ["get", "ls", "show", "dismiss", "spec"] {
        let req = ["message", "card", verb].map(String::from);
        assert_eq!(net_policy(&req), Ok(()), "{verb}");
    }
    // Dictation is opt-in (flick-0c67): without a [dictation] key it is not registered.
    let local = run(vec!["dictation".into(), "status".into()], Flags::default()).to_line();
    assert_eq!(
        local,
        r#"{"error":"dictation is off: turn it on in its [dictation] table in config.toml"}"#
    );
    // Scripts run only locally: the same request that peers are refused answers here.
    assert_eq!(
        run(vec!["script".into(), "run".into(), "Lock".into()], Flags::default()).to_line(),
        r#"{"error":"script: no command \"Lock\" (none in [[script.commands]])"}"#
    );
    // Network callers may read the toggle; it stays off by default.
    assert_eq!(
        net_reply(&["remote", "status", "--json"]),
        r#"{"ok":{"error":null,"events":false,"last":null,"listening":[],"on":false,"peers":[],"port":7419}}"#
    );
}

#[test]
fn peers_add_phone_opens_without_the_activity_grant() {
    // flick-ios sends one `activity phone add` line per app open (flick-b418; the contract is
    // docs/remote.md "Phone events"). The deny table must not list it, and activity needs no
    // grant for it; reading opens back still does.
    let at = (crate::core::store::now() - 60).to_string();
    let add = [
        "activity",
        "phone",
        "add",
        "--id",
        "4F2A",
        "--device",
        "my-iphone",
        "--app",
        "com.apple.mobilesafari",
        "--at",
        &at,
    ];
    assert_eq!(net_policy(&add.map(String::from)), Ok(()));
    assert_eq!(net_reply(&add), r#"{"ok":"Stored phone open 4F2A from my-iphone"}"#);
    assert_eq!(
        net_reply(&[&add[..], &["--json"]].concat()),
        r#"{"ok":{"device":"my-iphone","id":"4F2A","stored":true}}"#
    );
    // A bad field is refused for good with an `activity phone:` error: the phone drops it.
    let mut bad = add;
    bad[10] = "1e9";
    assert_eq!(
        net_reply(&bad),
        r#"{"error":"activity phone: bad --at: digits only (unix seconds or minutes)"}"#
    );
    let refused = r#"{"error":"activity: remote use not permitted; the user can run `flick activity remote allow` or choose 'Allow Agents to Read Activity' in Flick"}"#;
    assert_eq!(net_reply(&["activity", "spans", "--json"]), refused);
}

#[test]
fn peers_list_and_read_unread_posts() {
    // Unread posts (flick-8ce3): a peer may list them and mark them read, e.g. KOTA taking
    // back a nudge it sent; reading takes no keyboard and runs nothing.
    assert_eq!(net_reply(&["message", "ls", "--unread", "--json"]), r#"{"ok":[]}"#);
    assert_eq!(net_reply(&["message", "read", "--all"]), r#"{"ok":"Read 0 posts"}"#);
    assert_eq!(net_reply(&["message", "read", "n1"]), r#"{"error":"No message n1"}"#);
}

#[test]
fn peers_reach_the_card_verbs() {
    // A peer's card reaches the module: a structural error is the verb's error (exit 1),
    // and nothing is stored. (A valid card shows the panel, which needs AppKit.)
    assert_eq!(
        net_reply(&["message", "card", "post", "{\"id\":\"c1\"}"]),
        r#"{"error":"invalid card: card needs a non-empty title string"}"#
    );
    assert_eq!(net_reply(&["message", "card", "ls", "--json"]), r#"{"ok":[]}"#);
    assert_eq!(net_reply(&["message", "card", "get", "c1"]), r#"{"error":"No card c1"}"#);
    // The spec is for peers: KOTA reads the contract of the Flick it posts to.
    let spec = Reply::Ok(include_str!("../../docs/cards.md").into()).to_line();
    assert_eq!(net_reply(&["message", "card", "spec"]), spec);
    assert!(spec.starts_with(r##"{"ok":"# Cards: the KOTA spec"##), "{spec}");
    assert_eq!(net_reply(&["message", "card", "spec", "--json"]), spec);
}

#[test]
fn peers_post_to_and_read_chat_threads() {
    // KOTA streams a chat reply with `post --thread t --partial` (flick-a7b0): posting stays
    // allowed with the new flags. Not run here: a post shows the panel, which needs AppKit.
    let stream = ["message", "post", "--thread", "t1", "--id", "r1", "--partial", "so far"]
        .map(String::from);
    assert_eq!(net_policy(&stream), Ok(()));
    // Thread reads are read-only, so peers may call them.
    assert_eq!(net_reply(&["message", "threads", "--json"]), r#"{"ok":[]}"#);
    assert_eq!(net_reply(&["message", "threads"]), r#"{"ok":""}"#);
    assert_eq!(net_reply(&["message", "thread", "t1", "--json"]), r#"{"error":"No thread t1"}"#);
}

#[test]
fn peers_may_read_sys_health() {
    // `sys snapshot` and `sys services` are read-only and are how a peer's fleet view reads
    // this Mac (plan flick-b5d0); `sys fleet` reads what this Mac's own polling found
    // (flick-3608). The deny table must not list them. Not run here: the real module would
    // run the probe, and the fleet would ask peers and ssh.
    for verb in ["snapshot", "services", "fleet"] {
        let req = ["sys", verb].map(String::from);
        assert_eq!(net_policy(&req), Ok(()), "{verb}");
        let (words, flags) = split_flags([&req[..], &["--json".into()]].concat());
        assert!(flags.json);
        assert_eq!(net_policy(&words), Ok(()), "{verb} --json");
    }
    // Without machines the fleet answers over the network at once and runs nothing.
    let none = r#"{"ok":"no machines (add [[sys.machine]] tables to config.toml)"}"#;
    assert_eq!(net_reply(&["sys", "fleet"]), none);
    assert_eq!(
        net_reply(&["sys", "fleet", "--json"]),
        r#"{"ok":{"machines":[],"schema":1,"stale_after_secs":45}}"#
    );
}

#[test]
fn peers_may_read_kota_presence() {
    // `kota status` reads only the cached presence and `kota refresh` starts at most one
    // read-only round per 10 s, so the deny table must not list them (plan flick-4354).
    // `kota refresh` is not run here: it would run herdr and curl.
    for verb in ["status", "refresh"] {
        let req = ["kota", verb].map(String::from);
        assert_eq!(net_policy(&req), Ok(()), "{verb}");
        let (words, flags) = split_flags([&req[..], &["--json".into()]].concat());
        assert!(flags.json);
        assert_eq!(net_policy(&words), Ok(()), "{verb} --json");
    }
    // KOTA is opt-in (flick-0c67): without a [kota] key the module is not registered.
    assert_eq!(
        net_reply(&["kota", "status", "--json"]),
        r#"{"error":"kota is off: turn it on in its [kota] table in config.toml"}"#
    );
}

#[test]
fn peers_may_list_extensions() {
    // `ext ls` reads what the workers recorded and spawns nothing (flick-f594); every other
    // ext verb is denied (flick-96d6).
    assert_eq!(net_policy(&["ext", "ls"].map(String::from)), Ok(()));
    assert_eq!(
        net_reply(&["ext", "ls"]),
        r#"{"ok":"ext: no extensions (add [[ext.extensions]] to config.toml)"}"#
    );
    assert_eq!(net_reply(&["ext", "ls", "--json"]), r#"{"ok":[]}"#);
}
