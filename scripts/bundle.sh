#!/bin/sh
# Assembles "Terminal SVG.app" from a built program, and signs it.
#
# The bundle holds one program: terminal-svg, which is the app, the command line
# tool and the MCP server. Contents/Resources has the icon, the licence notices,
# and the man page and shell completions that Homebrew links.
#
# With no --identity it is signed ad hoc, for trying on this Mac only. It writes
# only under target/ and installs nothing.
#
# Usage: scripts/bundle.sh [options]
#   --bin <file>        The program to use. Without it, one is built first.
#   --identity <name>   A Developer ID Application identity to sign with.
#   --keychain <file>   The keychain that holds it, if not a default one.

set -eu
cd "$(dirname "$0")/.."

fail() {
    echo "bundle: $1" >&2
    exit 1
}

bin=""
identity="-"
keychain=""
while [ $# -gt 0 ]; do
    case "$1" in
        --help|-h)
            sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        --bin|--identity|--keychain)
            [ $# -ge 2 ] || fail "$1 needs a value"
            case "$1" in
                --bin) bin="$2" ;;
                --identity) identity="$2" ;;
                --keychain) keychain="$2" ;;
            esac
            shift 2
            ;;
        *) fail "$1 is not an option" ;;
    esac
done

# First, so that a crate under a licence nobody has looked at stops it at once.
notices="target/notices/THIRD-PARTY-NOTICES.txt"
python3 -I scripts/notices.py --out "$notices" || fail "the licence notices could not be written"

if [ -z "$bin" ]; then
    cargo build --release --locked --no-default-features --features mcp,app
    bin="${CARGO_TARGET_DIR:-target}/release/terminal-svg"
fi
[ -f "$bin" ] || fail "$bin is not there"
case "$(file -b "$bin")" in
    *arm64*) ;;
    *) fail "$bin is not built for Apple silicon" ;;
esac
"$bin" app --help > /dev/null 2>&1 || fail "$bin was built without the app"

version="$(cargo pkgid | sed 's/.*[#@]//')"
[ -n "$version" ] || fail "could not read the version"

app="target/bundle/Terminal SVG.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/completions"
cp "$bin" "$app/Contents/MacOS/terminal-svg"
chmod 755 "$app/Contents/MacOS/terminal-svg"

resources="$app/Contents/Resources"
cp packaging/AppIcon.icns "$resources/AppIcon.icns"
cp "$notices" "$resources/THIRD-PARTY-NOTICES.txt"
"$bin" --man > "$resources/terminal-svg.1"
"$bin" --completions bash > "$resources/completions/terminal-svg.bash"
"$bin" --completions zsh > "$resources/completions/_terminal-svg"
"$bin" --completions fish > "$resources/completions/terminal-svg.fish"

plist="$app/Contents/Info.plist"
cp packaging/Info.plist "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"
plutil -lint "$plist" > /dev/null || fail "$plist is not a valid property list"

# An ad hoc signature cannot carry a secure timestamp.
stamp="--timestamp"
[ "$identity" != "-" ] || stamp="--timestamp=none"
set -- --force --options runtime "$stamp" --sign "$identity"
[ -z "$keychain" ] || set -- "$@" --keychain "$keychain"
codesign "$@" "$app"
codesign --verify --strict "$app" || fail "the signature does not verify"

echo "bundle: $app, version $version"
