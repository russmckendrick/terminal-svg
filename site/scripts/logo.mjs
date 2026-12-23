// Draw the logo: every version of it, from the shapes below.
//
//     node scripts/logo.mjs path/to/terminal-svg
//
// The mark is a prompt and a playhead. What the playhead hasn't reached yet is
// darker. Needs macOS, for sips.
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { create } from "fontkitten";

const site = fileURLToPath(new URL("..", import.meta.url));
const assets = join(site, "../docs/assets");
const save = (to, text) => writeFileSync(to, text.trimStart());

const PAPER = "#fffdf8";
const RED = "#f0583e";
const shades = `
    <linearGradient id="played" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="64"><stop offset="0" stop-color="#463f36"/><stop offset="1" stop-color="#211e1a"/></linearGradient>
    <linearGradient id="next" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="64"><stop offset="0" stop-color="#28241f"/><stop offset="1" stop-color="#100f0d"/></linearGradient>`;
const box = (r) =>
  `<clipPath id="box"><rect width="64" height="64" rx="${r}"/></clipPath>`;
const prompt = (x, reach, weight) =>
  `<path d="M${x} ${32 - reach} ${x + reach} 32 ${x} ${32 + reach}" fill="none" stroke="${PAPER}" stroke-width="${weight}" stroke-linecap="round" stroke-linejoin="round"/>`;
// Its line is four wide and starts on a multiple of four, so it is one clean
// pixel at 16 px and two at 32
const head = `<path d="M33 0h18v9.6a3 3 0 0 1-.9 2.1L44 17.8V64h-4V17.8l-6.1-6.1a3 3 0 0 1-.9-2.1z" fill="${RED}"/>`;
const edge = (r) =>
  `<rect x=".5" y=".5" width="63" height="63" rx="${r - 0.5}" fill="none" stroke="#fff" stroke-opacity=".11"/>`;
const next = `<path d="M42 0h150v64H42z" fill="url(#next)"/>`;
const chevron = prompt(14, 11.5, 7);

const mark = (r, style = "") => `
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>${shades}
    ${box(r)}
  </defs>${style}
  <g clip-path="url(#box)">
    <path d="M0 0h64v64H0z" fill="url(#played)"/>
    ${chevron}
    <g class="play">${next}${head}</g>
  </g>${r ? `\n  ${edge(r)}` : ""}
</svg>
`;
save(join(assets, "logo-mark.svg"), mark(14.4).replace(' class="play"', ""));

// Fewer, thicker parts, for 16 and 20 px
const small = `
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs>${shades}
    ${box(14.4)}
  </defs>
  <g clip-path="url(#box)">
    <path d="M0 0h64v64H0z" fill="url(#played)"/>
    ${prompt(12, 12, 8.5)}
    <path d="M44 0h20v64H44z" fill="url(#next)"/>
    <path d="M36 0h16v12l-4 4v48h-8V16l-4-4z" fill="${RED}"/>
  </g>
</svg>
`;
save(join(assets, "logo-mark-small.svg"), small);
save(join(site, "public/favicon.svg"), small);

// It plays across, waits, and winds back. At rest it is the mark.
save(
  join(assets, "logo-mark-animated.svg"),
  mark(
    14.4,
    `
  <style>
    .play { animation: play 5s infinite }
    @keyframes play {
      0%, 4% { transform: translateX(-54px); animation-timing-function: cubic-bezier(.3, 0, .2, 1) }
      26%, 88% { transform: none; animation-timing-function: cubic-bezier(.6, 0, .3, 1) }
      97%, 100% { transform: translateX(-54px) }
    }
    @media (prefers-reduced-motion: reduce) { .play { animation: none } }
  </style>`,
  ),
);

