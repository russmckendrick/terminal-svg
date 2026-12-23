// The one place that decides whether the site talks about terminal-svg 1.0,
// with its Mac app and MCP server, as something coming or something here.
//
//   "auto"    here as soon as GitHub has a published v1.0.0 or later. The
//             release workflow deploys the site after it publishes, so there
//             is nothing to do on the day.
//   "coming"  always coming
//   "out"     always here. Change to this once 1.0.0 is out, so a build that
//             can't reach GitHub doesn't go back to saying it is coming.
//
// To look at the other state: SITE_APP=out pnpm dev
import { getLatest, REPO_URL } from "./lib/releases";

const APP: "auto" | "coming" | "out" = "auto";

const mode = import.meta.env.SITE_APP ?? APP;
export const latest = await getLatest();
export const out =
  mode === "out" ||
  (mode === "auto" && Number(latest?.tag.match(/^v(\d+)/)?.[1] ?? 0) >= 1);

const files = `${REPO_URL}/releases/latest/download/terminal-svg`;

/** Docs about things that arrive with 1.0 */
export const newInOne = ["mcp"];

export const words = {
  needs: "Free, for Apple silicon Macs on macOS 15 or later.",
  heroNote: out
    ? "Free, for Apple silicon Macs on macOS 15 or later."
    : "The Mac app is coming in version 1.0. The command line is ready now.",
  heroButton: out ? "Get the Mac app" : "Get the command line",
  navButton: out ? "Get it" : "Install",
  description: out
    ? "A Mac app that records your terminal and saves it as an SVG that plays in a README, your docs or any web page. Also a command, and an MCP server."
    : "Record a terminal and save it as an SVG that plays in a README, your docs or any web page. A command for macOS, Linux and Windows, with a Mac app on the way.",
};

/** Ways to install: name, what it is for, the commands, and the prompt */
export type Way = {
  id: string;
  name: string;
  note: string;
  lines: string[];
  prompt?: string;
};
const app: Way = {
  id: "mac",
  name: "Mac app",
  note: "The app and the command, on Apple silicon",
  lines: ["brew install --cask russmckendrick/tap/terminal-svg"],
};
export const ways: Way[] = [
  ...(out ? [app] : []),
  {
    id: "brew",
    name: "Homebrew",
    note: out ? "The command, on Linux and Intel Macs" : "macOS and Linux",
    lines: ["brew install russmckendrick/tap/terminal-svg"],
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
