# Tile

`tile` is Flick's tiling window manager. It replaces AeroSpace. Eight workspaces each hold a
tree of tiles that fills their screen. Dialogs and some apps float. Hyper keys move focus,
switch workspaces and change the layout. A hidden workspace's windows wait 1 px inside a
screen corner, and Flick puts them back when it quits or after a crash.

## Setup

1. Give Flick Accessibility permission (System Settings → Privacy & Security →
   Accessibility). Without it, tile watches nothing, the windows stay where they are, and
   every `flick tile` verb answers `tile: not running: Flick needs Accessibility permission`.
2. Turn on Hyper: `[keys] hyper = "caps_lock"` makes Caps Lock send `cmd+ctrl+alt+shift`
   (see [keys](keys.md)). The tile keys also fire under secure input while Caps Lock is held.
3. Add a `[tile]` table. tile is opt-in: Flick registers it only when the table sets a key.
4. Quit AeroSpace and stop it from starting at login. Two window managers fight over the same
   windows. If you use JankyBorders, start it by its own launch agent, since AeroSpace's
   `after-startup-command` no longer runs it.
5. When tile is on it owns the Hyper window keys, so take Hyper+H/J/K/L/N/P out of
   `[window.keys]`.
6. Run **Reload Flick Config**. The windows on screen become tiles on the focused workspace
   (pinned apps go to their workspace).

```toml
[tile]
float = ["com.apple.calculator"]     # also float these apps (a reload applies to open windows)

[[tile.workspaces]]                  # workspace 1
screens = ["built-in"]
[[tile.workspaces]]                  # 2
screens = ["built-in"]
[[tile.workspaces]]                  # 3: the DELL, else the other of two screens
screens = ["DELL", "secondary"]

[tile.pins]                          # these apps' windows open there (a reload moves open ones)
"com.tinyspeck.slackmacgap" = 5
"com.spotify.client" = 6

[tile.keys]                          # override or unbind ("") a default hotkey
ws-back = "cmd+ctrl+alt+shift+Tab"
```

- `[[tile.workspaces]]`: workspaces 1-8 in order, one table each. A workspace shows on the
  first screen in its `screens` that is there: `built-in`, `main` (the one with the menu
  bar), `secondary` (the other one of exactly two) or part of a display name, ignoring case.
  When none is there, it shows on the built-in screen. A workspace with no `screens` (or past
  the last table) opens on the focused screen. Unplug a display and its workspaces go to the
  built-in screen; plug it back in and they return.
- `[tile.pins]`: bundle id = workspace. New windows of that app open there. A reload that
  changes a pin moves the app's open windows; a removed pin moves nothing.
- `float`: bundle ids whose windows always float.
- `[tile.keys]`: action = hotkey spec, `""` unbinds. Actions: `focus-left|down|up|right`,
  `ws-1` ... `ws-8`, `ws-next`, `ws-prev`, `ws-back`, `move-display-left|down|up|right`,
  `prefix`, `show-keys`, `show-windows`. The prefix and resize keys are fixed.

There are no gaps, no layout options and no modes to set. Every option with its default is in
[`config.example.toml`](../config.example.toml).

## Keys

On Hyper (Caps Lock held):

| Key | Does |
| --- | --- |
| H/J/K/L | Focus the window that way; at the edge, across to the next screen |
| 1-8 | Show that workspace (one shown on another screen gets the focus there) |
| N / P | The next / previous workspace, wrapping around |
| Tab | The workspace before this one |
| Arrows | Move the focused window to the display that way; focus follows (a float keeps its size, centred there) |
| ; | The prefix (below) |
| / | **Tile Keys**: every tile key as bound now, `[tile.keys]` overrides included |
| W | **Tile Windows**: every window tile manages, by workspace; type to filter, ↵ on a window shows its workspace and focuses it, ↵ on a workspace row shows that workspace |

Hyper+; is the prefix: press one more key (Caps Lock may stay held), or Esc to cancel. It also
ends after 5 s. It acts on the focused window:

