#!/bin/sh
# Prints the Homebrew cask for a release.
#
# Usage: cask.sh <version> <folder with the release's .sha256 files>

set -eu

version="$1"
sums="$2"

sum() {
    value="$(cut -d' ' -f1 "$sums/$1.sha256")"
    case "$value" in
        *[!0-9a-f]*|"") echo "cask: $1.sha256 does not hold a checksum" >&2; exit 1 ;;
    esac
    [ "${#value}" -eq 64 ] || { echo "cask: $1.sha256 does not hold a checksum" >&2; exit 1; }
    echo "$value"
}

app="$(sum "Terminal-SVG-$version-arm64.dmg")"
intel="$(sum terminal-svg-darwin-amd64)"
linux_intel="$(sum terminal-svg-linux-amd64)"
linux_arm="$(sum terminal-svg-linux-arm64)"

cat <<EOF
cask "terminal-svg" do
  version "$version"

  on_macos do
    on_arm do
      sha256 "$app"

      url "https://github.com/russmckendrick/terminal-svg/releases/download/v#{version}/Terminal-SVG-#{version}-arm64.dmg"

      depends_on macos: :sequoia

      app "Terminal SVG.app"
      binary "#{appdir}/Terminal SVG.app/Contents/MacOS/terminal-svg"
      manpage "#{appdir}/Terminal SVG.app/Contents/Resources/terminal-svg.1"
      bash_completion "#{appdir}/Terminal SVG.app/Contents/Resources/completions/terminal-svg.bash"
      fish_completion "#{appdir}/Terminal SVG.app/Contents/Resources/completions/terminal-svg.fish"
      zsh_completion "#{appdir}/Terminal SVG.app/Contents/Resources/completions/_terminal-svg"
    end
    on_intel do
      sha256 "$intel"

      url "https://github.com/russmckendrick/terminal-svg/releases/download/v#{version}/terminal-svg-darwin-amd64"

      binary "terminal-svg-darwin-amd64", target: "terminal-svg"
    end
  end

  on_linux do
    on_arm do
      sha256 "$linux_arm"

      url "https://github.com/russmckendrick/terminal-svg/releases/download/v#{version}/terminal-svg-linux-arm64"

      binary "terminal-svg-linux-arm64", target: "terminal-svg"
    end
    on_intel do
      sha256 "$linux_intel"

      url "https://github.com/russmckendrick/terminal-svg/releases/download/v#{version}/terminal-svg-linux-amd64"

      binary "terminal-svg-linux-amd64", target: "terminal-svg"
    end
  end

  name "Terminal SVG"
  desc "Record a terminal and turn it into an animated SVG"
  homepage "https://terminal-svg.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  # The app's own settings. Recordings are the user's and are never touched.
  zap trash: "~/Library/Application Support/Terminal SVG"
end
EOF
