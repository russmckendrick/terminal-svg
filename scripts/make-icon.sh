#!/bin/sh
# Makes packaging/AppIcon.icns from docs/assets/logo-mark.svg, using only tools
# that come with macOS. The result is committed: run it when the logo changes.
#
# macOS app icons leave a margin round the shape (824 of 1024 pixels), so the
# logo is drawn that size on a clear square.

set -eu
cd "$(dirname "$0")/.."

work="target/icon"
set_dir="$work/AppIcon.iconset"
rm -rf "$work"
mkdir -p "$set_dir"

sed -e 's/viewBox="0 0 64 64"/viewBox="-7.767 -7.767 79.534 79.534" width="1024" height="1024"/' \
    docs/assets/logo-mark.svg > "$work/icon.svg"

draw() {
    sips -s format png -z "$1" "$1" "$work/icon.svg" --out "$set_dir/$2" > /dev/null
}
draw 16 icon_16x16.png
draw 32 icon_16x16@2x.png
draw 32 icon_32x32.png
draw 64 icon_32x32@2x.png
draw 128 icon_128x128.png
draw 256 icon_128x128@2x.png
draw 256 icon_256x256.png
draw 512 icon_256x256@2x.png
draw 512 icon_512x512.png
draw 1024 icon_512x512@2x.png

iconutil --convert icns --output packaging/AppIcon.icns "$set_dir"
echo "icon: packaging/AppIcon.icns"
