#!/bin/sh
# For GitHub's runner only. Makes a keychain for one run, puts the Developer ID
# Application certificate in it and says which identity codesign should sign with; or,
# called with `remove`, deletes that keychain and every file a run writes a secret to.
#
# On a Mac of your own this would add a keychain to your list of keychains, so it
# refuses to run anywhere but in a GitHub Actions job.
#
# It reads three secrets from the environment and prints none of them:
#   APPLE_CERTIFICATE            the certificate and its key: a .p12 file as base64 text
#   APPLE_CERTIFICATE_PASSWORD   the password that file was exported with
#   KEYCHAIN_PASSWORD            any password: it locks the keychain made here
#
# What it hands to the steps after it, through the file GITHUB_ENV names:
#   SIGNING_IDENTITY   the certificate's fingerprint, for `scripts/bundle.sh --identity`
#   SIGNING_KEYCHAIN   the keychain's path, for `--keychain`
# Neither is a secret.
#
# When the certificate cannot be imported it prints what macOS said, and what can be
# told about the file without showing any of it: its size, whether it begins as a .p12
# file does, and whether the password opens it.
#
# Usage: scripts/ci-keychain.sh [remove]

set -eu

fail() {
    echo "keychain: $1" >&2
    exit 1
}

case "${1:-make}" in
    --help|-h)
        sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
    make|remove) what="${1:-make}" ;;
    *) fail "unknown argument: $1" ;;
esac
[ $# -le 1 ] || fail "give at most one argument"

if [ "${GITHUB_ACTIONS:-}" != "true" ] || [ -z "${RUNNER_TEMP:-}" ]; then
    fail "this is for GitHub's runner. It does nothing on a Mac of your own"
fi

keychain="$RUNNER_TEMP/terminal-svg-signing.keychain-db"
certificate="$RUNNER_TEMP/terminal-svg-certificate.p12"

if [ "$what" = "remove" ]; then
    if [ -f "$keychain" ]; then
        security delete-keychain "$keychain"
    fi
    rm -f "$certificate" "$RUNNER_TEMP/terminal-svg-notary-key.p8" "$RUNNER_TEMP/terminal-svg-notary-history.json" \
        "$RUNNER_TEMP/terminal-svg-signing-probe" "$RUNNER_TEMP/Terminal-SVG.zip"
    echo "keychain: the keychain, the certificate file and the key file are gone from the runner"
    exit 0
fi

for needed in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD KEYCHAIN_PASSWORD GITHUB_ENV; do
    eval "value=\${$needed:-}"
    [ -n "$value" ] || fail "$needed is not set"
done

# What can be said about a file macOS would not import, without showing any of it.
describe() {
    size="$(wc -c < "$certificate" | tr -d ' ')"
    first="$(od -An -tx1 -N1 "$certificate" | tr -d ' \n')"
    echo "keychain: the file is $size bytes once decoded" >&2
    if [ "$first" != "30" ]; then
        echo "keychain: it does not begin as a .p12 file does. APPLE_CERTIFICATE should hold what this prints, and nothing else: base64 -i certificate.p12" >&2
        return 0
    fi
    echo "keychain: it begins as a .p12 file does" >&2
    opened=0
    tried="$(openssl pkcs12 -in "$certificate" -noout -passin env:APPLE_CERTIFICATE_PASSWORD 2>&1)" || opened=$?
    if [ "$opened" -eq 0 ]; then
        echo "keychain: the password in APPLE_CERTIFICATE_PASSWORD opens it, so the password is right and it is the file macOS will not read. Export the certificate again from Keychain Access, under My Certificates" >&2
        return 0
    fi
    case "$tried" in
        *"invalid password"*)
            echo "keychain: the password in APPLE_CERTIFICATE_PASSWORD does not open it. Set that secret again, with the password the file was exported with and nothing before or after it" >&2
            ;;
        *)
            echo "keychain: whether the password opens it could not be told. The last of what openssl said:" >&2
            printf '%s\n' "$tried" | tail -n 3 | sed 's/^/    /' >&2
            ;;
    esac
    return 0
}

# Files made here can be read by the runner's user and nobody else, and the .p12 is
# gone as soon as this script ends, however it ends.
umask 077
trap 'rm -f "$certificate"' EXIT

if ! printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$certificate" 2> /dev/null; then
    echo "::error title=APPLE_CERTIFICATE is not base64 text::APPLE_CERTIFICATE should be the whole .p12 file as base64 text, as printed by: base64 -i certificate.p12"
    exit 1
fi

security create-keychain -p "$KEYCHAIN_PASSWORD" "$keychain"
# Stays unlocked for six hours, which is far longer than a job may run.
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$keychain"

imported=0
said="$(security import "$certificate" -f pkcs12 -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign 2>&1)" || imported=$?
if [ "$imported" -ne 0 ]; then
    echo "::error title=The certificate could not be imported::macOS would not import the .p12 file in APPLE_CERTIFICATE. What it said, and what could be told about the file, is in this step's log"
    echo "keychain: macOS would not import the certificate. What it said:" >&2
    printf '%s\n' "$said" | sed 's/^/    /' >&2
    describe
    exit 1
fi

# codesign looks for an identity in the keychains on this list.
# shellcheck disable=SC2046
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
# Lets codesign use the key without a prompt nobody is there to answer.
opened_to_codesign=yes
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASSWORD" "$keychain" > /dev/null 2>&1 || opened_to_codesign=no

usable="$(security find-identity -v -p codesigning "$keychain" || true)"
identity="$(printf '%s\n' "$usable" | awk '/"Developer ID Application: / && !found { print $2; found = 1 }')"
if [ -z "$identity" ]; then
    kinds="$(security find-identity -p codesigning "$keychain" | sed -n 's/.*"\([^:"]*\):.*/\1/p' | sort -u | paste -sd, - || true)"
    echo "::error title=No usable Developer ID Application certificate::The .p12 file in APPLE_CERTIFICATE holds no Developer ID Application certificate that macOS will sign with"
    case "$kinds" in
        "")
            echo "keychain: it holds no certificate with its private key. Export it from Keychain Access, under My Certificates, so that the key goes with the certificate" >&2
            ;;
        *"Developer ID Application"*)
            echo "keychain: it holds a Developer ID Application certificate, and macOS does not accept it: it has expired or been revoked, or its private key is not in the file" >&2
            ;;
        *)
            echo "keychain: it holds this kind of certificate: $kinds. An app that people download is signed with a Developer ID Application certificate; the others are for the App Store, for installer packages or for development" >&2
            ;;
    esac
    exit 1
fi
if [ "$opened_to_codesign" = "no" ]; then
    echo "::error title=The key could not be opened to codesign::The certificate was imported, and macOS would not let codesign use its key without asking"
    exit 1
fi

echo "keychain: a Developer ID Application certificate and its key are in the keychain"
{
    echo "SIGNING_IDENTITY=$identity"
    echo "SIGNING_KEYCHAIN=$keychain"
} >> "$GITHUB_ENV"
