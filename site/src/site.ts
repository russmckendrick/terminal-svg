// The install commands, and the words used in more than one place.
//
// The site describes terminal-svg 1.0, with its Mac app and MCP server, so
// publish it with that release and not before.
import { getLatest, REPO_URL } from "./lib/releases";

const files = `${REPO_URL}/releases/latest/download/terminal-svg`;

const newest = await getLatest();
/** The newest release, once there is one that has everything described here */
export const latest =
  Number(newest?.tag.match(/^v(\d+)/)?.[1] ?? 0) >= 1 ? newest : null;

export const words = {
  needs:
    "On Apple silicon with macOS 15 or later this is the app and the command. On Intel Macs and Linux it is the command alone.",
  description:
    "terminal-svg records a terminal session and saves it as an animated SVG for a README, docs or web page. Mac app, command line and MCP server.",
};

/** Ways to install: name, what it is for, the commands, and the prompt */
export type Way = {
  id: string;
  name: string;
  note: string;
  lines: string[];
  prompt?: string;
};
export const ways: Way[] = [
  {
    id: "brew",
    name: "Homebrew",
    note: "macOS and Linux",
    lines: ["brew install --cask russmckendrick/tap/terminal-svg"],
  },
  {
    id: "linux",
    name: "Linux",
    note: "x86_64. For ARM, change amd64 to arm64",
    lines: [
      `curl -fL ${files}-linux-amd64 -o terminal-svg`,
      "chmod +x terminal-svg",
      "sudo mv terminal-svg /usr/local/bin/",
    ],
  },
  {
    id: "windows",
    name: "Windows",
    note: "In PowerShell",
    lines: [
      `Invoke-WebRequest ${files}-windows-amd64.exe -OutFile terminal-svg.exe`,
    ],
    prompt: ">",
  },
  {
    id: "cargo",
    name: "Cargo",
    note: "With Rust 1.88 or newer",
    lines: [
      "cargo install --git https://github.com/russmckendrick/terminal-svg",
    ],
  },
];

/** How to add the MCP server to each assistant */
const json = [
  "{",
  '  "mcpServers": {',
  '    "terminal-svg": {',
  '      "command": "/opt/homebrew/bin/terminal-svg",',
  '      "args": ["mcp"]',
  "    }",
  "  }",
  "}",
];
export const assistants: Way[] = [
  {
    id: "claude",
    name: "Claude Code",
    note: "In a terminal",
    lines: ["claude mcp add --scope user terminal-svg -- terminal-svg mcp"],
  },
  {
    id: "codex",
    name: "Codex",
    note: "In a terminal",
    lines: ["codex mcp add terminal-svg -- terminal-svg mcp"],
  },
  {
    id: "gemini",
    name: "Gemini CLI",
    note: "In a terminal",
    lines: ["gemini mcp add --scope user terminal-svg terminal-svg mcp"],
  },
  {
    id: "vscode",
    name: "VS Code",
    note: "In a terminal",
    lines: [
      `code --add-mcp '{"name":"terminal-svg","command":"terminal-svg","args":["mcp"]}'`,
    ],
  },
  {
    id: "cursor",
    name: "Cursor",
    note: "~/.cursor/mcp.json",
    lines: json,
    prompt: "",
  },
  {
    id: "desktop",
    name: "Claude Desktop",
    note: "claude_desktop_config.json",
    lines: json,
    prompt: "",
  },
];