| Key | Does |
| --- | --- |
| H/J/K/L (also with Ctrl) | Swap the window with the one that way; at the edge, with the one on the screen that way (or onto that screen's workspace when it has no tiles) |
| Shift+H/J/K/L | Join it with the window that way in a new split (release Caps Lock first) |
| 1-8 | Send the window to that workspace; focus stays here (a float is centred on that workspace's screen, also while it is hidden) |
| S / T | Stack (one window over the others) / tiles; again flips the orientation |
| Z | Zoom: the window takes the whole workspace; again gives its tile back |
| F | Float, or tile again |
| X | Close the window (its app may ask to save first) |
| = | Balance sizes |
| Backspace | Reset the workspace's layout (flatten it) |
| R | Resize mode: H/L narrower or wider, J/K taller or shorter, 50 px a press, until Esc or Enter |

From a shell: `flick tile focus <left|down|up|right>`, `flick tile ws <1-8|next|prev|back>`,
`flick tile move-display <dir>`, `flick tile swap|join <dir>`, `flick tile send <1-8>`,
`flick tile stack|tiles|zoom|float|close|balance|reset`,
`flick tile resize <narrower|wider|taller|shorter>`, `flick tile ls [--json]` (each
workspace's tree, its floats and the windows tile leaves alone) and `flick tile restore`
(every window back on the focused workspace). A direction is also `h`, `j`, `k` or `l`.
Network peers may only use `ls`.

## Mouse

Drop a tile on another tile to swap them, or on a tile on another screen to put it there,
before or after that tile by the half you drop it on. Drag a tile's edge to resize it; its
neighbours give or take the room and keep it. Release the button and the window snaps into
its tile. A float dropped on another screen joins the workspace shown there.

## How windows behave

- Focus follows macOS. A click, cmd-Tab or a Dock click on a window of a hidden workspace
  shows that workspace. When the focused window closes, focus goes to the window focused
  before it on this workspace.
- A new window opens after the focused one, on its app's pinned workspace or the focused one.
  A window is not taken while the mouse button is down (a tab being dragged out); it tiles at
  mouse-up.
- A minimized, full-screen or hidden (cmd-H) window leaves no hole and goes back to its place
  in the tree when it returns. So does every window after a screen lock, sleep or fast user
  switch (tile waits 10 s after the unlock or wake for the apps to report their windows).
- A native macOS tab (Safari, Finder) that takes over its window keeps the window's tile.
- An app that starts without a Dock icon and shows one later, or that was too slow to answer
  Accessibility at launch, is picked up when it activates or at the next click.
- Screens stacked one above the other: workspaces are 1 px shorter, because macOS can refuse
  a window on the upper screen the full height.

## What floats

A float belongs to a workspace (it hides and shows with it) but is never laid out. These
float:

- Flick's own panels, System Settings, the iOS Simulator, Photo Booth, and the apps in
  `float`.
- Dialogs: windows with a subrole other than a standard window (file pickers, find bars),
  and windows without an enabled full-screen button (settings, About, copy progress). Apps
  known to report these wrongly still tile: Chrome, GIMP, Activity Monitor, the terminals
  (Alacritty, kitty, WezTerm, iTerm2), qutebrowser, Emacs, VS Code, VSCodium and Steam.
- 1Password's quick access, Firefox's Picture in Picture, Ghostty's settings.
- Any window you float with the prefix's F. A reload leaves its kind alone.

tile leaves some windows alone entirely (`tile ls` lists them as loose): menus, tooltips and
indicators, Ghostty's quick terminal, Xcode's Open Quickly, and windows without a close button
in apps without a Dock icon. A window that first looks like one of these (no title or buttons
yet) tiles once it has them.

## Crash recovery

tile hides a workspace by moving its windows to a screen corner, with 1 px left on screen
(macOS pulls a window that is wholly off screen back on). Before it moves a window there, it
writes the window's frame to the `tile_hidden` table in flick.db, and it deletes the row once
the window is back.

- **Quit Flick**, `flick quit` and SIGTERM (a launchd stop, `kill`) put every parked window
  back first. So does a reload that turns tile off. If an app does not answer within 2 s, its
  rows stay for the next start.
- After `kill -9` or a crash, the next start puts every recorded window back as soon as
  Accessibility reports it, and centres any other window it finds parked at a screen corner.
  A launchd agent with `KeepAlive.SuccessfulExit = false` ([install](install.md)) restarts
  Flick by itself.
- If Flick does not start again: drag the 1 px edge in the bottom corner back onto the screen,
  or use the app's Window menu. `flick tile restore` brings every window to the focused
  workspace.

## Manual smoke checklist

tile is off in a driven instance and moves real windows, so these need a person at the Mac.
Run them after a change to tile or `platform::winman`, with Caps Lock as Hyper.

Setup and workspaces
- [ ] Reload with `[tile]` added: the open windows tile on their workspaces at once.
- [ ] Hyper+H/J/K/L moves focus within the workspace and across to the next screen at the edge, on every screen.
- [ ] Hyper+1-8, Hyper+N/P and Hyper+Tab switch workspaces; each workspace shows on its pinned screen.
- [ ] Hyper+arrows move the focused window to the display that way; a float keeps its size, centred.
- [ ] Close the focused window: focus goes to the window focused before it on this workspace.
- [ ] Drag a window (and a tab out of its window): nothing re-tiles until mouse-up.
- [ ] Drop a tile on another: they swap; on a tile on another screen: it goes beside it. Drag a tile's edge: it and its neighbours resize, and the sizes stay.
- [ ] `[tile.pins]`: a pinned app's new window opens on its workspace.
- [ ] cmd-Tab and a Dock click to a window on a hidden workspace show that workspace.

Floats and popups
- [ ] Not tiled: Ghostty's quick terminal, Xcode's Open Quickly, Firefox's Picture in Picture, 1Password's quick access.
- [ ] Native tabs (Safari, Finder): switching, opening and closing a tab keeps the window's tile.
- [ ] An app that starts as an accessory and turns regular (gets a Dock icon) has its windows tiled.

Screens, lock and sleep
- [ ] Stacked monitors (one above the other): both screens tile; the upper one fits.
- [ ] Lock and unlock, and sleep and wake: every window is back on its workspace, in its place.
- [ ] Unplug and replug a display: its workspaces go to the built-in screen and come back.
- [ ] Full-screen video, minimize and cmd-H: no hole while away; the window returns to its place.

Prefix and resize
- [ ] Every prefix key (H/J/K/L, Ctrl+H/J/K/L, Shift+H/J/K/L, 1-8, S, T, Z, F, X, =, Backspace, R), with Caps Lock held and with it released after Hyper+;.
- [ ] The prefix ends by itself after 5 s; Esc cancels it.
- [ ] Resize mode (prefix R) stays on until Esc or Enter.
- [ ] Prefix H/L at a screen edge swaps with the window on the next screen (or moves onto it when its workspace is empty).
- [ ] Prefix 1-8 on a float to a hidden workspace on another screen: shown later, it is centred on that screen.

Views
- [ ] Hyper+/ shows Tile Keys with the keys as bound (try a `[tile.keys]` override and reload).
- [ ] Hyper+W shows Tile Windows by workspace; ↵ on a window of a hidden workspace shows it and focuses the window.
- [ ] Prefix X on a window with unsaved changes: the app asks to save; nothing else closes.

Config reload
- [ ] Change `[tile.pins]` and reload: the app's open windows move to the new workspace; a float is centred on that screen.
- [ ] Add an app to `float` and reload: its open windows float; remove it: they tile again.

Recovery
- [ ] Quit Flick (menu, `flick quit`) with windows on hidden workspaces: every window comes back.
- [ ] `kill -9` Flick with windows on hidden workspaces: every window comes back at the next start.
