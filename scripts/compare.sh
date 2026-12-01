#!/usr/bin/env bash
# Compares the Go CLI release with the Rust CLI and prints a Markdown table,
# for the job summary of the compare job in .github/workflows/ci.yml. Linux only (GNU date
# and GNU time).
#
#   scripts/compare.sh GO_DIR RUST_BINARY
#
# GO_DIR holds the extracted release archive (coolify-cli_<version>_linux_amd64
# .tar.gz and the coolify binary from it). Run it from the repository root.
set -euo pipefail

go_dir=$1
rust=$2
go="$go_dir/coolify"
go_archive=$(find "$go_dir" -maxdepth 1 -name 'coolify-cli_*_linux_amd64.tar.gz' | head -n 1)
go_version=$(basename "$go_archive" | cut -d_ -f2)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The same archive as release.yml builds.
tar -czf "$work/rust.tar.gz" -C "$(dirname "$rust")" "$(basename "$rust")"
mkdir "$work/home-go" "$work/home-rust"
rust_version=$(HOME=$work/home-rust "$rust" version)

# Each CLI gets its own empty HOME: the Go CLI writes a config on first run.
home_of() {
	if [[ $1 == "$go" ]]; then echo "$work/home-go"; else echo "$work/home-rust"; fi
}

# Offline: the Go CLI checks GitHub for a new version on every run. A proxy
# that refuses connections makes that check fail at once.
proxy=http://127.0.0.1:9

# The mean time of one run in milliseconds, after one warm-up run. With
# "offline", the proxy is set. The variables are set in a subshell, so no
# extra process runs with each CLI.
mean_ms() {
	local runs=$1 binary=$2 mode=${3:-} start end
	(
		HOME=$(home_of "$binary")
		export HOME
		if [[ $mode == offline ]]; then
			export HTTPS_PROXY=$proxy HTTP_PROXY=$proxy
		fi
		"$binary" version >/dev/null 2>&1 || true
		start=$(date +%s%N)
		for ((i = 0; i < runs; i++)); do
			"$binary" version >/dev/null 2>&1 || true
		done
		end=$(date +%s%N)
		awk -v ns=$((end - start)) -v n="$runs" 'BEGIN { printf "%.1f", ns / n / 1e6 }'
	)
}

# Peak memory of `version` in KiB, offline.
peak_kib() {
	HOME=$(home_of "$1") HTTPS_PROXY=$proxy HTTP_PROXY=$proxy \
		/usr/bin/time -f %M "$1" version 2>&1 >/dev/null | tail -n 1
}

size() { stat -c %s "$1"; }

go_deps() {
	if command -v go >/dev/null; then
		go version -m "$go" | awk '$1 == "dep"' | wc -l
	else
		echo "n/a"
	fi
}

rust_deps() {
	# Crates linked into the binary, without the CLI itself.
	cargo tree --locked --edges normal --prefix none --target x86_64-unknown-linux-musl |
		sed 's/ (\*)$//' | sort -u | tail -n +2 | wc -l
}

mib() { awk -v b="$1" 'BEGIN { printf "%.2f MiB", b / 1048576 }'; }
kib() { awk -v k="$1" 'BEGIN { printf "%.1f MiB", k / 1024 }'; }

# The change from Go to Rust in percent; lower is better for every row.
change() {
	awk -v go="$1" -v rust="$2" 'BEGIN {
		if (go == "n/a" || go + 0 == 0) { print "n/a"; exit }
		d = sprintf("%.0f", (rust - go) / go * 100) + 0
		printf "%s%d%%", (d > 0 ? "+" : ""), d
	}'
}

row() { printf '| %s | %s | %s | %s |\n' "$1" "$2" "$3" "$(change "$4" "$5")"; }

go_bin=$(size "$go") rust_bin=$(size "$rust")
go_tar=$(size "$go_archive") rust_tar=$(size "$work/rust.tar.gz")
go_dep=$(go_deps) rust_dep=$(rust_deps)
go_net=$(mean_ms 10 "$go") rust_net=$(mean_ms 10 "$rust")
go_off=$(mean_ms 50 "$go" offline) rust_off=$(mean_ms 50 "$rust" offline)
go_mem=$(peak_kib "$go") rust_mem=$(peak_kib "$rust")

cat <<EOF
## Go CLI vs Rust CLI

Go CLI $go_version (latest release) and Rust CLI $rust_version (this commit, \`${GITHUB_SHA:-local}\`), both for linux_amd64.

| Metric | Go CLI | Rust CLI | Change |
| --- | ---: | ---: | ---: |
EOF
row "Binary size" "$(mib "$go_bin")" "$(mib "$rust_bin")" "$go_bin" "$rust_bin"
row "Download (.tar.gz)" "$(mib "$go_tar")" "$(mib "$rust_tar")" "$go_tar" "$rust_tar"
row "Dependencies (Go modules / Rust crates)" "$go_dep" "$rust_dep" "$go_dep" "$rust_dep"
row "\`coolify version\`, as shipped" "$go_net ms" "$rust_net ms" "$go_net" "$rust_net"
row "\`coolify version\`, offline" "$go_off ms" "$rust_off ms" "$go_off" "$rust_off"
row "Peak memory (\`version\`)" "$(kib "$go_mem")" "$(kib "$rust_mem")" "$go_mem" "$rust_mem"
cat <<EOF

Lower is better in every row. Times are the mean of 10 runs (as shipped) and 50 runs (offline). As shipped, the Go CLI asks api.github.com for a newer version on every run; offline, a refusing proxy makes that check fail at once. Dependencies are Go modules (\`go version -m\`) and Rust crates (\`cargo tree\`): a Go module often holds many packages, so the counts are not the same unit.
EOF
