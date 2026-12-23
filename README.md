<h1 align="center">
  <img src="docs/assets/logo-lockup-animated.svg" width="420" alt="terminal-svg">
</h1>

<p align="center">Record a terminal and turn it into an animated SVG. A Mac app, a command, and an MCP server in one.</p>

<p align="center">
  <a href="https://terminal-svg.dev"><img src="docs/assets/banner.svg" width="100%" alt="The words Record your terminal, drawn in a terminal with a red sun behind them and water below"></a><br>
  <sub>A Python program drew this in a terminal, and terminal-svg saved it. <a href="https://terminal-svg.dev">See it move</a>.</sub>
</p>

![terminal-svg rendering a starship prompt and cargo build output](docs/assets/hero.svg)

Point it at a command, a file, or a pipe and it produces an SVG with window
chrome (macOS, Windows 11, or Ubuntu style), your favourite colour scheme, and — the part that makes it
"perfect" — a **subsetted JetBrains Mono Nerd Font embedded in the SVG itself**,
so it renders identically everywhere: GitHub READMEs, blog posts, browsers on
machines with no fonts installed. The image above is terminal-svg's own output.

## Why another one?

Tools in this space usually either regex-strip ANSI codes (breaking progress
bars and cursor movement) or reference system fonts (breaking alignment on
every machine that doesn't have the font). terminal-svg does neither:

- **Real terminal emulation** — output is fed through a proper VT state
  machine ([avt](https://github.com/asciinema/avt), the engine behind
  asciinema). Carriage-return progress bars, `ESC[K` clears, and cursor-up
  repaints all resolve to exactly the final screen a real terminal would show.
- **Per-screenshot font subsetting** — only the glyphs actually used are
  embedded (as WOFF2), typically adding just a few KB. Box-drawing characters
  align seamlessly, Nerd Font powerline segments just work, and wide CJK
  characters occupy exactly two cells.
- **Emoji stay emoji** — colour emoji can't live in a monochrome font subset,
  so they're emitted as their own explicitly-positioned text runs and render
  through the viewer's native emoji font without knocking later columns out
  of alignment.

## The Mac app

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/app/editor-dark.png"><img src="docs/assets/app/editor.png" alt="The Terminal SVG app with a recording open: the preview, its timeline, and the style controls"></picture>

Record a shell or a full-screen program, cut out the fumbles on a timeline,
pick a theme and a window, mask anything that looks like a password, and
export an animated SVG, a still, or a PNG. The preview matches the file you
get. It needs macOS 15 or later on Apple silicon:

```sh
brew install --cask russmckendrick/tap/terminal-svg
```

| | |
|---|---|
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/app/recording-dark.png"><img src="docs/assets/app/recording.png" alt="Recording vim in the app"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/app/library-dark.png"><img src="docs/assets/app/library.png" alt="The library, with recordings made by you and by an AI assistant"></picture> |
| Record a shell or a full-screen program | Everything you've recorded, in one place |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/app/export-dark.png"><img src="docs/assets/app/export.png" alt="The export sheet with a light and dark SVG chosen"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/assets/app/assistant-dark.png"><img src="docs/assets/app/assistant.png" alt="Watching an AI assistant record a terminal, live"></picture> |
| Export an SVG that follows the reader's light or dark mode | Watch an AI assistant record, and stop it |

That installs the app and the `terminal-svg` command. The
[app guide](docs/app.md) covers the rest; everything below works from the
command line, on macOS, Linux and Windows.

## Usage

```sh
# Run a command in a PTY (it sees a real TTY, so colours are on)
terminal-svg -- lsd -la
terminal-svg --title "help" -o help.svg -- terminal-svg --help

# Pipe ANSI output through it
ls --color=always | terminal-svg -o ls.svg

# Render a captured ANSI dump
terminal-svg dump.ansi -t nord -o dump.svg
```

## Recording animated SVGs

`terminal-svg rec` drops you into your shell, records everything, and renders
an **animated SVG** replaying the session when you exit — a GIF-quality demo
at a fraction of the size, with real selectable text, that plays anywhere an
`<img>` tag does (GitHub READMEs included, no JavaScript).

![animated demo: typing a deploy command, spinner, progress bar, and a boxed result panel](docs/assets/demo.svg)

*The image above is a 42 KB animated SVG ([docs/assets/demo.cast](docs/assets/demo.cast)
rendered by terminal-svg itself) — typing, a spinner, and a carriage-return
progress bar all replayed from real timing data, with the font embedded.*

```sh
# Record an interactive session ($SHELL); exit the shell to finish
terminal-svg rec -o demo.svg

# Record a single command instead of a shell
terminal-svg rec -o help.svg -- terminal-svg --help

# Tweak the replay without re-recording: rec keeps an asciicast next to
# the SVG (demo.cast above), and .cast files render directly
terminal-svg demo.cast -t github-dark -o demo-dark.svg
terminal-svg demo.cast --speed 2 --no-loop -o demo-fast.svg
```

## The SVG is its own source

Every SVG carries its recording (compressed, in a `<metadata>` block
browsers ignore) plus the options it was rendered with. Lose the `.cast`
and nothing is lost — the SVG re-renders and the recording extracts,
byte-for-byte:

```sh
# Re-render an existing SVG with different options; flags you pass win,
# everything else stays as the original render had it
terminal-svg demo.svg -t nord --speed 2 -o demo-nord.svg

# Recover the recording (or the captured ANSI bytes, for screenshots)
terminal-svg extract demo.svg -o demo.cast
```

The embedded source means the SVG contains everything that was captured —
including anything a program echoed. `--no-embed-source` (flag or config
key) turns it off, and `terminal-svg edit` scrubs a recording first. Note
that SVG optimizers (svgo and friends) strip `<metadata>`, which forfeits
the round trip.

## Cleaning up a recording

`terminal-svg edit` fixes a take without re-recording it — the output
stays a standard asciicast (v2 in, v2 out; v3 in, v3 out):

```sh
# Mask a leaked token (matched even when split across events, in both
# the output and keystroke streams), drop a fumble, tame the pauses
terminal-svg edit demo.cast \
  --redact 'ghp_[A-Za-z0-9]+' \
  --cut 12.5-20 \
  --max-pause 1.5 \
  -o clean.cast
```

Matches are masked with `*` per character so layout and timing are
untouched. (Text drawn out of order with cursor movement can still evade a
regex — eyeball the result.)

## Editing by eye

On a Mac with the app, `terminal-svg app demo.cast` opens a recording in it.
Everywhere else, `terminal-svg editor` opens an editor in your browser, with a
live preview of every option and a table of the recording's events. Both take
a recording, an ANSI dump, or any SVG terminal-svg made, and both save the
edited recording inside the SVG.

```sh
terminal-svg app demo.cast             # the Mac app
terminal-svg editor demo.cast          # the browser editor
terminal-svg editor demo.svg -o v2.svg # re-edit a shipped SVG
```

## Let an AI assistant record it

`terminal-svg mcp` gives an AI assistant a terminal it can record. Ask for a
demo and it types the commands, waits for each one, renders the result, and
checks a preview before handing it over.

![vim opens, a short Python program is typed, and running it says hello to three people](docs/assets/mcp-demo.svg)

*Recorded through the MCP server: every key here was typed by a tool call.*

Add it to your assistant:

```sh
# Claude Code
claude mcp add --scope user terminal-svg -- terminal-svg mcp

# Codex
codex mcp add terminal-svg -- terminal-svg mcp

# Gemini CLI
gemini mcp add --scope user terminal-svg terminal-svg mcp

# VS Code
code --add-mcp '{"name":"terminal-svg","command":"terminal-svg","args":["mcp"]}'
```

For Cursor, add this to `~/.cursor/mcp.json`. For Claude Desktop, add it to
[`claude_desktop_config.json`](docs/mcp.md#claude-desktop). Use the path that
`which terminal-svg` prints, and restart the app afterwards.

```json
{
  "mcpServers": {
    "terminal-svg": {
      "command": "/opt/homebrew/bin/terminal-svg",
      "args": ["mcp"]
    }
  }
}
```

Then: *"Record a demo of our install steps and put it in the README."* Other
clients, the tools, and what to know about safety are in the
[MCP guide](docs/mcp.md). With the Mac app open you can watch it happen, and
stop it.

## Recordings are asciicasts

Recordings are standard [asciicast v2](https://docs.asciinema.org/manual/asciicast/v2/)
files — `asciinema play demo.cast` works, and existing asciinema recordings
(v2 or v3, so anything asciinema 3 records) render with plain
`terminal-svg session.cast`; `-t auto` renders a v3 cast with the palette
of the terminal it was recorded in. Long pauses are capped at 2s
(`--idle-time-limit`), bursts are coalesced to ≤30fps, identical frames are
deduplicated, and repeated rows are shared across frames via `<defs>`/`<use>`,
so even minute-long sessions stay compact. The animation loops with a 1.5s
hold on the last frame; `--no-loop` plays once and freezes, and `--static`
renders just the final screen. Viewers with `prefers-reduced-motion` set
see the final frame as a still poster instead of the animation, and
`--cursor` picks the cursor shape (`block`, `bar`, `underline`, `none`).

### Options

The highlights below; every flag, with behaviour notes and recipes, is in
the [CLI reference](docs/usage.md).

| Flag | Default | |
|---|---|---|
| `-o, --output` | `terminal.svg` | a `.png` name writes a PNG still; `-` writes to stdout |
| `--scale` | 2 | pixels per SVG unit when writing a PNG |
| `-t, --theme` | `dracula` | built-in name, path to a `.toml`, or `auto` (asciicast v3's embedded palette) |
| `--theme-light` / `--theme-dark` | | dual-theme SVG switched by `prefers-color-scheme`, static or animated |
| `--chrome` | `macos` | window style: `macos`, `windows`, `ubuntu`, `none` |
| `--title` | auto | falls back to the title the program set (OSC 0/2), then the command string |
| `--title-emoji` | 📁 for paths | emoji before the title; `""` disables |
| `-c, --cols` / `-r, --rows` | 80 × 24 | PTY size; image height follows content |
| `--font-size` / `--line-height` | 14 / 1.2 | chrome is fixed-size and doesn't scale with the font |
| `--padding` / `--margin` | 10 / 24 | margin is 0 with `--no-shadow` |
| `--no-window` | | bare rounded panel, no chrome (alias for `--chrome none`) |
| `--no-background` | | transparent: no window body, chrome, or shadow |
| `--no-shadow` | | |
| `--no-font-embed` | | reference system fonts instead |
| `--no-embed-source` | | don't embed the recording in the SVG (see above) |
| `--timeout <secs>` | | kill the PTY command after N seconds |
| `--list-themes` | | |

Titles are auto-detected: `--title` wins, then the recording's own title,
then the last directory the shell reported via OSC 0/2 (shown Ghostty-style
as `📁 ~/Code/blog`), then the command string.

Personal defaults go in `~/.config/terminal-svg/config.toml` (flags always
win), and `terminal-svg --completions <shell>` generates shell completions
— see [installation](docs/install.md) and the
[CLI reference](docs/usage.md).

```sh
# GitHub README demo that follows the viewer's light/dark mode — works
# animated or with --static, at barely any size cost over one theme
terminal-svg demo.cast --theme-light github-light --theme-dark github-dark

# Faithful Windows PowerShell and Ubuntu GNOME Terminal windows
terminal-svg --chrome windows -t powershell -- pwsh -c 'Get-ChildItem'
terminal-svg --chrome ubuntu -t ubuntu -- lsd -la
```

![Windows PowerShell chrome](docs/assets/chrome-windows.svg)
![Ubuntu GNOME Terminal chrome](docs/assets/chrome-ubuntu.svg)

Animation options (for `rec` and `.cast` input):

| Flag | Default | |
|---|---|---|
| `--idle-time-limit <secs>` | 2 | cap pauses between events |
| `--speed <n>` | 1 | playback speed multiplier |
| `--no-loop` | | play once and hold the last frame |
| `--static` | | render only the final screen |
| `--at <secs>` | | render the screen at this point in the recording (implies `--static`) |
| `--cast <path>` | output stem + `.cast` | where `rec` saves the recording |
| `-c` / `-r` (rec) | current terminal size | recorded PTY size |

### Themes

`dracula` (default), `catppuccin-mocha`, `nord`, `tokyo-night`, `github-dark`,
`github-light`, `solarized-dark`, plus `powershell` (the classic conhost navy
with the Campbell palette) and `ubuntu` (aubergine + Tango) to pair with the
matching chrome styles.

![SGR styles in catppuccin-mocha](docs/assets/styles-catppuccin.svg)
![box drawing in github-light](docs/assets/boxes-light.svg)

Custom themes are a small TOML file (16 ANSI colours + foreground/background,
optional chrome overrides) — see the [theme format reference](docs/themes.md):

```sh
terminal-svg -t my-theme.toml -- htop
```

## Installing

There's nothing else to install: no runtime dependencies, fonts included. The full
walkthrough (checksums, PATH setup, ARM builds) is in the
[installation guide](docs/install.md); the short version:

**Homebrew** (macOS and Linux):

```sh
brew install --cask russmckendrick/tap/terminal-svg
```

On an Apple silicon Mac that's the app with the command inside it. On an Intel
Mac or Linux it's the command alone.

**Prebuilt binaries** — every [release](https://github.com/russmckendrick/terminal-svg/releases)
ships binaries with stable names, so `releases/latest/download/` always
grabs the newest:

```sh
# Linux (swap amd64 for arm64 on ARM)
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-linux-amd64
chmod +x terminal-svg-linux-amd64 && sudo mv terminal-svg-linux-amd64 /usr/local/bin/terminal-svg

# macOS (darwin-arm64 for Apple Silicon, darwin-amd64 for Intel)
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-darwin-arm64
chmod +x terminal-svg-darwin-arm64 && sudo mv terminal-svg-darwin-arm64 /usr/local/bin/terminal-svg
```

On Windows, download
[terminal-svg-windows-amd64.exe](https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-windows-amd64.exe),
rename it `terminal-svg.exe`, and put it somewhere on your `PATH` —
[step-by-step PowerShell instructions](docs/install.md#windows) in the guide.
Every binary has a `.sha256` next to it on the release page if you want to
[verify the download](docs/install.md#verifying-checksums).

**From source** (Rust 1.88+, or 1.100+ for the Mac app):

```sh
cargo install --git https://github.com/russmckendrick/terminal-svg
```

## Building

```sh
cargo build --release           # the command, the browser editor and the MCP server
./scripts/bundle.sh             # Terminal SVG.app, for this Mac (Apple silicon)
```

The JetBrainsMono Nerd Font Mono faces in [assets/fonts/](assets/fonts/)
(SIL OFL) are compressed at build time and baked into the binary — no runtime
dependencies, nothing to install.

Development loop:

```sh
cargo test                      # unit + golden + PTY integration tests
UPDATE_GOLDEN=1 cargo test      # refresh golden SVGs after rendering changes
./scripts/gallery.sh            # render all fixtures × themes → gallery.html
```

## How it works

The short version below; the full walkthrough (including the two
renderer-compatibility rules that keep columns aligned everywhere) is in
[docs/architecture.md](docs/architecture.md).

1. **Capture** — spawn the command in a pseudo-terminal
   ([portable-pty](https://crates.io/crates/portable-pty)) or read bytes from
   stdin/file.
2. **Interpret** — feed everything through avt; read back the final grid
   (scrollback + screen), resolve inverse/faint/palette colours, and merge
   adjacent same-style cells into runs.
3. **Render** — lay the grid out with metrics read from the actual bundled
   font (ttf-parser), draw background rects, text runs, and decoration lines
   (CSS `text-decoration` is unreliable across SVG renderers, so underlines
   are real `<line>` elements), wrap it in window chrome.
4. **Embed** — collect the glyphs used per weight, subset with
   [allsorts](https://crates.io/crates/allsorts) (keeping a Unicode cmap —
   browsers reject fonts without one), encode to WOFF2
   ([ttf2woff2](https://crates.io/crates/ttf2woff2), pure Rust), and inline
   as a base64 `@font-face`.

## Documentation

- [Installation guide](docs/install.md) — Homebrew, release binaries for
  macOS/Linux/Windows, checksum verification, building from source
- [The Mac app](docs/app.md) — recording, editing and exporting
- [CLI reference](docs/usage.md) — every flag, all subcommands, and recipes
- [MCP guide](docs/mcp.md) — recording with an AI assistant
- [Themes](docs/themes.md) — the built-ins and the custom TOML format
- [Architecture](docs/architecture.md) — the full pipeline walkthrough
- [Scripts](scripts/README.md) — the development helpers in [scripts/](scripts/)
- [terminal-svg.dev](https://terminal-svg.dev) — theme gallery, built from
  [site/](site/)

## License

MIT. Bundled fonts are licensed under the SIL Open Font License —
see [assets/fonts/OFL.txt](assets/fonts/OFL.txt).
