#!/bin/sh
# Packs "Terminal SVG.app" into a disk image with a link to Applications, and
# writes its SHA-256 beside it. Sign and staple the app first.
#
# Without --identity the image is not signed, and its name says so.
#
# Usage: scripts/dmg.sh [--identity <name>] [--keychain <file>]

set -eu
cd "$(dirname "$0")/.."

fail() {
    echo "dmg: $1" >&2
    exit 1
}

identity=""
keychain=""
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || fail "$1 needs a value"
    case "$1" in
        --identity) identity="$2" ;;
        --keychain) keychain="$2" ;;
        *) fail "$1 is not an option" ;;
    esac
    shift 2
done

out="target/bundle"
app="$out/Terminal SVG.app"
[ -d "$app" ] || fail "$app is not there; run scripts/bundle.sh first"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
name="Terminal-SVG-$version-arm64.dmg"
[ -n "$identity" ] || name="Terminal-SVG-$version-arm64-UNSIGNED.dmg"
image="$out/$name"

staging="$out/dmg-staging"
rm -rf "$staging" "$image" "$image.sha256"
mkdir -p "$staging"
ditto "$app" "$staging/Terminal SVG.app"
ln -s /Applications "$staging/Applications"

# On GitHub's runners hdiutil now and then finds the new volume busy.
tries=0
until hdiutil create -volname "Terminal SVG" -srcfolder "$staging" -fs HFS+ -format UDZO -ov -quiet "$image"; do
    tries=$((tries + 1))
    [ "$tries" -lt 3 ] || fail "hdiutil could not make the image"
    sleep 5
done
rm -rf "$staging"

if [ -n "$identity" ]; then
    set -- --force --timestamp --sign "$identity"
    [ -z "$keychain" ] || set -- "$@" --keychain "$keychain"
    codesign "$@" "$image"
fi

# With the bare file name, so `shasum -a 256 -c` works beside the image.
(cd "$out" && shasum -a 256 "$name" > "$name.sha256")
echo "dmg: $image"
