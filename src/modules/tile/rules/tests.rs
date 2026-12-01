use super::*;

/// A regular window of `bundle`: standard subrole, enabled fullscreen button, focused.
fn window(bundle: &str) -> Facts<'_> {
    Facts {
        bundle,
        accessory: false,
        subrole: STANDARD,
        identifier: "",
        title: "Document",
        fullscreen: Button::Enabled,
        close: Button::Enabled,
        minimize: Button::Enabled,
        buttons: true,
        focused: true,
        normal_level: true,
    }
}

fn ws(n: usize) -> Ws {
    Ws::new(n).unwrap()
}

/// The user's config: Slack on 5, Spotify on 6.
fn rules() -> Rules {
    Rules::new(
        vec![("com.tinyspeck.slackmacgap".into(), ws(5)), ("com.spotify.client".into(), ws(6))],
        vec!["com.example.float".into()],
    )
}

#[test]
fn pinned_apps_open_on_their_workspace() {
    let r = rules();
    assert_eq!(r.pin("com.tinyspeck.slackmacgap"), Some(ws(5)));
    assert_eq!(r.pin("com.spotify.client"), Some(ws(6)));
    assert_eq!(r.pin("com.apple.Safari"), None);
    assert_eq!(Rules::default().pin("com.spotify.client"), None);
}

#[test]
fn regular_windows_tile() {
    assert_eq!(rules().kind(&window("com.apple.Safari")), Kind::Tile);
    assert_eq!(rules().kind(&window("")), Kind::Tile, "an app without a bundle id");
}

#[test]
fn flick_system_settings_and_configured_apps_float() {
    let r = rules();
    for bundle in ["com.jayminwest.flick", "com.apple.systempreferences", "com.example.float"] {
        assert_eq!(r.kind(&window(bundle)), Kind::Float, "{bundle}");
    }
    assert_eq!(Rules::default().kind(&window("com.example.float")), Kind::Tile);
}

#[test]
fn dialogs_float() {
    let r = rules();
    let picker = Facts { subrole: "AXDialog", ..window("com.apple.Safari") };
    assert_eq!(r.kind(&picker), Kind::Float, "file picker");
    let about = Facts { fullscreen: Button::Missing, ..window("com.apple.finder") };
    assert_eq!(r.kind(&about), Kind::Float, "no fullscreen button");
    let login = Facts { fullscreen: Button::Disabled, ..window("com.apple.Safari") };
    assert_eq!(r.kind(&login), Kind::Float, "fullscreen button disabled");
}

#[test]
fn apps_that_hide_their_fullscreen_button_still_tile() {
    for bundle in NO_FULLSCREEN_BUTTON {
        let f = Facts { fullscreen: Button::Missing, ..window(bundle) };
        assert_eq!(rules().kind(&f), Kind::Tile, "{bundle}");
    }
}

#[test]
fn qutebrowser_tiles_with_a_dialog_subrole_but_its_real_dialogs_do_not_slip_through() {
    let r = rules();
    let bare = Facts { subrole: "AXDialog", ..window("org.qutebrowser.qutebrowser") };
    assert_eq!(r.kind(&bare), Kind::Tile);
    let chrome_find = Facts { subrole: "AXUnknown", ..window("com.google.Chrome") };
    assert_eq!(r.kind(&chrome_find), Kind::Float, "the fullscreen exception is not a subrole one");
}

#[test]
fn popups_are_not_managed() {
    let r = rules();
    let tooltip = Facts {
        subrole: "AXUnknown",
        fullscreen: Button::Missing,
        buttons: false,
        focused: false,
        normal_level: false,
        ..window("com.jayminwest.flick")
    };
    assert_eq!(r.kind(&tooltip), Kind::Popup, "even for an app that floats");
    assert_eq!(r.kind(&Facts { focused: true, ..tooltip }), Kind::Float, "focused: a dialog");
    assert_eq!(r.kind(&Facts { buttons: true, ..tooltip }), Kind::Float, "buttons: a dialog");
    let titled = Facts { normal_level: true, title: "Preview", ..tooltip };
    assert_eq!(r.kind(&titled), Kind::Float, "normal level with a title");
}

