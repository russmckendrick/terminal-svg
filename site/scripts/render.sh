#!/bin/sh
# Draw the site's pictures from its recordings, with terminal-svg.
#
#     site/scripts/render.sh path/to/terminal-svg
#
# The files it writes, in src/assets/, are committed: the site's build doesn't
# need Rust. A "-still" file is what is shown when motion is off.
set -eu
bin=$1
cd "$(dirname "$0")/.."
out=src/assets/out
ink=scripts/look/ink.toml
paper=scripts/look/paper.toml
demo=../docs/assets/demo.cast
rec=recordings
mkdir -p $out src/assets/still src/assets/themes

draw() { "$bin" "$@" </dev/null >/dev/null 2>&1 || echo "failed: $*"; }
# One that moves, and how it ends: pair <name> <input> <options>
pair() {
  name=$1; shift
  draw "$@" -o "$out/$name.svg" &
  draw "$@" --static -o "$out/$name-still.svg" &
}

# The top of the front page: for a desktop, and for a phone
pair sunrise      $rec/sunrise.cast      -t $ink --no-shadow --cursor none --padding 0 --title "python3 sunrise.py" --title-emoji ""
pair sunrise-tall $rec/sunrise-tall.cast -t $ink --no-shadow --cursor none --padding 0 --title "python3 sunrise.py" --title-emoji ""
wait

# The sea at the bottom of it, and the tides, still, for the themes to start from
pair sea $rec/sea.cast -t $ink --no-shadow --cursor none --chrome none --padding 0 --title ""
draw $rec/tides.cast -t tokyo-night --no-shadow --cursor none --title tides.py --static -o $out/tides-still.svg
wait

# The one on its own, to drag about and zoom into, and one an assistant made.
# record.py draws the moving halves of these through the MCP server
draw $rec/log.cast -t $ink --no-shadow --title "" --static -o $out/log-still.svg
draw $rec/vim.cast -t $ink --no-shadow --title "" --static -o $out/vim-still.svg
# With and without the waiting
pair slow     $rec/slow.cast     -t $ink --no-shadow --cursor none --title "" --idle-time-limit 10
pair slow-cut $rec/slow-cut.cast -t $ink --no-shadow --cursor none --title "" --idle-time-limit 10
# Light and dark in one file
pair both $rec/tides.cast --theme-light $paper --theme-dark $ink --no-shadow --cursor none --title ""
wait

# Before and after masking
for name in secret secret-masked; do
  draw $rec/$name.cast -t $ink --no-shadow --title .env --title-emoji "" --static -o $out/$name.svg
done

# What each command on the front page writes
pair rec $rec/fetch.cast
pair restyle ../docs/assets/demo.svg -t powershell --chrome windows
wait

# One recording in every built-in theme
for theme in catppuccin-mocha dracula github-dark github-light nord powershell solarized-dark tokyo-night ubuntu; do
  case $theme in powershell) chrome=windows ;; ubuntu) chrome=ubuntu ;; *) chrome=macos ;; esac
  draw $rec/tides.cast -t $theme --chrome $chrome --no-shadow --cursor none --title tides.py -o src/assets/themes/$theme.svg &
done
wait

# The last screen of everything in the gallery that moves
for file in ../gallery/*-anim.svg; do
  draw "$file" --static -o "src/assets/still/$(basename "$file")" &
done
wait
