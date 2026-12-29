## The app's name, in this one place
-app-name = Shorthand
app-title = { -app-name }

new = New
new-snippet = New snippet
search-snippets = Search snippets
search-tip = Search (Ctrl+F)

## Sidebar
all = All
groups = Groups
add-group = Add group
no-group = No group

## List
off = Off
no-results = No results
results = Results
name-of-copy = { $name } copy

## Empty page
empty-title = Type a few letters, get the whole text
empty-line = Make a snippet, such as ;addr for your address, and type ;addr in any program.
empty-private = Your typing is checked for abbreviations and never saved.
no-snippets = No snippets

## Editor
name-optional = Name (optional)
abbreviation = Abbreviation
on = On
text = Text
preview = Preview
insert = Insert
insert-date = Date…
insert-time = Time
insert-clipboard = Clipboard
insert-snippet = Another snippet…
insert-blank = Blank to fill in…
insert-choice = Choice…
insert-cursor = Cursor position
chip-date = Date
chip-date-later = Date + { $span }
chip-date-earlier = Date - { $span }
span-days = { $count ->
    [one] { $count } day
   *[other] { $count } days
}
span-weeks = { $count ->
    [one] { $count } week
   *[other] { $count } weeks
}
span-months = { $count ->
    [one] { $count } month
   *[other] { $count } months
}
chip-time = Time
chip-deleted = Deleted snippet
chip-clipboard = Clipboard
chip-cursor = Cursor
what-you-copied = what you copied
group = Group
delete = Delete
back-all = All
after-word = Expands at the end of the word
type-anywhere = Type { $abbreviation } in any program
too-short = Needs at least two characters
already-used = Already used by “{ $name }”
also-used = Also used by “{ $name }”, which won’t expand
cuts = Expands before you can finish “{ $abbreviation }”
cut-by = “{ $abbreviation }” expands before you can finish this
show = Show “{ $name }”

## Dialogs
date-title = Date
snippet-title = Another snippet
no-other-snippets = There is no other snippet to insert
blank-title = Blank to fill in
blank-name = Name of the blank
blank-default = Filled in with (optional)
blank-lines = Several lines
choice-title = Choice
choice-lines = One choice on each line
automatic = Automatic
today = Today
later = Later
earlier = Earlier
days = Days
weeks = Weeks
months = Months
cancel = Cancel
new-group-title = New group
rename-group-title = Rename group
group-name = Name
create = Add
save = Save

## The search shortcut
offer = Search your snippets from any program with { $key }
not-now = Not now
set-up = Set up
toast-shortcut-set = Shortcut set
toast-shortcut-failed = The shortcut could not be set
search-shortcut = Search shortcut
expand-abbreviations = Expand abbreviations
shortcut-taken = { $key } is in use
turn-off = Turn off
turn-on = Turn on

## Lines above the bottom edge
expanding-off = Abbreviations are off
blocked = Snippets don’t expand while another typing program is running
keyboard-off = Snippets stopped after a problem with the keyboard. Log out and back in.
damaged = The snippet file was damaged. It was kept as { $file }.
locked = The snippet file can’t be read, so changes are not saved
save-failed = Changes could not be saved

## Undo
undo = Undo
toast-deleted = Snippet deleted
toast-deleted-used = Snippet deleted. “{ $name }” used it.
toast-deleted-used-many = Snippet deleted. { $count } snippets used it.
toast-group-deleted = Group deleted
toast-moved = Moved to { $group }
toast-ungrouped = Taken out of the group

## Import and export
import-title = Import
export-title = Export
export-name = Shorthand snippets
toast-exported = Snippets exported
toast-export-failed = The file could not be saved
toast-imported =
    { $count ->
        [one] 1 snippet imported
       *[other] { $count } snippets imported
    }
toast-imported-some =
    { $count ->
        [one] 1 snippet imported
       *[other] { $count } snippets imported
    }, { $here ->
        [one] 1 was already here
       *[other] { $here } were already here
    }
toast-already-here =
    { $count ->
        [one] This snippet is already here
       *[other] These snippets are already here
    }
toast-import-other = This is not a file of Shorthand snippets
toast-import-newer = This file is from a newer Shorthand
toast-import-unreadable = The file could not be read

## Menus
menu-file = File
menu-edit = Edit
menu-view = View
menu-new = New snippet
menu-new-group = New group…
menu-import = Import…
menu-export = Export…
menu-export-group = Export group…
menu-quit = Quit
menu-undo = Undo
menu-redo = Redo
menu-search = Search…
menu-rename = Rename
menu-on = On
menu-duplicate = Duplicate
menu-move-to = Move to
menu-rename-group = Rename group…
menu-delete-group = Delete group
menu-delete = Delete
menu-sidebar = Sidebar
menu-settings = Settings…
menu-shortcuts = Keyboard shortcuts…
menu-about = About { -app-name }…

## Drawer
close = Close
settings-title = Settings
shortcuts-title = Keyboard shortcuts
shortcuts-snippets = Snippets
shortcuts-moving = Moving around
shortcuts-window = Window
shortcuts-rows = Choose a snippet
shortcuts-tab = Next or previous control
shortcuts-escape = Close or clear
shortcuts-change-insert = Change the insert at the cursor
about-comments = Short abbreviations that turn into your text. While a snippet is on, every key you press is checked, even with the window closed. Nothing you type is saved.
repository = Source code
send-feedback = Send feedback

## Search popup
key-choose = Choose
key-insert = Insert
key-edit = Edit
key-close = Close
copied = Copied. Press Ctrl+V to paste.
