# Recording with an AI assistant

`terminal-svg mcp` lets an AI assistant record your terminal for you. Ask for
"a demo of our install steps, in the README" and it opens a terminal, types
the commands, waits for each one, renders the result, and looks at a preview
before handing it over.

It speaks the [Model Context Protocol](https://modelcontextprotocol.io) on
stdin and stdout, so it works with any client that can start a local MCP
server. The assistant starts it; you don't run it by hand.

## Setting it up

Install terminal-svg first, then add it to your assistant. Each command below
adds it for all your projects.

### Claude Code

```sh
claude mcp add --scope user terminal-svg -- terminal-svg mcp
```

### Codex

```sh
codex mcp add terminal-svg -- terminal-svg mcp
```

### Gemini CLI

```sh
gemini mcp add --scope user terminal-svg terminal-svg mcp
```

### VS Code

```sh
code --add-mcp '{"name":"terminal-svg","command":"terminal-svg","args":["mcp"]}'
```

### Cursor

Add this to `~/.cursor/mcp.json`. If the file already lists other servers, add
only the `terminal-svg` part.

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

Desktop apps often don't see your shell's `PATH`, so give the full path to the
command (`which terminal-svg` prints it). Restart the app afterwards.

### Claude Desktop

Add the same JSON as for Cursor to `claude_desktop_config.json`, then restart
the app. The file is in:

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/Claude/` |
| Linux | `~/.config/Claude/` |
| Windows | `%APPDATA%\Claude\` |

### Other assistants

Any client that can start a local MCP server over stdin and stdout will work.
The command is `terminal-svg` and its one argument is `mcp`.

## What to ask for

- "Record a demo of `./setup.sh` and put it at the top of the README."
- "Take a screenshot of the test run in the nord theme."
- "Make that one follow the reader's light or dark mode."
- "Cut the bit where the download hangs and shorten the pauses."

## The tools

| Tool | What it does |
|---|---|
| `capture` | runs one command and saves a still picture of its output |
| `record_start` | opens a terminal and starts recording it |
| `record_input` | types text or presses keys, waits for the result, and reads the screen |
| `record_stop` | finishes the recording and saves it |
| `edit` | masks secrets, cuts stretches of time, shortens pauses; always into a copy |
| `render` | makes an animated SVG, a still SVG, or a PNG, and returns a preview |
| `list_recordings` | lists what's saved, newest first |

Typing is paced like a person's, so a demo doesn't look pasted. `render`
takes the same look options as the command line, and starts from the defaults
in your [config file](usage.md#configuration-file).

On Windows `capture`, `edit`, `render` and `list_recordings` work; the
`record_` tools need macOS or Linux, as `terminal-svg rec` does.

## Watching in the Mac app

With [Terminal SVG](app.md) open, a recording appears in the library as soon
as an assistant starts it. Open it to see the terminal live, with what the
assistant typed and what it's waiting for. Stop it there and the recording is
kept, and the assistant is told that you stopped it.

![Watching an AI assistant record a terminal](assets/app/assistant.png)

## Where recordings go

Recordings are plain `.cast` files in
`~/.local/share/terminal-svg/recordings` (`$XDG_DATA_HOME` is respected).
Choose another folder with `--library <PATH>`, or for good in the config
file:

```toml
library = "~/Recordings"
```

Images are saved wherever the assistant is asked to put them, or beside the
recording. It can't replace an existing file that terminal-svg didn't make
unless it says explicitly that it means to.

## What to know before you use it

**Commands run for real**, as you, on your machine, in your login shell.
This is a terminal, not a sandbox. Your client asks before using a tool; keep
that on unless you trust what it's being asked to do.

**Everything on screen is recorded**, and an SVG carries its whole recording
inside it. Each recording is checked for things that look like credentials
(API keys, tokens, private keys, passwords in URLs), and the assistant is
told what was found and when, so it can mask them. The check knows common
formats only. Look at a recording yourself before you publish it.

**Sessions end by themselves** after ten minutes unless a longer limit is
asked for, and when the assistant disconnects. Whatever was recorded up to
then is kept.
