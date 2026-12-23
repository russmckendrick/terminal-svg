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
const shot = Buffer.from(
  // No hairlines between its blocks
  readFileSync(join(site, "src/assets/out/sunrise-still.svg"), "utf8").replace(
    "<svg ",
    '<svg shape-rendering="crispEdges" ',
  ),
).toString("base64");
const logo = Buffer.from(
  // Its light-on-dark colours, whatever this computer is set to
  readFileSync(join(site, "../docs/assets/logo-lockup.svg"), "utf8").replace(
    "fill: #1a1917",
    "fill: #f3eee4",
  ),
).toString("base64");
const page = join(site, "og.tmp.html");
writeFileSync(
  page,
  `<meta charset="utf-8"><style>
  @font-face { font-family: S; font-weight: 400 700; src: url(data:font/woff2;base64,${font}) }
  body { margin: 0; width: 1200px; height: 630px; overflow: hidden; background: #12110f; color: #f3eee4; font: 600 124px/1 S; letter-spacing: -0.058em; text-align: center }
  /* The title bar is off the top */
  img { position: absolute; left: 0; bottom: auto; width: 1200px; top: -41px }
  img.logo { left: 150px; top: 25px; width: auto; height: 40px }
</style><img src="data:image/svg+xml;base64,${shot}"><img class="logo" src="data:image/svg+xml;base64,${logo}">`,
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