// The mark and the name, in the terminal's own font, drawn as shapes
const font = create(
  readFileSync(
    join(site, "../assets/fonts/JetBrainsMonoNerdFontMono-Bold.ttf"),
  ),
);
const SIZE = 45;
const by = SIZE / font.unitsPerEm;
const LEFT = 82;
const round = (n) => Number(n.toFixed(2));
const letters = [..."terminal-svg"].map((c, i) => {
  const glyph = font.glyphForCodePoint(c.codePointAt(0));
  const step = glyph.advanceWidth * by;
  const x = LEFT + i * step;
  const d = glyph.path.commands
    .map(({ command, args }) => {
      const at = args.map((v, k) => round(k % 2 ? 47.5 - v * by : x + v * by));
      return (
        {
          moveTo: "M",
          lineTo: "L",
          quadraticCurveTo: "Q",
          bezierCurveTo: "C",
          closePath: "Z",
        }[command] + at.join(" ")
      );
    })
    .join("");
  return { d, middle: x + step * 0.5, end: x + step };
});
const wide = Math.ceil(letters.at(-1).end + 16);
const FAR = letters.at(-1).end + 5 - 42;
const lockup = (moving) => `
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${wide} 64" role="img" aria-label="terminal-svg">
  <defs>${shades}
    ${box(14.4)}
  </defs>
  <style>
    .name { fill: #1a1917 }
    @media (prefers-color-scheme: dark) { .name { fill: #f3eee4 } }${
      moving
        ? `
    .play { animation: play 7s infinite }
    .name path { animation: 7s step-end infinite }
    @keyframes play {
      0%, 6% { transform: none; animation-timing-function: linear }
      34%, 42% { transform: translateX(${round(FAR)}px); animation-timing-function: cubic-bezier(.6, 0, .2, 1) }
      54%, 100% { transform: none }
    }
${letters
  .map((l, i) => {
    const at = round(6 + (28 * (l.middle - 42)) / FAR);
    return `    @keyframes l${i} { 0% { opacity: 0 } ${at}% { opacity: 1 } ${round(95 - (letters.length - i) * 0.35)}% { opacity: 0 } }\n    .name path:nth-child(${i + 1}) { animation-name: l${i} }`;
  })
  .join("\n")}
    @media (prefers-reduced-motion: reduce) { .play, .name path { animation: none } }`
        : ""
    }
  </style>
  <g clip-path="url(#box)">
    <path d="M0 0h64v64H0z" fill="url(#played)"/>
    ${chevron}
    <g${moving ? ' class="play"' : ""}>${next}</g>
  </g>
  ${edge(14.4)}
  <g class="name">${letters.map((l) => `<path d="${l.d}"/>`).join("")}</g>
  <g${moving ? ' class="play"' : ""}>${head}</g>
</svg>
`;
save(join(assets, "logo-lockup.svg"), lockup(false));
save(join(assets, "logo-lockup-animated.svg"), lockup(true));

// iOS rounds the corners itself, so this one is square
const square = join(site, "touch.tmp.svg");
save(square, mark(0).replace(' class="play"', ""));
execFileSync(
  "sips",
  [
    "-s",
    "format",
    "png",
    "-z",
    "180",
    "180",
    square,
    "--out",
    join(site, "public/apple-touch-icon.png"),
  ],
  { stdio: "ignore" },
);
rmSync(square);

// The README's wordmark is terminal-svg's own output, so it is a recording: the
// name is typed, and a red bar goes along in front of it like the playhead
const bar = "\x1b[31m┃\x1b[0m\b";
const typed = [
  0.9, 1.03, 1.12, 1.26, 1.38, 1.46, 1.59, 1.73, 1.98, 2.11, 2.22, 2.34,
];
const events = [
  [0, `\x1b[?25l\x1b[1m❯\x1b[0m ${bar}`],
  ...typed.map((t, i) => [t, `\x1b[1m${"terminal-svg"[i]}\x1b[0m${bar}`]),
  ...[3, 3.6, 4.2, 4.8].map((t, i) => [t, i % 2 ? bar : " \b"]),
  [6.3, ""],
];
save(
  join(assets, "logo.cast"),
  [
    { version: 2, width: 16, height: 1, title: "terminal-svg" },
    ...events.map(([t, s]) => [t, "o", s]),
  ]
    .map((l) => JSON.stringify(l))
    .join("\n") + "\n",
);
execFileSync(
  process.argv[2],
  [
    "logo.cast",
    "-o",
    "logo.svg",
    "--no-background",
    "--font-size",
    "28",
    "--idle-time-limit",
    "3",
    "--cursor",
    "none",
    "--theme-light",
    "../../site/scripts/look/paper.toml",
    "--theme-dark",
    "../../site/scripts/look/ink.toml",
  ],
  { cwd: assets, stdio: ["ignore", "ignore", "inherit"] },
);
