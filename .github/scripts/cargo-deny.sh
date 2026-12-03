#!/usr/bin/env bash
# Runs "cargo deny check" with a fixed release of cargo-deny: known vulnerabilities,
# unmaintained and yanked crates, licenses, banned crates, and crate sources (deny.toml).
# For CI runners: it downloads the Linux x86_64 build and checks its SHA-256 first.
#
# Update the version and the SHA-256 of its x86_64 musl archive together.
set -euo pipefail

version=0.21.0
sha256=a2170b854ff697e79e39c4c538981c9c1bdd803addbae6719a4cb66b4585a903

name="cargo-deny-${version}-x86_64-unknown-linux-musl"
dir="${RUNNER_TEMP:-$(mktemp -d)}"
# GitHub sometimes answers a release download with an error: try again.
curl -qfsSL --retry 5 --retry-all-errors --proto '=https' --tlsv1.2 -o "$dir/$name.tar.gz" \
	"https://github.com/EmbarkStudios/cargo-deny/releases/download/${version}/$name.tar.gz"
echo "$sha256  $dir/$name.tar.gz" | sha256sum --check --strict
tar -xzf "$dir/$name.tar.gz" -C "$dir"
PATH="$dir/$name:$PATH" cargo deny --locked check
