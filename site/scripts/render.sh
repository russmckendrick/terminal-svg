#!/bin/sh
# Draw the site's pictures from its recordings, with terminal-svg.
#
#     site/scripts/render.sh path/to/terminal-svg
#
# The files it writes, in src/assets/out/, are committed: the site's build
# doesn't need Rust. A "-still" file is what is shown when motion is off.
set -eu
bin=$1
cd "$(dirname "$0")/.."
out=src/assets/out
ink=scripts/look/ink.toml
paper=scripts/look/paper.toml
demo=../docs/assets/demo.cast

draw() { "$bin" "$@" 2>&1 | sed 's/^/  /'; }

# One file that can be scrubbed, and the same thing standing still
draw "$demo" -t $ink --no-shadow --title "" -o $out/demo.svg
draw "$demo" -t $ink --no-shadow --title "" --at 7.4 -o $out/demo-still.svg
# Light and dark in one file
draw "$demo" --theme-light $paper --theme-dark $ink --no-shadow --title "" --at 7.4 -o $out/both.svg

# Recorded and drawn through the MCP server by record.py. This is its last screen
draw recordings/log.cast -t $ink --no-shadow --title "" --static -o $out/log-still.svg

# Before and after masking
for name in secret secret-masked; do
  draw recordings/$name.cast -t $ink --no-shadow --title ".env" --title-emoji "" --static -o $out/$name.svg
done

# The same screen in every built-in theme
for theme in catppuccin-mocha dracula github-dark github-light nord powershell solarized-dark tokyo-night ubuntu; do
  case $theme in powershell) chrome=windows ;; ubuntu) chrome=ubuntu ;; *) chrome=macos ;; esac
  draw "$demo" -t $theme --chrome $chrome --no-shadow --title "deploy" --at 7.4 -o $out/theme-$theme.svg
done

# The front page's "restyle" tab: this command, on the README's own picture
draw ../docs/assets/demo.svg -t powershell --chrome windows -o $out/restyle.svg

# The last screen of everything in the gallery that moves
mkdir -p src/assets/still
for file in ../gallery/*-anim.svg; do
  draw "$file" --static -o "src/assets/still/$(basename "$file")"
done
