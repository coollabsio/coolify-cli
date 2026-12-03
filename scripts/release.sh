#!/usr/bin/env bash
# Releases the CLI from main, as docs/internal/releasing.md says: it sets the version in every
# file that names it, writes the change files (.changes/) into CHANGELOG.md, and makes a
# signed commit and a signed tag. Then it asks to push both; the tag starts the Release
# workflow. Nothing leaves this machine before you say yes.
#
#   scripts/release.sh VERSION   # 2.0.0, 2.0.0-beta.1, 2.0.0-rc.1
set -euo pipefail

die() {
	echo "$*" >&2
	exit 1
}

version="${1:?VERSION, such as 2.0.0-beta.1}"
version="${version#v}"
tag="v$version"
cd "$(git rev-parse --show-toplevel)"

[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-(alpha|beta|rc)\.[0-9]+)?$ ]] ||
	die "$version is not a release version: 2.0.0, 2.0.0-alpha.1, 2.0.0-beta.1, or 2.0.0-rc.1"
[ "$(git branch --show-current)" = main ] || die "Release from main."
[ -z "$(git status --porcelain --untracked-files=no)" ] || die "Commit or stash your changes first."
git fetch --quiet --tags origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || die "main is not the same as origin/main."
! git rev-parse --quiet --verify "refs/tags/$tag" >/dev/null || die "$tag exists already."

current="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
python3 -I - "$version" "$current" <<'PY' || die "$version is not newer than $current."
import sys

def key(version):
    core, _, pre = version.partition("-")
    parts = [(0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split(".")] if pre else []
    # A release sorts after its pre-releases.
    return tuple(map(int, core.split("."))), (not pre, parts)

sys.exit(0 if key(sys.argv[1]) > key(sys.argv[2]) else 1)
PY
notes="$(scripts/change.sh --notes)"
[ -n "$notes" ] || die "No change files in .changes/: add them with scripts/change.sh."

# The files that name the current version for users. Each one must still name it.
files=(.github/ISSUE_TEMPLATE/bug_report.yml docs/public/install.md scripts/install.sh
	examples/README.md examples/Dockerfile examples/compose.yaml examples/github-actions.yml
	examples/gitlab-ci.yml)
for file in "${files[@]}"; do
	grep -qF -- "$current" "$file" || die "$file doesn't name $current. Fix it first."
	CURRENT="$current" VERSION="$version" perl -pi -e 's/\Q$ENV{CURRENT}\E/$ENV{VERSION}/g' "$file"
done
.github/scripts/set-version.sh "$version"
# The snapshots that show the version (src/ui/style/snapshot.txt).
UPDATE_SNAPSHOTS=1 cargo test --quiet --locked --bin coolify >/dev/null

{
	printf '## %s (%s)\n\n%s\n\n' "$version" "$(date -u +%Y-%m-%d)" "$notes"
	cat CHANGELOG.md
} >CHANGELOG.md.new
mv CHANGELOG.md.new CHANGELOG.md
git rm --quiet .changes/*.md
git add Cargo.toml Cargo.lock CHANGELOG.md src/ui/style/snapshot.txt llms.txt llms-full.txt "${files[@]}"
git commit --quiet -m "chore(release): set the version to $version" \
	-m "The release notes in CHANGELOG.md come from the change files, which are removed."
git tag -s "$tag" -m "$tag"
git show --stat --format='%h %s' HEAD
echo
read -r -p "Push main and $tag to origin? The tag starts the Publish a release workflow. [y/N] " answer
if [ "$answer" = y ]; then
	git push --atomic origin main "$tag"
else
	echo "Not pushed. To undo: git tag -d $tag && git reset --hard HEAD~1"
fi
