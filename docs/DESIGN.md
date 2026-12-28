# How Shorthand works

| Part | What it does |
|---|---|
| `crates/shorthand-core` | snippets, the file, the checks, the date formats, rendering and search; no GUI |
| the window | edits the file, and saves once the typing pauses |
| `serve` | a small process without a window that gives the typing service the snippets that are on |
| `search` | the popup |
| `typing` (`vendor/cosmic-ext-typing`) | the only part that deals with other programs: watches the typing, expands, inserts |

## The file

One JSON object with a version number, written to a temporary file and renamed. Fields this version does not know are
written back. A damaged file is moved aside under another name, and one from a newer version is left alone.

## The window and `serve`

The two share nothing but the file. `serve` watches it, so a change applies at once, and ends when no snippet is on or the desktop is gone.
The window and the login entry start it; a lock in the runtime folder keeps it to one for each desktop.

A text without markers is given to the typing service up front. One with markers is made when its abbreviation is
typed, so the date and time are those of that moment and the clipboard is read only then.

While the window or the popup has the keyboard, expanding is paused.

A snippet may hold others, by their numbers. They are written out where they are used, and one already being written out
is left out, so none goes on forever.

## The form

A snippet with blanks or choices can't be made at once. `serve` answers with an empty text, which takes the abbreviation
away, and starts `fill`: the popup's program showing only the form. The service then leaves out what ended the word, such
as a space; the form puts it in behind the text, or behind the abbreviation when it is canceled or can't open. What is
written in the form is not kept.

## The popup

It asks the typing service for the focused window before it opens, closes, and then has the text inserted into that
window. Where that fails, the text is copied and the popup says so.

## Markers in the editor

The editor is a text box. A marker is a run of invisible characters and its label, which the cursor steps over and one
press deletes; `chips` draws the pill and icon behind it.

## Checks

`tools/pictures.py` takes pictures of the window in a hidden desktop, and `tools/check.py` types into real programs
there. Both need `cosmic-ext-characters` beside this repository, for its hidden desktop. Neither touches the live one.
