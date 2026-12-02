#!/usr/bin/env bash
# Change files: each change for the release notes is a file in .changes/, so that branches
# never conflict in CHANGELOG.md. scripts/release.sh writes them into CHANGELOG.md and removes
# them.
#
#   scripts/change.sh TYPE NAME TEXT   # add .changes/<time>-NAME.md
#   scripts/change.sh --notes          # print the entries of the next release
#
# TYPE is the section of CHANGELOG.md: note (NOTES), breaking (BREAKING CHANGES), feature
# (FEATURES), or fix (BUG FIXES). TEXT is the entry, as a user reads it, in Markdown; wrap it
# at 95 columns. The entries of a section keep the order of their file names.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

if [ "${1:-}" = --notes ]; then
	exec python3 -I - <<'PY'
import pathlib, sys

sections = {"note": "NOTES:", "breaking": "BREAKING CHANGES:", "feature": "FEATURES:", "fix": "BUG FIXES:"}
entries = {kind: [] for kind in sections}
for path in sorted(pathlib.Path(".changes").glob("*.md")):
    lines = path.read_text().strip().splitlines()
    try:
        end = lines.index("---", 1)
    except ValueError:
        end = 0
    fields = dict(line.split(": ", 1) for line in lines[1:end] if ": " in line)
    kind = fields.get("type")
    body = [line.rstrip() for line in lines[end + 1:]]
    while body and not body[0]:
        body.pop(0)
    if lines[:1] != ["---"] or not end or kind not in sections or not body:
        sys.exit(f"{path}: needs '---', 'type: {'|'.join(sections)}', '---', then the text")
    entries[kind].append("* " + "\n".join(["  " + line if line else "" for line in body])[2:])
print("\n\n".join(title + "\n\n" + "\n".join(entries[kind]) for kind, title in sections.items() if entries[kind]))
PY
fi

kind="${1:?TYPE: note, breaking, feature, or fix}"
name="${2:?NAME: a short name in lowercase, such as update-token}"
text="${3:?TEXT: the entry}"
case "$kind" in note | breaking | feature | fix) ;; *)
	echo "TYPE is note, breaking, feature, or fix, not $kind" >&2
	exit 2
	;;
esac
[[ "$name" =~ ^[a-z0-9-]+$ ]] || {
	echo "NAME has only a-z, 0-9, and -" >&2
	exit 2
}
mkdir -p .changes
file=".changes/$(date -u +%Y%m%d%H%M%S)-$name.md"
printf -- '---\ntype: %s\n---\n%s\n' "$kind" "$text" >"$file"
echo "$file"
