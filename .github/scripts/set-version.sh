#!/usr/bin/env bash
# Sets the version of the CLI in Cargo.toml and Cargo.lock, without cargo, so that `--locked`
# still works. scripts/release.sh, the release workflow (for a build of a version branch), and
# test-update.sh use it.
#
#   .github/scripts/set-version.sh <version>
set -euo pipefail

version="${1:?a version, such as 2.0.0-beta.1}"
cd "$(git rev-parse --show-toplevel)"
python3 -I - "$version" <<'PY'
import re, sys

version = sys.argv[1]

def change(path, pattern):
    with open(path, newline="") as file:
        text = file.read()
    text, found = re.subn(pattern, lambda m: m.group(1) + '"' + version + '"', text, count=1)
    assert found == 1, f"no version in {path}"
    with open(path, "w", newline="") as file:
        file.write(text)

change("Cargo.toml", r'(?m)^(version = )"[^"]*"')
change("Cargo.lock", r'(name = "coolify"\r?\nversion = )"[^"]*"')
PY
