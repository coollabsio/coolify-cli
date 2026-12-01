#!/bin/sh
# Install the Coolify CLI on Linux or macOS from GitHub releases.
#
#   curl -fsSL https://raw.githubusercontent.com/ShadowArcanist/coolify-cli-v2/main/scripts/install.sh | sh
#   curl -fsSL .../install.sh | sh -s -- --version 0.1.0-alpha.1 --dir "$HOME/.local/bin"
#
# Options (or environment variables):
#   --version VERSION  COOLIFY_VERSION      Release to install. Default: the latest
#                                           stable release, or the newest
#                                           pre-release if there is no stable one.
#   --dir DIR          COOLIFY_INSTALL_DIR  Default: /usr/local/bin if you can
#                                           write to it, else ~/.local/bin.
#   COOLIFY_DOWNLOAD_URL  Base URL of a mirror with the release files. It needs
#                         a version. Default: GitHub releases.
#
# The script never uses sudo. It installs only an archive whose SHA-256
# matches the release's checksums.txt.
set -eu

REPO="ShadowArcanist/coolify-cli-v2"

say() { printf '%s\n' "$*" >&2; }
die() {
  say "error: $*"
  exit 1
}

usage() {
  cat >&2 <<'EOF'
Usage: install.sh [--version VERSION] [--dir DIR]

  --version VERSION  Release to install (or COOLIFY_VERSION). Default: the
                     latest stable release, or the newest pre-release.
  --dir DIR          Install folder (or COOLIFY_INSTALL_DIR). Default:
                     /usr/local/bin if you can write to it, else ~/.local/bin.

COOLIFY_DOWNLOAD_URL sets a mirror with the release files. It needs a version.
EOF
}

version="${COOLIFY_VERSION:-}"
dir="${COOLIFY_INSTALL_DIR:-}"
base_url="${COOLIFY_DOWNLOAD_URL:-}"

while [ $# -gt 0 ]; do
  case "$1" in
    --version) [ $# -ge 2 ] || die "--version needs a value"; version="$2"; shift 2 ;;
    --version=*) version="${1#*=}"; shift ;;
    --dir) [ $# -ge 2 ] || die "--dir needs a value"; dir="$2"; shift 2 ;;
    --dir=*) dir="${1#*=}"; shift ;;
    -h | --help) usage; exit 0 ;;
    *) die "unknown option: $1 (see --help)" ;;
  esac
done

command -v curl >/dev/null 2>&1 || die "curl is required"
command -v tar >/dev/null 2>&1 || die "tar is required"

# HTTPS only, unless a mirror URL says http:// on purpose.
proto="=https"
case "$base_url" in
  http://*)
    proto="=http,https"
    say "warning: downloading over plain HTTP from $base_url"
    ;;
esac

fetch() { curl -fsSL --proto "$proto" --tlsv1.2 --retry 3 "$@"; }

case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=darwin ;;
  MINGW* | MSYS* | CYGWIN*) die "on Windows, use install.ps1" ;;
  *) die "unsupported operating system: $(uname -s)" ;;
esac

case "$(uname -m)" in
  x86_64 | amd64) arch=amd64 ;;
  aarch64 | arm64) arch=arm64 ;;
  *) die "unsupported CPU architecture: $(uname -m)" ;;
esac
# A shell under Rosetta reports x86_64 on Apple silicon. Use the native build.
if [ "$os" = darwin ] && [ "$arch" = amd64 ] &&
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
  arch=arm64
fi

tag_name() { sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1; }

if [ -z "$version" ]; then
  [ -z "$base_url" ] || die "COOLIFY_DOWNLOAD_URL needs a version (--version)"
  api="https://api.github.com/repos/$REPO/releases"
  if json=$(fetch "$api/latest" 2>/dev/null); then
    version=$(printf '%s\n' "$json" | tag_name)
  else
    # No stable release yet: use the newest pre-release.
    version=$(fetch "$api?per_page=1" | tag_name)
    [ -z "$version" ] || say "No stable release yet. Installing pre-release $version."
  fi
  [ -n "$version" ] || die "found no release of $REPO"
fi
version="${version#v}"
printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$' ||
  die "invalid version: $version"

if [ -z "$dir" ]; then
  if [ -w /usr/local/bin ]; then dir=/usr/local/bin; else dir="$HOME/.local/bin"; fi
fi

archive="coolify_${version}_${os}_${arch}.tar.gz"
base_url="${base_url:-https://github.com/$REPO/releases/download/v$version}"
base_url="${base_url%/}"

tmp=$(mktemp -d 2>/dev/null || mktemp -d -t coolify)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT TERM

say "Downloading Coolify CLI $version ($os/$arch)..."
fetch -o "$tmp/$archive" "$base_url/$archive" || die "cannot download $base_url/$archive"
fetch -o "$tmp/checksums.txt" "$base_url/checksums.txt" || die "cannot download checksums.txt"

expected=$(awk -v f="$archive" '$2 == f || $2 == "*" f { print $1 }' "$tmp/checksums.txt")
[ -n "$expected" ] || die "checksums.txt has no entry for $archive"
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$archive" | awk '{ print $1 }')
elif command -v shasum >/dev/null 2>&1; then
  actual=$(shasum -a 256 "$tmp/$archive" | awk '{ print $1 }')
else
  die "sha256sum or shasum is required"
fi
[ "$actual" = "$expected" ] || die "checksum mismatch for $archive; nothing was installed"

tar -xzf "$tmp/$archive" -C "$tmp" coolify || die "cannot extract $archive"
installed=$("$tmp/coolify" version 2>/dev/null) || die "cannot run the downloaded binary (is $tmp mounted noexec?)"
[ "$installed" = "$version" ] || die "the archive has version $installed, expected $version"

mkdir -p "$dir" 2>/dev/null || die "cannot create $dir; choose another --dir"
[ -w "$dir" ] || die "cannot write to $dir; choose another --dir, or run the script with sudo"
# Copy next to the target, then rename: a running coolify is never half-written.
# The staged file gets a random name that mktemp creates: a predictable
# name could be a symlink that someone else put in the folder.
new=$(mktemp "$dir/.coolify.new.XXXXXX") || die "cannot write to $dir"
cp "$tmp/coolify" "$new"
chmod 0755 "$new"
mv -f "$new" "$dir/coolify"

say "Installed Coolify CLI $version to $dir/coolify"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) say "Add $dir to your PATH, for example: export PATH=\"$dir:\$PATH\"" ;;
esac
