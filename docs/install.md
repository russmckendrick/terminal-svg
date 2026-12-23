# Installing terminal-svg

terminal-svg is a command for macOS, Linux and Windows, and on Apple silicon
Macs an app as well. The font is baked in, there are no runtime dependencies,
and nothing else to install. Pick whichever route below suits.

## Homebrew (macOS and Linux)

```sh
brew install --cask russmckendrick/tap/terminal-svg
```

| On | You get |
|---|---|
| a Mac with Apple silicon, macOS 15 or later | [Terminal SVG.app](app.md), with the `terminal-svg` command, its man page and shell completions |
| an Intel Mac, or Linux | the `terminal-svg` command |

Upgrade with `brew upgrade terminal-svg`.

**Coming from 0.6 or earlier?** That was a formula. `brew update` moves you to
the cask by itself, or prints the two commands to run if you have never
installed a cask. The command stays where it was. Homebrew leaves the
old formula behind, unlinked; remove it with
`brew uninstall --formula --force terminal-svg`.

## The Mac app without Homebrew

Download `Terminal-SVG-<version>-arm64.dmg` from the
[releases page](https://github.com/russmckendrick/terminal-svg/releases),
open it, and drag Terminal SVG to Applications. It's signed and notarised by
Apple, and [updates itself](app.md#about-and-updates). To use the command from a terminal too, link it somewhere on your
`PATH`:

```sh
sudo ln -s "/Applications/Terminal SVG.app/Contents/MacOS/terminal-svg" /usr/local/bin/terminal-svg
```

## Prebuilt binaries from GitHub releases

Every tagged release on the
[releases page](https://github.com/russmckendrick/terminal-svg/releases)
ships a binary per platform, each with a matching `.sha256` checksum file:

| Platform | File |
|---|---|
| Linux x86_64 | `terminal-svg-linux-amd64` |
| Linux ARM64 | `terminal-svg-linux-arm64` |
| macOS Apple Silicon | `terminal-svg-darwin-arm64` |
| macOS Intel | `terminal-svg-darwin-amd64` |
| Windows x86_64 | `terminal-svg-windows-amd64.exe` |

The names are stable across releases, so
`https://github.com/russmckendrick/terminal-svg/releases/latest/download/<file>`
always fetches the newest version.

### Linux

```sh
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-linux-amd64
chmod +x terminal-svg-linux-amd64
sudo mv terminal-svg-linux-amd64 /usr/local/bin/terminal-svg
```

On ARM (Raspberry Pi, AWS Graviton, etc.) swap `amd64` for `arm64`. No
`sudo`? Put it somewhere on your own `PATH` instead, e.g.
`~/.local/bin/terminal-svg`.

The Linux binaries are glibc builds (`*-unknown-linux-gnu`) and run on any
mainstream distro from the last several years; on musl-based systems like
Alpine, [build from source](#building-from-source).

### macOS

Homebrew above is the easy path. To install the command alone, without the
app:

```sh
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-darwin-arm64
chmod +x terminal-svg-darwin-arm64
sudo mv terminal-svg-darwin-arm64 /usr/local/bin/terminal-svg
```

Use `darwin-amd64` on Intel Macs. The binaries are not notarized: fetched
with `curl` they run as-is, but if you download one through a browser,
Gatekeeper will quarantine it — clear that with:

```sh
xattr -d com.apple.quarantine terminal-svg
```

### Windows

In PowerShell:

```powershell
# Somewhere on your PATH — adjust to taste
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Programs\terminal-svg" | Out-Null
Invoke-WebRequest `
  -Uri https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-windows-amd64.exe `
  -OutFile "$env:LOCALAPPDATA\Programs\terminal-svg\terminal-svg.exe"
```

Then add that folder to your `PATH` if it isn't already (takes effect in new
terminals):

```powershell
[Environment]::SetEnvironmentVariable(
  "Path",
  [Environment]::GetEnvironmentVariable("Path", "User") + ";$env:LOCALAPPDATA\Programs\terminal-svg",
  "User")
```

The executable is unsigned, so SmartScreen may warn on first run —
"More info → Run anyway", or verify the checksum first (below) if you'd
rather not take a stranger's word for it.

### Verifying checksums

Each binary has a `<file>.sha256` next to it on the release page, containing
the SHA-256 in the standard `<hash>  <filename>` format.

```sh
# Linux
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-linux-amd64.sha256
sha256sum -c terminal-svg-linux-amd64.sha256

# macOS
curl -LO https://github.com/russmckendrick/terminal-svg/releases/latest/download/terminal-svg-darwin-arm64.sha256
shasum -a 256 -c terminal-svg-darwin-arm64.sha256
```

```powershell
# Windows — compare the two hashes by eye
(Get-FileHash terminal-svg-windows-amd64.exe -Algorithm SHA256).Hash.ToLower()
Get-Content terminal-svg-windows-amd64.exe.sha256
```

### Checking it works

```sh
terminal-svg --version
terminal-svg --list-themes
echo hello | terminal-svg -o hello.svg
```

## Shell completions and man page

On an Apple silicon Mac, Homebrew sets these up. Elsewhere the binary
generates its own completions — pick your shell:

```sh
# zsh (any directory on your $fpath works)
terminal-svg --completions zsh > ~/.zfunc/_terminal-svg

# bash
terminal-svg --completions bash > /usr/local/etc/bash_completion.d/terminal-svg

# fish
terminal-svg --completions fish > ~/.config/fish/completions/terminal-svg.fish
```

`elvish` and `powershell` are supported too. For a man page:

```sh
terminal-svg --man > /usr/local/share/man/man1/terminal-svg.1
# or read it without installing
terminal-svg --man | man -l -
```

## Building from source

You need a Rust toolchain (1.88 or newer);
[rustup](https://rustup.rs) is the usual way to get one. The JetBrainsMono
Nerd Font faces in `assets/fonts/` are vendored in the repo and baked into
the binary at build time, so there's nothing extra to fetch.

```sh
# Straight from GitHub
cargo install --git https://github.com/russmckendrick/terminal-svg

# Or from a checkout
git clone https://github.com/russmckendrick/terminal-svg
cd terminal-svg
cargo install --path .
```

For a smaller binary without the browser editor and the [MCP server](mcp.md),
add `--no-default-features`.

The Mac app needs Rust 1.100 or newer, Apple silicon and macOS 15:

```sh
./scripts/bundle.sh
open "target/bundle/Terminal SVG.app"
```

That copy is signed for your own Mac only.

Both put `terminal-svg` in `~/.cargo/bin`. For a binary without installing,
`cargo build --release` leaves it at `target/release/terminal-svg`.

## Uninstalling

- Homebrew: `brew uninstall --cask terminal-svg` (add `--zap` to remove the
  app's settings as well)
- The app: drag it to the Trash; its settings are in
  `~/Library/Application Support/Terminal SVG`
- Manual binary: delete it (`/usr/local/bin/terminal-svg` or wherever you
  put it)
- Cargo: `cargo uninstall terminal-svg`

On the command line, terminal-svg writes nothing beyond the files you ask it
for — no caches to clean up. Recordings made in the [app](app.md) or through
an [AI assistant](mcp.md) are in `~/.local/share/terminal-svg/recordings`; look
through them before you delete that folder. If you created a config file
(`~/.config/terminal-svg/config.toml`), delete it too.
