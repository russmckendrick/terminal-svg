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

## Releasing 1.0

`src/site.ts` decides whether the site says the Mac app and MCP server are
coming or here, and holds the install commands. Left on `"auto"`, it switches
when GitHub has a published v1.0.0. To see that version of the site now:

```sh
SITE_APP=out pnpm dev
```

Once 1.0.0 is out, change it to `"out"`.

## Where things are

| Path | What it is |
|---|---|
| `src/site.ts` | The 1.0 switch, the words that depend on it, and the install commands |
| `src/components/front/` | The front page, one file for each section |
| `src/lib/shots.ts`, `src/assets/app/` | Pictures of the Mac app: which there are, and where to put them |
| `src/assets/out/`, `src/assets/still/` | Made by terminal-svg. Don't edit by hand |
| `recordings/`, `scripts/` | What those are made from, and how |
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

## Rules

1. Say plainly what it does. No sales talk, and nothing it can't do.
2. Only show real output. Every terminal on the site was drawn by terminal-svg,
   and every command shown is the one that made the picture beside it.
3. One idea to a section, in big words, with room around it.
4. Red means recording, the playhead or the current choice. Other colour comes
   out of a terminal.
5. Everything has to work from the keyboard and with motion off
   (`data-motion="off"` on `<html>`, from the system or the button in the
   footer). An animated SVG obeys the system by itself but can't hear the
   button, so one that moves needs a still beside it.
6. Keep addresses, and the way heading ids are made. People link to them.
