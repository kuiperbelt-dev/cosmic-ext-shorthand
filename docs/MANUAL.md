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
- [Moving and sharing snippets](#moving-and-sharing-snippets)
- [Troubleshooting](#troubleshooting)

## Your first snippet

1. Click **New** at the top of the list.
2. Write an abbreviation, such as `;addr`.
3. Write the text. Everything is saved as you type.
4. Type `;addr` in another program.

![A list of snippets, and one of them open](images/main.png)

The window doesn't have to stay open, and Shorthand starts by itself when you log in.

[Characters](https://github.com/kuiperbelt-dev/cosmic-ext-characters) keeps working beside it: emoji go into your text,
and its popup can open at the text cursor. It needs Characters 0.1.5 or newer.

The list is in order of the names, or of the texts where there is no name. Right-click a snippet to turn it off, duplicate
it, move it to a group or delete it. A duplicate has no abbreviation until you give it one.

## Choosing abbreviations

Start them with `;` or another sign you never type before a letter. They then work at the last letter.

An abbreviation that begins with a letter or digit, such as `omw`, waits for the space, the punctuation or Enter
after it. That way it doesn't go off inside a longer word.

An abbreviation needs at least two characters. A warning sign in the list marks a snippet with a problem, and the window
says what it is: two snippets have the same abbreviation, or one goes off before you can finish a longer one. With `;ad`
in use, you never get to the end of `;addr`.

If a snippet goes in where you don't want it, press **Backspace** as the very next key. The text goes away, and the
abbreviation stays as you typed it. This doesn't work after Enter, after a snippet that asked for blanks, or for very long
texts in some programs.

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

If a snippet holds any of these, a preview below the text shows what comes out. Click a date, a blank, a choice or another snippet in the text to change it.

## Blanks and choices

A snippet with blanks or choices opens a small window before its text goes in.

![The window that asks for a name and an answer](images/form.png)

- **Tab** goes to the next field, **Shift+Tab** to the one before. **←** and **→** change a choice.
- **Enter** puts the text in. If you finished the abbreviation with Enter, press it again afterward.
- **Esc** cancels and gives you back the letters you typed.

A blank can hold something in advance: write it under **Filled in with** when you insert the blank. It is selected when you
reach the field, so typing replaces it.

Turn on **Several lines** for a longer answer. In that box **Enter** starts a new line, and **Ctrl+Enter** puts the text in.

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
| Alt+Enter | Change the insert at the cursor |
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

## Moving and sharing snippets

**File > Export…** writes all your snippets and groups to one file. To give a colleague one group, right-click it and
choose **Export group…**. Snippets that the group's snippets hold come along.

**File > Import…** adds what is in such a file to your snippets. Nothing of yours is replaced:

- A snippet you already have, with the same name, abbreviation, text and switch, is left out.
- A group with the same name is used.
- If an abbreviation is taken, your older snippet goes on expanding, and the list marks the new one.

**Ctrl+Z** takes a whole import back.

Your snippets are kept in `~/.local/share/cosmic-ext-shorthand/snippets.json`. A copy of that file is a backup.

## Troubleshooting

**Nothing happens when I type an abbreviation.** Check that the snippet and **Expand abbreviations** are on, and look for a
message at the bottom of the window.

**"Snippets don't expand while another typing program is running".** Only one program at a time can watch the typing. This is
usually an input method for another language, or a [Prattle](https://github.com/kuiperbelt-dev/cosmic-ext-prattle) older than
0.2.4.

**It works everywhere but in one program.** Some older programs don't tell the desktop where you are typing. Use the search
shortcut there: it copies the text when it can't put it in.

**The lines run together in a terminal.** They are joined on purpose, so a line break doesn't run half a command.
