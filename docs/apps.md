# Apps

The `app` module lists the installed apps as root items. It scans `/Applications`, `/System/Applications` and their `Utilities` folders, one level into subfolders (for example `/Applications/Adobe Photoshop/`), plus `~/Applications`, and adds Finder. It rescans when the launcher opens and on wake. `app:<bundle path>` is the item id and keeps its usage history. There is no `[app]` table: the module has nothing to configure.

- **Open.** Enter on an app closes the launcher and then launches the bundle. The launcher is hidden before the launch starts, and the launch itself is only a request: Flick hands it to LaunchServices on the next main-queue turn and `NSWorkspace` answers it asynchronously, so Flick's main thread is never inside the open. A downloaded app's Gatekeeper prompt ("… is an app downloaded from the Internet. Are you sure you want to open it?") therefore comes up over no panel, and the launcher's keys keep working while it shows. Flick is not left frozen behind the prompt.
- **Action menu (⌘K).** **Open Application**, **Show in Finder**, **Quit** and **Force Quit** on a running app other than Flick, and **Uninstall…** on an app Flick can remove (one with a bundle identifier, not a protected system app).
- **Quit Applications.** Root item **Quit Applications** lists the running apps. Enter on one asks it to quit, like ⌘Q: the app may ask to save first.
- **Uninstall.** **Uninstall…** lists the app bundle and the leftovers it would remove (the `~/Library` entries named after its bundle identifier, in Application Support, Caches, Preferences, Containers and the like) with their sizes, asks for a confirmation (⌘↵), and moves exactly those to the Trash, where Finder can put them back. Nothing is deleted: the Trash is the only removal path.

```bash
flick app list                 # <name>\t<path> per app
flick app open Safari
flick app quit Safari          # asks it to quit, like cmd+Q; force-quit forces it
flick app reveal Safari        # show the bundle in Finder
flick app running              # <pid>\t<name>\t<path> per running app
flick app uninstall Foo --dry-run  # <size>\t<path> for the bundle and its leftovers
flick app uninstall Foo --yes  # move exactly those to the Trash
```

## Manual tests

This checklist covers the parts that unit tests cannot reach: the launch, the Gatekeeper prompt for a downloaded app, and the Trash. Nothing here runs by itself: do each step by hand, on the installed app, after a change to `src/modules/apps/` or `platform::workspace`.

1. **A downloaded app opens over the launcher, not under it.** Get an app bundle that macOS quarantines: download one, or copy one out of a disk image, then check with `xattr -p com.apple.quarantine <path>.app` (it prints a line). Open the launcher, type its name, press Enter. The launcher disappears first, then the "… is an app downloaded from the Internet. Are you sure you want to open it?" prompt shows on top, with no Flick panel over it.
2. **Flick does not freeze behind the prompt.** While that prompt shows, press Escape, then the launcher hotkey: the launcher opens at once and takes keys. Open the app again and click **Open** in the prompt: the app launches, and the launcher keeps responding throughout.
3. **A plain open still works.** Enter on an app that was not downloaded: the launcher hides and the app comes to the front, with its window in front of everything else.
4. **Uninstall goes to the Trash.** ⌘K on an app, **Uninstall…**, check the listed paths and sizes, ⌘↵: the app and its leftovers are in the Trash, **Put Back** restores them, and the app leaves root search.
