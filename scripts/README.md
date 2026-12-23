# Scripts

Development helpers — nothing here is needed to build or use terminal-svg.
All of them are run from the repo root and write their output into it.

## gallery.sh

```sh
./scripts/gallery.sh && open gallery.html
```

The visual sweep: builds a debug binary, renders every fixture in
`tests/fixtures/` (the `.ansi` ones statically, the `.cast` ones animated)
in every built-in theme, and writes the SVGs to `gallery/` with a
`gallery.html` index for eyeballing them side by side. OS-flavoured themes
render in their native chrome (`powershell` → `--chrome windows`,
`ubuntu` → `--chrome ubuntu`), so those views get checked too.

The `gallery/` SVGs are committed: the website's gallery page is built from
them (`site/src/lib/gallery.ts` globs `gallery/*.svg`), and CI can't run
interactive fixtures. After an intentional rendering change, rerun the
script and commit the diff alongside the golden updates.

## make-demo-cast.py

```sh
python3 scripts/make-demo-cast.py
cargo run --release -- docs/assets/demo.cast -o docs/assets/demo.svg
```

Generates `docs/assets/demo.cast`, the recording behind the README's
animated demo. It's a hand-authored, fully deterministic timeline (no
actual recording session) showing off char-by-char typing, a braille
spinner, a carriage-return progress bar, colours, box drawing, and emoji
fallback — edit the script and rerun rather than re-recording. Plain
Python, no dependencies.

## make-logo-cast.py

```sh
python3 scripts/make-logo-cast.py
cargo run --release -- docs/assets/logo.cast -o docs/assets/logo.svg \
    --no-background --font-size 28 --idle-time-limit 3 \
    --theme-light github-light --theme-dark github-dark
```

Generates `docs/assets/logo.cast`, the recording behind the animated
wordmark in the README — the logo is terminal-svg's own output. A green
prompt chevron types "terminal-svg", then the block cursor blinks twice
(real DECTCEM hide/show events) before the loop restarts. The dual-theme
render follows GitHub's light/dark colour scheme. The static app-icon
mark next to it lives at `docs/assets/logo-mark.svg` and is the same file
as the site's `site/public/favicon.svg` — edit one, copy to the other.

## app-screenshots.py

```sh
python3 scripts/app-screenshots.py            # every scene
python3 scripts/app-screenshots.py library    # just one
```

Takes the pictures of the Mac app in `docs/assets/app/`. It builds the app
with GPUI Kit's driver, fills a throwaway library with made-up recordings, and
works the real app through each scene without taking over the screen. Needs an
Apple silicon Mac and Google Chrome, which adds the window's corners and
shadow. Check the pictures for anything personal before committing them.

## bundle.sh, dmg.sh and the rest of the Mac app's packaging

```sh
./scripts/bundle.sh && open "target/bundle/Terminal SVG.app"
```

`bundle.sh` builds `Terminal SVG.app` under `target/bundle/`, signed for this
Mac only unless it's given an identity, and `dmg.sh` packs it into a disk
image. `notices.py` writes the licence notices of every crate in the app, and
stops if one has a licence nobody has approved. `make-icon.sh` draws
`packaging/AppIcon.icns` from the logo; rerun it when the logo changes.
`ci-keychain.sh` and `notarise.sh` are used only by the release workflow.

## make-fixtures.sh

```sh
./scripts/make-fixtures.sh
```

Regenerates `tests/fixtures/*.ansi`, the inputs for the golden tests and
the gallery. The fixtures are checked in and **frozen** — rerun this only
when adding a new fixture, then regenerate the goldens
(`UPDATE_GOLDEN=1 cargo test --test golden`) and review the diff.
