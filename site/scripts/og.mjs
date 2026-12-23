// Draw public/og.png, the picture shown when a page is shared. Needs Google
// Chrome, and nothing from npm.
//
//     node scripts/og.mjs
import { execFileSync } from "node:child_process";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const site = fileURLToPath(new URL("..", import.meta.url));
const font = readFileSync(
  join(
    site,
    "node_modules/@fontsource-variable/instrument-sans/files/instrument-sans-latin-wght-normal.woff2",
  ),
).toString("base64");
const shot = readFileSync(join(site, "src/assets/out/log-still.svg")).toString(
  "base64",
);
const page = join(site, "og.tmp.html");
writeFileSync(
  page,
  `<meta charset="utf-8"><style>
  @font-face { font-family: S; font-weight: 400 700; src: url(data:font/woff2;base64,${font}) }
  body { margin: 0; width: 1200px; height: 630px; overflow: hidden; background: #fffdf8; color: #1a1917; font: 600 124px/1 S; letter-spacing: -0.058em; text-align: center }
  h1 { margin: 54px 0 34px; font: inherit }
  img { width: 800px; border-radius: 14px; box-shadow: 0 40px 90px -30px rgb(60 45 20 / 0.4) }
</style><h1>Record your terminal.</h1><img src="data:image/svg+xml;base64,${shot}">`,
);
execFileSync(
  process.env.CHROME ??
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  [
    "--headless",
    "--hide-scrollbars",
    "--force-device-scale-factor=1",
    "--window-size=1200,630",
    "--virtual-time-budget=2000",
    `--screenshot=${join(site, "public/og.png")}`,
    `file://${page}`,
  ],
  { stdio: "ignore" },
);
rmSync(page);
