# Features

This document gives an overview over AcreetionOS Terminal's features beyond its terminal
emulation capabilities. To get a list with supported control sequences take a
look at [AcreetionOS Terminal's escape sequence support](./escape_support.md).

## Vi Mode

The vi mode allows moving around AcreetionOS Terminal's viewport and scrollback using the
keyboard. It also serves as a jump-off point for other features like search and
opening URLs with the keyboard. By default you can launch it using
<kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Space</kbd>.

### Motion

The cursor motions are setup by default to mimic vi, however they are fully
configurable. If you don't like vi's bindings, take a look at the configuration
file to change the various movements.

### Selection

One useful feature of vi mode is the ability to make selections and copy text to
the clipboard. By default you can start a selection using <kbd>v</kbd> and copy
it using <kbd>y</kbd>. All selection modes that are available with the mouse can
be accessed from vi mode, including the semantic (<kbd>Alt</kbd> <kbd>v</kbd>),
line (<kbd>Shift</kbd> <kbd>v</kbd>) and block selection (<kbd>Ctrl</kbd>
<kbd>v</kbd>). You can also toggle between them while the selection is still
active.

## Search

Search allows you to find anything in AcreetionOS Terminal's scrollback buffer. You can
search forward using <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>f</kbd> (<kbd>Command</kbd> <kbd>f</kbd> on macOS) and
backward using <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>b</kbd> (<kbd>Command</kbd> <kbd>b</kbd> on macOS).

### Vi Search

In vi mode the search is bound to <kbd>/</kbd> for forward and <kbd>?</kbd> for
backward search. This allows you to move around quickly and help with selecting
content. The `SearchStart` and `SearchEnd` keybinding actions can be bound if
you're looking for a way to jump to the start or the end of a match.

### Normal Search

During normal search you don't have the opportunity to move around freely, but
you can still jump between matches using <kbd>Enter</kbd> and <kbd>Shift</kbd>
<kbd>Enter</kbd>. After leaving search with <kbd>Escape</kbd> your active match
stays selected, allowing you to easily copy it.

## Hints

Terminal hints allow easily interacting with visible text without having to
start vi mode. They consist of a regex that detects these text elements and then
either feeds them to an external application or triggers one of AcreetionOS Terminal's
built-in actions.

Hints can also be triggered using the mouse or vi mode cursor. If a hint is
enabled for mouse interaction and recognized as such, it will be underlined when
the mouse or vi mode cursor is on top of it. Using the left mouse button or
<kbd>Enter</kbd> key in vi mode will then trigger the hint.

Hints can be configured in the `hints` and `colors.hints` sections in the
AcreetionOS Terminal configuration file.

## Selection expansion

After making a selection, you can use the right mouse button to expand it.
Double-clicking will expand the selection semantically, while triple-clicking
will perform line selection. If you hold <kbd>Ctrl</kbd> while expanding the
selection, it will switch to the block selection mode.

## Opening URLs with the mouse

You can open URLs with your mouse by clicking on them. The modifiers required to
be held and program which should open the URL can be setup in the configuration
file. If an application captures your mouse clicks, which is indicated by a
change in mouse cursor shape, you're required to hold <kbd>Shift</kbd> to bypass
that.

## Multi-Window

AcreetionOS Terminal supports running multiple terminal emulators from the same AcreetionOS Terminal
instance. New windows can be created either by using the `CreateNewWindow`
keybinding action, or by executing the `acreetionos-terminal msg create-window` subcommand.

## Copy and Paste

Copy/paste works in both frontends with the usual terminal shortcuts:

- <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>c</kbd> or <kbd>Ctrl</kbd> <kbd>Insert</kbd> copies the selection to the clipboard.
- <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>v</kbd> or <kbd>Shift</kbd> <kbd>Insert</kbd> pastes the clipboard into the terminal.
- Middle-click pastes the primary selection (`Ctrl+Shift+C` copies to both when `selection.save_to_clipboard` is enabled).
- <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>a</kbd> selects the entire scrollback buffer.
- Dragging selects text, double-clicking selects a word, triple-clicking selects a line, and <kbd>Ctrl</kbd>-dragging selects a block.
- The right-click context menu offers Copy, Paste, and Select All.

Bracketed paste is honoured when the application enables it, and pasted text strips ESC and
<kbd>Ctrl</kbd> <kbd>c</kbd> in that mode so it cannot end the paste early.

## Tabs, Menus, and Zoom (GTK4 frontend)

The GTK4 frontend mirrors MATE Terminal's menu-driven workflow. The menu bar has File, Edit,
View, Tabs, Terminal, and Help, with the following default shortcuts:

| Action | Shortcut |
| --- | --- |
| New Window | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>n</kbd> |
| New Tab | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>t</kbd> |
| Close Tab | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>w</kbd> |
| Close Window | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>q</kbd> |
| Copy / Paste | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>c</kbd> / <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>v</kbd> |
| Select All | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>a</kbd> |
| Find | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>f</kbd> |
| Find Next / Previous | <kbd>F3</kbd> / <kbd>Shift</kbd> <kbd>F3</kbd> |
| Zoom In / Out / Normal Size | <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>-</kbd> / <kbd>Ctrl</kbd> <kbd>0</kbd> |
| Fullscreen | <kbd>F11</kbd> |
| Next / Previous Tab | <kbd>Ctrl</kbd> <kbd>Page Down</kbd> / <kbd>Ctrl</kbd> <kbd>Page Up</kbd> |
| Scroll Page Up / Down | <kbd>Shift</kbd> <kbd>Page Up</kbd> / <kbd>Shift</kbd> <kbd>Page Down</kbd> |

Tabs show the shell title (OSC 0/2), close when the shell exits, and the last tab closes the
window. Terminal → Set Title changes the visible tab/window title, Terminal → Reset resets the
emulator state, and Terminal → Reset and Clear adds clearing the screen and scrollback. The
find bar highlights the current match and scrolls it into view; <kbd>Escape</kbd> closes it and
returns focus to the terminal.