#[test]
fn untitled_buttonless_windows_with_a_nonstandard_subrole_are_popups_at_any_level() {
    let r = rules();
    let switcher = Facts {
        subrole: "AXDialog",
        title: "",
        buttons: false,
        focused: false,
        ..window("com.apple.TextInputSwitcher")
    };
    assert_eq!(r.kind(&switcher), Kind::Popup, "keyboard layout switch");
    assert_eq!(r.kind(&Facts { title: "Window", ..switcher }), Kind::Popup, "screen-share pill");
    assert_eq!(r.kind(&Facts { title: "Name", ..switcher }), Kind::Float, "a titled panel");
    assert_eq!(r.kind(&Facts { focused: true, ..switcher }), Kind::Float, "focused");
    let bare = Facts { subrole: STANDARD, ..switcher };
    assert_eq!(r.kind(&bare), Kind::Tile, "a standard window that hides its title bar");
}

#[test]
fn windows_their_app_places_are_popups() {
    let r = rules();
    let quick = Facts { identifier: "com.mitchellh.ghostty.quickTerminal", ..window(GHOSTTY) };
    assert_eq!(r.kind(&quick), Kind::Popup, "Ghostty quick terminal");
    let open = Facts { identifier: "open_quickly", ..window("com.apple.dt.Xcode") };
    assert_eq!(r.kind(&open), Kind::Popup, "Xcode Open Quickly");
    assert_eq!(r.kind(&Facts { identifier: "open_quickly", ..window(GHOSTTY) }), Kind::Tile);
    assert_eq!(r.kind(&window("com.apple.dt.Xcode")), Kind::Tile);
}

#[test]
fn accessory_apps_windows_without_a_close_button_are_popups() {
    let r = rules();
    let panel = Facts { accessory: true, close: Button::Missing, ..window("com.raycast.macos") };
    assert_eq!(r.kind(&panel), Kind::Popup);
    assert_eq!(r.kind(&Facts { close: Button::Disabled, ..panel }), Kind::Tile, "has one");
    assert_eq!(r.kind(&Facts { accessory: false, ..panel }), Kind::Tile, "a regular app");
    assert_eq!(r.kind(&Facts { bundle: STEAM, ..panel }), Kind::Tile, "Steam");
}

#[test]
fn simulator_photo_booth_and_1password_quick_access_float() {
    let r = rules();
    assert_eq!(r.kind(&window("com.apple.iphonesimulator")), Kind::Float);
    assert_eq!(r.kind(&window("com.apple.PhotoBooth")), Kind::Float);
    assert_eq!(r.kind(&window(ONE_PASSWORD)), Kind::Tile, "its main window");
    let quick = Facts { normal_level: false, ..window(ONE_PASSWORD) };
    assert_eq!(r.kind(&quick), Kind::Float, "quick access sits above the normal level");
}

#[test]
fn firefox_picture_in_picture_floats() {
    let r = rules();
    for bundle in FIREFOX {
        assert_eq!(r.kind(&window(bundle)), Kind::Tile, "{bundle}");
        let pip = Facts { minimize: Button::Missing, ..window(bundle) };
        assert_eq!(r.kind(&pip), Kind::Float, "{bundle}");
        let disabled = Facts { minimize: Button::Disabled, ..window(bundle) };
        assert_eq!(r.kind(&disabled), Kind::Float, "{bundle}");
    }
    let other = Facts { minimize: Button::Missing, ..window("com.apple.Safari") };
    assert_eq!(r.kind(&other), Kind::Tile, "only Firefox");
}

#[test]
fn ghostty_floats_only_its_closable_fixed_size_windows() {
    let r = rules();
    assert_eq!(r.kind(&window(GHOSTTY)), Kind::Tile);
    let hidden_bar =
        Facts { fullscreen: Button::Missing, close: Button::Missing, ..window(GHOSTTY) };
    assert_eq!(r.kind(&hidden_bar), Kind::Tile, "title bar hidden");
    let settings = Facts { fullscreen: Button::Missing, ..window(GHOSTTY) };
    assert_eq!(r.kind(&settings), Kind::Float, "settings");
    let sheet = Facts { subrole: "AXDialog", ..window(GHOSTTY) };
    assert_eq!(r.kind(&sheet), Kind::Float, "a dialog subrole still floats");
}
