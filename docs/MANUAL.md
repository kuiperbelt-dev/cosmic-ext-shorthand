# Shorthand manual

Shorthand is a text expander for the COSMIC desktop. You type an abbreviation in any program, and your text takes its
place. A text and its abbreviation together are called a snippet.

This manual covers using it. For installing and building, see the [README](../README.md).

## Contents

- [Your first snippet](#your-first-snippet)
- [Choosing abbreviations](#choosing-abbreviations)
- [What a snippet can hold](#what-a-snippet-can-hold)
- [Blanks and choices](#blanks-and-choices)
- [Searching from any program](#searching-from-any-program)
- [Groups](#groups)
- [Turning snippets off](#turning-snippets-off)
- [Deleting and undoing](#deleting-and-undoing)
- [Keyboard reference](#keyboard-reference)
- [Privacy](#privacy)
- [Backing up your snippets](#backing-up-your-snippets)
- [Troubleshooting](#troubleshooting)

## Your first snippet

1. Click **New** at the top of the list.
2. Write an abbreviation, such as `;addr`.
3. Write the text. Everything is saved as you type.
4. Type `;addr` in another program.

![A list of snippets, and one of them open](images/main.png)

The window doesn't have to stay open, and Shorthand starts by itself when you log in.

The list is in order of the names, or of the texts where there is no name. Right-click a snippet to turn it off, duplicate
it, move it to a group or delete it. A duplicate has no abbreviation until you give it one.

## Choosing abbreviations

Start them with `;` or another sign you never type before a letter. They then work at the last letter.

An abbreviation that begins with a letter or digit, such as `omw`, waits for the space, the punctuation or Enter
after it. That way it doesn't go off inside a longer word.

An abbreviation needs at least two characters. A warning sign in the list marks a snippet with a problem, and the window
says what it is: two snippets have the same abbreviation, or one goes off before you can finish a longer one. With `;ad`
in use, you never get to the end of `;addr`.

## What a snippet can hold

Click **Insert** above the text:

| Insert | What you get |
|---|---|
| Date | Today, or a number of days, weeks or months earlier or later, written the way you choose |
| Time | The time it is, with the 12 or 24 hours of your panel's clock |
| Clipboard | What you copied last |
| Another snippet | The text of that snippet. Change it there, and it changes everywhere |
| Blank to fill in | What you write when Shorthand asks |
| Choice | One of your words, picked when Shorthand asks |
| Cursor position | The place where you go on typing |

If a snippet holds any of these, a preview below the text shows what comes out. To change one of these, delete it and insert it again.

## Blanks and choices

A snippet with blanks or choices opens a small window before its text goes in.

![The window that asks for a name and an answer](images/form.png)

- **Tab** goes to the next field, **←** and **→** change a choice.
- **Enter** puts the text in. If you finished the abbreviation with Enter, press it again afterward.
- **Esc** cancels and gives you back the letters you typed.

A blank with the same name in two places is asked for once.

## Searching from any program

Click **Set up** at the bottom of the window, or open **View > Settings**. Then **Super+Shift+;** opens a search over all
your snippets, also those without an abbreviation. The ones you used last come first. Choose one and press **Enter**.

![The search over another program](images/search.png)

If the text can't be put in, it is copied, and Shorthand says so. Press Ctrl+V to paste it.

## Groups

**Add group** is at the bottom of the sidebar. Choose a snippet's group below its text, or right-click the snippet and use
**Move to**. Right-click a group to rename or delete it. Its snippets stay when you delete it.

## Turning snippets off

The switch beside the abbreviation turns one snippet off without deleting it.

To pause them all, turn off **Expand abbreviations** in **View > Settings**. The search still works. **Turn on** at the bottom
of the window switches them back on.

With every snippet off, or expanding turned off, Shorthand doesn't look at your typing for abbreviations.

## Deleting and undoing

**Delete** removes the open snippet. **Undo** in the message, or Ctrl+Z, brings it back. Ctrl+Z also takes back the newest
change to a snippet's name, abbreviation, text, group or switch.

If another snippet holds the one you delete, the message says so, and that snippet gets a warning sign in the list.

## Keyboard reference

| Key | Does |
|---|---|
| Ctrl+N | New snippet |
| ↑, ↓, Home, End | Choose a snippet |
| Delete | Delete it |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo |
| Ctrl+F | Search |
| F2 | Rename the snippet |
| F9 | Show or hide the sidebar |
| Tab, Shift+Tab | Next or previous control |
| Esc | Close or clear |
| Ctrl+, | Settings |
| Ctrl+? | Keyboard shortcuts |
| Ctrl+Q | Quit the window. Your snippets go on working |
| Super+Shift+; | Search from any program, once it is set up |

## Privacy

While a snippet is on and expanding isn't turned off, every key you press is checked for abbreviations, also when the
window is closed. Nothing you type is saved, and Shorthand never uses the network. Password fields are left alone.

## Backing up your snippets

They are all in one file: `~/.local/share/cosmic-ext-shorthand/snippets.json`. Copy it to another computer and you have them there
too.

## Troubleshooting

**Nothing happens when I type an abbreviation.** Check that the snippet and **Expand abbreviations** are on, and look for a
message at the bottom of the window.

**"Snippets don't expand while another typing program is running".** Only one program at a time can watch the typing. This is
usually an input method for another language, or a [Prattle](https://github.com/kuiperbelt-dev/cosmic-ext-prattle) older than
0.2.4.

**It works everywhere but in one program.** Some older programs don't tell the desktop where you are typing. Use the search
shortcut there: it copies the text when it can't put it in.

**The lines run together in a terminal.** They are joined on purpose, so a line break doesn't run half a command.
