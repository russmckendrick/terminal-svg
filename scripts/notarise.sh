#!/bin/sh
# Sends one file to Apple's notary service, waits for the answer, and prints the
# service's own log of what it found, whichever way the answer went.
#
# The file is a .zip made with `ditto -c -k --keepParent` from a signed app, or a signed
# .dmg. Stapling the ticket afterwards is a separate step (`xcrun stapler staple`), and a
# zip cannot be stapled: staple the app that went into it.
#
# The App Store Connect key is taken from the environment and never from this script's
# own command line, and this script prints none of it:
#   NOTARY_KEY_FILE   the path of the key's .p8 file
#   NOTARY_KEY_ID     the key's ID
#   NOTARY_ISSUER     the issuer ID of the team the key belongs to
#
# It uses notarytool, which comes with the Command Line Tools. The answer and the log
# are also written under target/notarise/.
#
# Usage: scripts/notarise.sh <file>

set -eu

start="$PWD"
cd "$(dirname "$0")/.."

fail() {
    echo "notarise: $1" >&2
    exit 1
}

case "${1:-}" in
    --help|-h)
        sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    "") fail "give the file to send" ;;
    /*) file="$1" ;;
    *) file="$start/$1" ;;
esac
[ $# -eq 1 ] || fail "give one file"
[ -f "$file" ] || fail "$file is not there"

for needed in NOTARY_KEY_FILE NOTARY_KEY_ID NOTARY_ISSUER; do
    eval "value=\${$needed:-}"
    [ -n "$value" ] || fail "$needed is not set"
done
[ -f "$NOTARY_KEY_FILE" ] || fail "the key file NOTARY_KEY_FILE names is not there"

name="$(basename "$file")"
out="target/notarise"
mkdir -p "$out"
answer="$out/$name.answer.json"
log="$out/$name.log.json"
rm -f "$answer" "$log"

echo "notarise: sending $name and waiting for Apple's answer"
sent=0
xcrun notarytool submit "$file" \
    --key "$NOTARY_KEY_FILE" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" \
    --wait --timeout 30m --output-format json > "$answer" || sent=$?

id="$(plutil -extract id raw -o - "$answer" 2>/dev/null || true)"
status="$(plutil -extract status raw -o - "$answer" 2>/dev/null || true)"

if [ -z "$id" ]; then
    # Nothing was accepted for checking: the key was refused, or the service was not
    # reached. What notarytool said is above, on standard error.
    [ ! -s "$answer" ] || cat "$answer" >&2
    fail "the file was not submitted (notarytool ended with $sent). If it says the request was not authorised, the key, its ID or the issuer ID is wrong"
fi

echo "notarise: submission $id: ${status:-no answer yet}"

# The log lists what was signed and anything the service objects to. It is worth reading
# even when the answer is yes, because it carries warnings too.
if xcrun notarytool log "$id" \
    --key "$NOTARY_KEY_FILE" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" \
    "$log" > /dev/null 2>&1; then
    echo "notarise: the notary service's log:"
    cat "$log"
    echo
else
    echo "notarise: the notary service's log could not be fetched"
fi

[ "$status" = "Accepted" ] || fail "$name was not notarised: the answer was \"${status:-none within 30 minutes}\""
echo "notarise: $name is notarised"
