# The Mac app

Terminal SVG is an app and a command in one. The app records a terminal,
plays it back, lets you fix and style it, and exports an animated SVG, a
still, or a PNG. Everything it makes is the same as what the command makes,
from the same code.

![The Terminal SVG app with a recording open: the preview, its timeline, and the style controls](assets/app/editor.png)

It needs macOS 15 or later on Apple silicon. On other systems, and on Intel
Macs, [`terminal-svg editor`](usage.md#the-browser-editor-terminal-svg-editor)
opens an editor in your browser.

```sh
brew install --cask russmckendrick/tap/terminal-svg
```

Open it from Applications, or from a terminal:

```sh
terminal-svg app
terminal-svg app demo.cast     # or an ANSI dump, or any SVG terminal-svg made
```

## Library

The app opens on your recordings: yours and those an AI assistant made. They
are plain `.cast` files in `~/.local/share/terminal-svg/recordings`; choose
another folder in Settings. Right-click one to rename it, show it in Finder,
or move it to the Trash. Drop a file on the window to open it from anywhere
else.

## Record

Type a command in the bar at the top, or leave it empty for a shell, and
choose Record. It's a real terminal, so full-screen programs such as vim work.
Pause leaves time out of the recording, and Add mark leaves a flag on the
timeline to find later. The recording opens for editing when the program
ends, or when you choose Stop.

![Recording vim in the app](assets/app/recording.png)

## Timeline

Commands appear as blocks over a graph of how busy the screen is.

- **Click a command** to select it with its output, or drag along the top row
  to select any stretch. *Cut out* removes it, *Skip ahead* removes the wait
  but keeps what was printed, and *Keep only this* trims to it.
- **Drag either end** to trim. This changes what plays, not the recording.
- **Drag the lower row** to move the playhead.
- **Events** lists everything the recording holds. Change the text or time of
  an event, or add, move and delete events. Control characters are written as
  `\e \r \n \t \\ \xNN`.

Undo works for all of it, and nothing is written until you save.

![A stretch of the timeline selected, with the event table open above it](assets/app/timeline.png)

## Style, motion and clean up

**Style** has the theme, window, title, text and cursor. **Motion** has speed,
the longest pause, repeating and trim. **Clean up** lists anything that looks
like a password or key and masks it, masks any text or pattern you type, and
shortens pauses for good.

Masking knows the common formats of keys and tokens only. Look a recording
over yourself before you publish it.

## Export

| | |
|---|---|
| Animated SVG | plays in a README or web page |
| Light and dark SVG | follows the reader's setting |
| Still SVG | the moment under the playhead |
| PNG | the same, at 1×, 2× or 3× |

The sizes shown are the real ones. An SVG carries its recording and settings
inside it, so you can open it here later and carry on. That also means it
carries everything that was on screen, so Export warns you if it finds what
looks like a password or key.

![The export sheet with a light and dark SVG chosen](assets/app/export.png)

## Watch an assistant record

Connect Claude, or another assistant, with the
[MCP server](mcp.md); Settings has the command to copy. When it starts
recording, it shows up in the library, live. Open it to watch, and choose
Stop if it's doing something you don't want.

![Watching an AI assistant record a terminal](assets/app/assistant.png)

## About and updates

**About Terminal SVG**, in the app's menu, has the version, links, and
updates. The app asks GitHub for a new version a few seconds after it opens,
and once a day; turn that off there if you'd rather look yourself with *Check
for Updates…*. The request says nothing about you or your recordings, and
nothing is downloaded until you choose to.

| Installed with | Updates with |
|---|---|
| Homebrew | `brew upgrade --cask terminal-svg`, which About shows and can copy |
| the disk image | *Install update*, then *Restart* |

Before it replaces itself, the app checks the download against its published
checksum, that it's signed by the same developer as the copy you have, and
that macOS would open it. If anything is wrong, the app you have stays.

## Keys

| | |
|---|---|
| Space | play or pause |
| ← → | move to the last or next frame |
| Home, End | go to the start or end |
| ⌫ | cut out what is selected |
| ⌘Z, ⇧⌘Z | undo, redo |
| ⌘S, ⌘E | save, export |
| ⌘0, ⌘1 | fit the preview, or show it at full size |
| ⌘O, ⌘N, ⌘L | open a file, new recording, library |
| ⌘M | add a mark while recording |
| ⌘, | settings |
