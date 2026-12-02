#!/usr/bin/env bash
# Tests `coolify update` of this commit against the real releases on GitHub, on Linux, macOS, and
# Windows (Git Bash). It builds the CLI again as version 0.0.1, so that every release is newer,
# and checks that:
#
# - `update --check` names the latest release;
# - `update` installs the latest release (the default);
# - `update VERSION` installs that version;
# - `update` to a version without a release fails and changes nothing.
#
#   .github/scripts/test-update.sh <version>
#
# <version> is a published release other than the latest one. GH_TOKEN, when set, is used only to
# ask the GitHub API which release is the latest, by this script and by `coolify update`. The script changes Cargo.toml and Cargo.lock;
# run it last in a job.
set -euo pipefail

pinned="${1:?a published version other than the latest, such as 0.1.0-alpha.1}"
# The same repository as REPO in src/update.rs.
repo=ShadowsWorkshop/coolify-cli-v2
exe=coolify
if [ "${RUNNER_OS:-}" = Windows ]; then
	exe=coolify.exe
fi

# The latest release as `coolify update` picks it: the latest stable release, or the newest
# pre-release when there is no stable release.
latest="$(python3 - "$repo" <<'EOF'
import json, os, sys, urllib.error, urllib.request

api = f"https://api.github.com/repos/{sys.argv[1]}/releases"

def get(url):
    request = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json"})
    if os.environ.get("GH_TOKEN"):
        request.add_header("Authorization", "Bearer " + os.environ["GH_TOKEN"])
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)

try:
    tag = get(api + "/latest")["tag_name"]
except urllib.error.HTTPError as error:
    if error.code != 404:
        raise
    tag = get(api + "?per_page=1")[0]["tag_name"]
print(tag.removeprefix("v"))
EOF
)"
echo "Latest release: $latest. Pinned release: $pinned."
if [ "$latest" = "$pinned" ]; then
	echo "The pinned version must not be the latest one." >&2
	exit 1
fi

# This commit as version 0.0.1. Cargo.lock changes with Cargo.toml, so --locked still works.
python3 - <<'EOF'
import re

def change(path, pattern, count):
    with open(path, newline="") as file:
        text = file.read()
    text, found = re.subn(pattern, r'\g<1>"0.0.1"', text, count=count)
    assert found == 1, path
    with open(path, "w", newline="") as file:
        file.write(text)

change("Cargo.toml", r'(?m)^(version = )"[^"]*"', 1)
change("Cargo.lock", r'(name = "coolify"\r?\nversion = )"[^"]*"', 0)
EOF
cargo build --locked --bin coolify
build="target/debug/$exe"
test "$("$build" version)" = 0.0.1

work="$(mktemp -d)"
# A new copy of the build for each check, as an installed CLI would be.
copy() {
	mkdir "$work/$1"
	cp "$build" "$work/$1/$exe"
	echo "$work/$1/$exe"
}
version_is() {
	local found
	found="$("$1" version)"
	if [ "$found" != "$2" ]; then
		echo "$1 is $found, expected $2" >&2
		exit 1
	fi
}

echo "== update --check"
cli="$(copy check)"
"$cli" update --check --format json | python3 -c '
import json, sys
answer = json.load(sys.stdin)
assert answer["latest"] == sys.argv[1], answer
assert answer["update_available"] is True, answer
' "$latest"
version_is "$cli" 0.0.1

echo "== update (the latest release)"
cli="$(copy latest)"
"$cli" update
version_is "$cli" "$latest"

echo "== update $pinned"
cli="$(copy pinned)"
"$cli" update "$pinned"
version_is "$cli" "$pinned"

echo "== update 0.0.2 (no such release)"
cli="$(copy missing)"
if "$cli" update 0.0.2; then
	echo "An update to a version without a release must fail." >&2
	exit 1
fi
version_is "$cli" 0.0.1
echo "coolify update works."
