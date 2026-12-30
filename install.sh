#!/bin/sh
# Installs or updates Mandor from its GitHub releases, without administrator rights.
#
#   curl -fsSL https://raw.githubusercontent.com/jekibus/mandor/main/install.sh | sh
#
# MANDOR_VERSION=v0.1.3 picks a version, MANDOR_BIN another folder than ~/.local/bin.
set -eu

main() {
  repo=https://github.com/jekibus/mandor/releases
  bin=${MANDOR_BIN:-$HOME/.local/bin}
  case "$(uname -s) $(uname -m)" in
    "Linux x86_64") name=mandor-linux-x86_64.tar.gz ;;
    "Darwin arm64") name=mandor-macos-arm64.tar.gz ;;
    *) fail "there is no release for $(uname -s) $(uname -m), build it with cargo instead" ;;
  esac
  case "${MANDOR_VERSION:-}" in
    "") from=$repo/latest/download ;;
    *) from=$repo/download/$MANDOR_VERSION ;;
  esac

  temp=$(mktemp -d)
  trap 'rm -rf "$temp"' EXIT
  curl -fsSL --retry 3 -o "$temp/$name" "$from/$name" || fail "cannot download $from/$name"
  curl -fsSL --retry 3 -o "$temp/SHA256SUMS" "$from/SHA256SUMS" || fail "cannot download SHA256SUMS"
  want=$(awk -v name="$name" '$2 == name { print $1 }' "$temp/SHA256SUMS")
  if command -v sha256sum >/dev/null; then
    got=$(sha256sum "$temp/$name" | cut -d' ' -f1)
  else
    got=$(shasum -a 256 "$temp/$name" | cut -d' ' -f1)
  fi
  [ -n "$want" ] && [ "$want" = "$got" ] || fail "the download is damaged, nothing was installed"

  tar -xzf "$temp/$name" -C "$temp" mandor
  mkdir -p "$bin"
  # Moved in one step, so that a running Mandor is not disturbed.
  mv "$temp/mandor" "$bin/.mandor-new"
  chmod 755 "$bin/.mandor-new"
  mv "$bin/.mandor-new" "$bin/mandor"
  echo "Installed $("$bin/mandor" --version) in $bin"

  needed="git gh claude"
  [ "$(uname -s)" = Linux ] && needed="$needed bwrap socat"
  for program in $needed; do
    command -v "$program" >/dev/null || echo "Still needed: $program"
  done
  case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Add this folder to your PATH: $bin" ;;
  esac
  echo "If Mandor is running, quit it with [Y QUIT] and open it again to use this version."
}

fail() {
  echo "mandor: $1" >&2
  exit 1
}

main
