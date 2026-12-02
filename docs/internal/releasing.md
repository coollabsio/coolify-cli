# Versions and releases

This page is for the team. It tells how a change gets to users: change files, releases from
`main`, the `v5.x` branch and its builds, and the Coolify versions that the CLI supports.
[Workflows](workflows.md) tells what each GitHub workflow does and what to do when one fails.

## Overview

```
 a change on main ──► CI ──► merge forward ──► v5.x ──► CI ──► build v2.1.0-v5.20261202.1
       │                                         ▲                (pre-release, image :v5)
       │                                         │
       │                       a change on v5.x ─┘
       ▼
 scripts/release.sh 2.0.0 ──► tag v2.0.0 ──► Publish a release ──► GitHub release, image :2.0.0
```

| You want to | Do this |
| ----------- | ------- |
| Fix or change something for Coolify v4 | Commit to `main` with a [change file](#change-files) |
| Add a command for Coolify v5 | Commit to `v5.x` with a change file. A [build](#builds-of-v5x) follows |
| Publish a release | [`scripts/release.sh VERSION`](#release-from-main) on `main` |
| Give a tester the newest v5 CLI | Send them the [install command of a build](#builds-of-v5x) |
| Support a new Coolify version | Follow [A new Coolify version](#a-new-coolify-version) |

## Version numbers

- The CLI has its own [semantic version](https://semver.org), not the version of Coolify.
  `CHANGELOG.md` says which Coolify versions each CLI version supports.
- **2.0.0 is the first stable release.** v1 is the Go CLI, so this CLI starts at v2. The
  releases before it (`0.1.0-alpha.N`, `2.0.0-beta.N`) can break a command or its output. Each
  such change has a line under `BREAKING CHANGES:` in `CHANGELOG.md`. From 2.0.0 on, only a
  new major version can.
- **Pre-releases:** `-alpha.N` for test releases, `-beta.N` before the first release of a
  version, `-rc.N` for a release candidate (`2.0.0-beta.1`, `2.1.0-rc.1`).
- **Builds** of a `vN.x` branch: `2.1.0-v5.20261202.1` is the next minor version after the
  version of the branch, the line (`v5`), the date, and a count for that day.
- GitHub marks pre-releases and builds as pre-releases, and they never become "Latest". The
  install scripts and `coolify update` take a pre-release only when there is no stable release
  yet, or when you give its version. They never take a build unless you give its version.

> [!NOTE]
> Until 2.0.0, every release is a pre-release, so GitHub shows no release in the sidebar of
> the repository, only tags. The releases are on the
> [Releases page](https://github.com/ShadowsWorkshop/coolify-cli-v2/releases). 2.0.0 becomes
> "Latest".

## Change files

Each change that a user notices has a change file in `.changes/`, in the same commit as the
change. `CHANGELOG.md` gets the entries only at a release, so branches never conflict in it.
Do not edit `CHANGELOG.md` by hand.

```sh
scripts/change.sh fix storage-list "\`storage list\` no longer crashes when ..."
scripts/change.sh --notes    # the entries of the next release, as CHANGELOG.md will show them
```

The type is the section: `note` (NOTES), `breaking` (BREAKING CHANGES), `feature` (FEATURES),
or `fix` (BUG FIXES). Write the text for a user, and wrap it at 95 columns. The script writes
a file such as `.changes/20261202152403-storage-list.md`:

```markdown
---
type: fix
---
`storage list` no longer crashes when ...
```

You can edit the file before the release. A change of behavior from the Go CLI also goes into
[the migration guide](../public/migrating.md).

## Release from main

A release needs a clean tree on `main`, equal to `origin/main`, and at least one change file.

1. Look at the notes: `scripts/change.sh --notes`.
2. Run `scripts/release.sh 2.0.0-beta.2` (or `2.0.0`, `2.0.0-rc.1`). It:
   - refuses a version that is not newer than the version in `Cargo.toml`;
   - sets the version in `Cargo.toml`, `Cargo.lock`, the snapshots, `docs/public/install.md`,
     `scripts/install.sh`, `examples/`, and the bug report form;
   - writes the change files into a dated section of `CHANGELOG.md` and removes them;
   - makes the signed commit `chore(release): set the version to 2.0.0-beta.2` and the signed
     tag `v2.0.0-beta.2`;
   - shows the commit and asks to push both. Nothing leaves your machine before you say `y`.
     Say no to look at it first. To undo it then: `git tag -d v2.0.0-beta.2 && git reset --hard
     HEAD~1`.
3. The push starts CI on `main`, and the tag starts the `Publish a release` workflow. The release:
   - refuses a tag that is not on `main`, that differs from the version in `Cargo.toml`, or
     that has no dated section in `CHANGELOG.md`;
   - waits for the CI run of the commit on `main`. When it passes, the release doesn't run CI
     again. Else the release runs every check of the `Tests and checks` workflow itself;
   - builds the archives for Linux, macOS, and Windows (x86-64 and ARM64) and the SBOM;
   - signs `checksums.txt` (keyless, with the identity of the workflow at that tag) and checks
     the signature again;
   - publishes the GitHub release with the changelog section as its text, and build
     provenance attestations;
   - builds and pushes the container image: `ghcr.io/shadowsworkshop/coolify-cli-v2:VERSION`,
     and `:latest` for a stable release.
4. Check the release: install it with `scripts/install.sh --version 2.0.0-beta.2`, and update
   to it with `coolify update` from the release before.

A release takes about 20 minutes. A release is never changed after it is published: a mistake
gets a new version. When a job of the release fails, see
[Workflows](workflows.md#when-a-workflow-fails).

Linux binaries are static (musl), and Windows binaries need no Visual C++ runtime. Each
release has a CycloneDX SBOM, SHA-256 checksums, and GitHub artifact attestations. The publish
job uses the `release` environment, so you can require an approval in the repository settings.

## Branches

The branches follow [Coolify's](https://github.com/coollabsio/coolify/blob/main/RELEASE.md),
without its CDN.

| Branch | Takes | Releases |
| ------ | ----- | -------- |
| `main` | everything for the Coolify versions that are out (v4) | releases with `scripts/release.sh` |
| `v5.x` | the commands and changes for Coolify v5 | a build for each new commit |

- **Work for Coolify v4 goes to `main`.** Do not commit a fix to `v5.x` that `main` needs too:
  commit it to `main`, and the merge forward brings it to `v5.x`.
- **Work for Coolify v5 goes to `v5.x`.** Use change files there as on `main`. The builds do not
  remove them; the release after `v5.x` is merged into `main` does.
- **Merge forward:** each push to `main` merges `main` into every `vN.x` branch
  ([`Merge main into vN.x`](../../.github/workflows/merge-main.yml)), so they have every fix.
  You do nothing, unless the merge has a conflict: see
  [Workflows](workflows.md#a-merge-forward-has-a-conflict).
- **No merge back:** `vN.x` is never merged into `main` while Coolify vN is not released.

### Builds of v5.x

[`Build a vN.x branch`](../../.github/workflows/build-branch.yml) runs on each push to a `vN.x` branch, and
after each merge forward into it. It creates a tag such as `v2.1.0-v5.20261202.1` on the
newest commit and starts the `Publish a release` workflow on it. The release waits for the CI run of
that commit, then publishes a signed GitHub pre-release with every archive, and moves the
image tag `:v5` to it. Its text is the change files of the branch.

- A commit that has a build already gets no second build. While a build waits, a newer push
  replaces it: the newest commit gets the build.
- Builds are for testers. Install one by its version:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.sh \
    | sh -s -- --version 2.1.0-v5.20261202.1
  docker run --rm ghcr.io/shadowsworkshop/coolify-cli-v2:v5 version
  ```

- `coolify update` of a build installs the newest build of its branch. A release of `main`
  never updates to a build, and a build never updates to a release of `main`.

### When Coolify v5 is released

1. Merge `v5.x` into `main` with a merge commit, never a squash.
2. Release from `main`: the change files of `v5.x` go into that release. The minor or major
   version follows the changes (2.1.0, or 3.0.0 when a command breaks).
3. Delete `v5.x`. Its builds stay on the Releases page.
4. If users of Coolify v4 still need fixes, make a `v4.x` branch from the last commit for v4,
   as Coolify keeps `v4.x`. `release.sh` then needs a change to release from it.

To start the branch for the next major version (`v6.x`), push it from `main`. The merge
forward and the builds find every branch named `vN.x`; they need no change.

## Coolify versions

- The CLI supports the **three newest minor versions** of Coolify v4, now v4.5, v4.6, and v4.7:
  Coolify **v4.5.3 and newer**. CI runs the live tests on the newest patch of each of them.
- The oldest supported version is one that the live tests run on (`MINIMUM` in
  `src/versions.rs`). An older patch of the same minor version can have another API. A lint
  step of CI checks that `MINIMUM` is the oldest version of the live test matrix, and that the
  matrix has at most three minor versions.
- The CLI does not ask for the version before each command: that would cost one more request.
  When a command fails on a Coolify that is too old for it, the CLI reads the version once and
  says which version the command needs.
- A request must work on every supported version. The CLI does not send a field that an older
  Coolify refuses, unless the user gave its flag.

### A new Coolify version

**A new minor version** (v4.8.0):

1. In the `live` job of [`ci.yml`](../../.github/workflows/ci.yml), add `v4.8.0` with its
   release commit to `coolify:` and `include:`, and remove the oldest minor version (v4.5.3).
2. Set `MINIMUM` in `src/versions.rs` to the oldest version that stays (`(4, 6, 0)`).
3. Run `cargo test --locked --bin coolify versions`. A test fails for each command that needed
   a version below the new `MINIMUM`: remove those lines, as every supported Coolify has the
   command.
4. Add a change file: `scripts/change.sh note coolify-versions "The CLI supports Coolify v4.6.0
   and newer: ..."`. Change the versions in `docs/public/usage.md` and in this page.

**A new patch** (v4.7.11) replaces the patch of its minor version in the matrix. For the
oldest minor version, `MINIMUM` moves with it.

## When the repository moves

The repository is `ShadowsWorkshop/coolify-cli-v2`. Its name is in the install scripts, in
`coolify update` (the download address, and the workflow identity of the signature), in the
container image name, and in the docs. All of them change together when the repository moves.

It moved once, from `ShadowArcanist/coolify-cli-v2`. GitHub sends the old addresses to the new
one, but the signatures of 0.1.0-alpha.4 and older have the identity of the old repository. So
the install scripts and `coolify update` accept a signature of either repository (`OLD_REPO`).
The images of 0.1.0-alpha.4 and older stay at `ghcr.io/shadowarcanist/coolify-cli-v2`.
