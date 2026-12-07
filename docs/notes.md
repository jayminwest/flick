# Notes

The `note` module keeps plain Markdown notes in a folder: **New Note** writes one in the
launcher panel, Enter on a note opens it to read and edit, and copied text can go at the end of
one in a motion or two: copy something anywhere, open Flick, ⌘K on the clip, **Append to
Note…**, pick the note, Enter. Each note is a file `<name>.md`; nothing is kept in `flick.db`,
so any Markdown editor can read and edit them.

## Motions

- **Writing.** **New Note** in root search (also `new note`) opens a form with a title and a
  body: Return in the body starts a new line, ⌘↵ saves. It writes `<title>.md` in the notes
  folder with the body as typed, and the launcher is back on root search with the note as an
  item. A title another note already has is refused in the form and nothing is written.
- **From the clipboard.** Copy text in any app, open Clipboard History (or the launcher) and
  press ⌘K on the clip: **Append to Note…** puts the clip on the pasteboard and opens **Append
  to Note**, a list of the notes, newest written first. Type to narrow it, Enter appends the
  text and closes the launcher. A name no note has yet shows **New Note “<name>”** as the first
  row, so the same view creates a note. **Append Clipboard to Note** in root search opens the
  same view with whatever the clipboard holds now.
- **The append.** The text goes at the end of the file: a newline if the file did not end with
  one, a blank line, the text, and a trailing newline. The clipboard's own trailing newlines
  are dropped first, so a copied line lands as one paragraph. A clipboard with no text (or only
  spaces) appends nothing and says **Clipboard has no text** in the footer.
- **Reading and editing.** Every note is a root item: its name, subtitle **Note**. Type `note
  <name>` to find it, or its name on its own. Enter opens **Edit Note**, the same form as New
  Note with the note's title and text in it; ⌘↵ saves the text back to the file. A changed
  title renames the file, unless another note already has that name, which the form refuses.
  ⌘K on a note offers **Open in Default App** (the file opens in the app macOS uses for `.md`),
  **Append Clipboard** (append the clipboard to it at once) and **Reveal in Finder**.
- **Names.** The file stem is the name. A typed new name keeps letters, digits, spaces, `-` and
  `_`, is trimmed and cut to 64 characters; an empty name, one with `/` or one starting with `.`
  is refused (the new-note row does not appear). A note made elsewhere in the folder shows up
  too: every `<name>.md` file counts, newest written first.

## Settings

```toml
[note]
dir = "~/Notes"   # default; a leading "~/" is your home folder
```

The folder is made on the first write or append. Turning the module off (`enabled = false`)
removes its root items and verbs.

## Command line

```bash
flick note list                    # one name per line, newest written first
flick note append Ideas "the text" # append to ~/Notes/Ideas.md, creating it if needed
flick note path Ideas              # the file of that note
```

`note append` joins its words with spaces and follows the same rule as the launcher, then
prints `Appended to <name>`. `note list` and `note path` read; a network peer is refused `note
append` (`note append: not allowed over the network`), since it writes a file on this Mac.

## Manual tests

Unit tests cover the names, the folder, the list order, the append rule, the write and rename
and the forms over a temp folder. This checklist covers the parts they cannot reach: typing in
a form in the real panel, the real clipboard, the real `~/Notes` folder, the app macOS picks for
a Markdown file and Finder. Nothing here runs by itself: do each step by hand, on the installed
app, after a change to `src/modules/note/` or `src/modules/clipboard/`.

1. **A note written in the panel.** Open the launcher and type `New Note`, Enter: a form with
   **Title** and **Body** shows. Type `Scratch`, Tab into the body, type two lines (Return
   starts a new line), ⌘↵: the launcher is back on root search and `~/Notes/Scratch.md` holds
   both lines as typed.
2. **Reading it back.** Type `note Scratch`, Enter: **Edit Note** shows `Scratch` and the two
   lines in the body. Change one line, ⌘↵: the file has the change.
3. **A title that is taken.** `New Note`, title `Scratch`, any body, ⌘↵: the form stays with
   `A note named "Scratch" already exists` and the file keeps its text. Change the title to
   `Scratch 2` and ⌘↵: `Scratch.md` is gone, `Scratch 2.md` holds the text, and the note is
   `Scratch 2` in root search.
4. **Opening it elsewhere.** ⌘K on `Scratch 2`, **Open in Default App**: the file opens in the
   app macOS uses for `.md` (TextEdit unless a Markdown app is set). ⌘K again, **Reveal in
   Finder**: Finder shows the file selected.
5. **A clip into a new note.** Copy a sentence in another app. Open Flick, ⌘K on that clip,
   **Append to Note…**, type `Clip`, Enter: the launcher closes, and `~/Notes/Clip.md` holds
   the sentence and a trailing newline (the folder was created).
6. **A second append.** Copy another sentence, ⌘K on it, **Append to Note…**, pick **Clip**,
   Enter: the file has the first sentence, a blank line, then the second.
7. **From root search.** Copy a line, open the launcher, type `Append Clipboard to Note`,
   Enter, pick a note: the line is at its end. With nothing on the clipboard the footer says
   **Clipboard has no text** and nothing is written.
8. **A note edited elsewhere.** Add `~/Notes/Plans.md` in a text editor and open the launcher:
   **Plans** is a root item, first in the append list (it is the newest written). Append to it
   from the launcher and check the file in the editor: the text is there, with the blank line.
9. **The CLI.** `flick note list` shows every name, newest first; `flick note append Plans
   "from the shell"` prints `Appended to Plans`; `flick note path Plans` prints the path.
