# Typing service

Puts text into other programs on the COSMIC desktop. It is a part that several apps ship, not an app.

COSMIC lets only one program at a time be its input method. This service is that program, and apps ask it for what they
need: put a text in, show one that is not final, expand abbreviations while the user types, or say when a shortcut is
let go.

## Use it in an app

- Ship the program `typing` in the app's own folder, such as `/usr/lib/<app>/typing`.
- It writes to the system log as `cosmic-ext-typing`. The app needs the shared logging crate in
  `vendor/cosmic-ext-parts/log`.
- `client::Client::open` connects to the running service and starts the shipped one if there is none. If the running one
  is older, it makes room at the next quiet moment.
- `proto.rs` has all requests and events: one JSON object per line.
- When the connection closes, open it again and repeat the requests. The service keeps nothing.

## What to know

- COSMIC lets one program be the input method. An app that needs to be it for a moment, such as an emoji picker at the
  text cursor, asks with `Lend`. Snippets and holds rest until it gives the place back, its connection closes, or two
  minutes are over.
- With snippets on, every key press passes through the service. It writes none down, and keeps
  the end of the text in memory, as long as the longest abbreviation. In password fields it keeps nothing.
- An app hears that one of its abbreviations was typed, and whether a space, a letter or an opening bracket is before the
  cursor. An abbreviation has at least two characters. Any program that runs as the user, outside a sandbox, can be such
  an app: the service trusts them all.
- A password asked for in a terminal, as by `sudo`, is not marked as one. An abbreviation in it expands.
- If the service ends, the desktop gives the keyboard back at once. If it hangs for a second, the kernel ends it. After
  three such ends in ten minutes it leaves the keyboard alone.
- Line breaks of a snippet become spaces in terminals, and in programs that may be one or have one in the same window,
  such as VS Code. With `type`, they always do. With `insert`, they do if the app asks for `careful`.
- Without a text field, snippets work in terminals and code editors only. Elsewhere a letter may be a command.
- X11 programs have no text field here. In X11 terminals, a snippet with a character that the keyboard layout lacks stays
  an abbreviation. So does one with an emoji in VS Code, unless it runs with a Wayland text field.
- An abbreviation cannot end with a letter made with an accent key.
- Backspace as the very next key after an expansion brings the abbreviation back. Not after Enter, after the mouse was
  used, after ten seconds, or where the text in front of the cursor is no longer the one put in. By key presses, not for
  texts of more than 300 characters.
- The service lets go of the keyboard while the mouse is used, because COSMIC opens no menu otherwise. An abbreviation
  started within about a tenth of a second after that stays as it is.

## Build

    cargo build --release
    cargo test

An app that tests the service sets `COSMIC_EXT_TYPING_SOCKET`, and runs it in a nested desktop.

This project was written with substantial help from AI coding tools, and reviewed and tested by a human.
