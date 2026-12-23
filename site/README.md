# terminal-svg.dev

The site for terminal-svg: [Astro](https://astro.build), plain CSS and no UI
framework. GitHub Pages serves it, and `.github/workflows/deploy-site.yml`
deploys it.

```sh
pnpm install
pnpm dev      # http://localhost:4321
pnpm build    # into dist/
pnpm check    # types
```

## Before this goes live

The site describes terminal-svg 1.0 as released, with its Mac app and MCP
server. Merging to `main` deploys it, so merge it with the release, and check
first that `brew install --cask russmckendrick/tap/terminal-svg` works. The
install commands are in `src/site.ts`.

The version number beside them appears once GitHub has a published v1.0.0 or
later. The release workflow deploys the site again after it publishes.

## Where things are

| Path | What it is |
|---|---|
| `src/site.ts` | The install commands, and words used in more than one place |
| `src/components/front/` | The front page, one file for each section |
| `src/lib/shots.ts`, `src/assets/app/` | Pictures of the Mac app: which there are, and where to put them |
| `src/assets/out/`, `src/assets/still/`, `src/assets/themes/` | Made by terminal-svg. Don't edit by hand |
| `src/scripts/film.ts` | Plays an animated SVG frame by frame, so the page can pause it, wind it on or zoom into it |
| `recordings/`, `scripts/` | What those are made from, and how. `scripts/samples/` has the programs that were recorded |
| `src/lib/docs.ts` | Reads `../docs/*.md`. A new file there gets a page by itself |
| `src/lib/releases.ts` | Reads the release notes from GitHub when the site is built |
| `src/lib/gallery.ts` | Reads `../gallery/*.svg` |

## Draw the pictures again

Do this when terminal-svg's output changes. It needs macOS, for zsh and `ls`.

```sh
python3 scripts/record.py path/to/terminal-svg   # runs the commands
scripts/render.sh path/to/terminal-svg           # draws what they left
node scripts/og.mjs                              # the picture for sharing
```

The main README shows two of these recordings from `docs/assets/`: `banner.svg` is
`sunrise-still.svg` and `mcp-demo.svg` is `vim.svg`. Copy them again if they change.

The logo, its animated versions and the icons are all drawn by one script, into
`../docs/assets/` and `public/`. `docs/assets/logo.cast` comes from it too.

```sh
node scripts/logo.mjs path/to/terminal-svg
```

## Rules

1. Say plainly what it does. No sales talk, and nothing it can't do.
2. Only show real output. Every terminal on the site was drawn by terminal-svg,
   and every command shown is the one that made the picture beside it.
3. One idea to a section. Fill the width, line things up, and don't leave a
   window empty or cut off.
4. Red means recording, the playhead or the current choice. Other colour comes
   out of a terminal.
5. Everything has to work from the keyboard and with motion off
   (`data-motion="off"` on `<html>`, from the system or the button in the
   footer). An animated SVG obeys the system by itself but can't hear the
   button, so one that moves needs a still beside it.
   For anything large, use `Film.astro` and not an image: a browser paints every
   frame of an animated SVG at once, and scrolling stutters.
6. Keep addresses, and the way heading ids are made. People link to them.
