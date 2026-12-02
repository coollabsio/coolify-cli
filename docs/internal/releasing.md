# Versions and releases

This is the plan for versions, releases, and the Coolify versions that the CLI supports. It
follows the plan of the Coolify Terraform provider.

## Version numbers

- The CLI has its own [semantic version](https://semver.org), not the version of Coolify.
  `CHANGELOG.md` says which Coolify versions each CLI version supports.
- **2.0.0 is the first stable release.** v1 is the Go CLI, so this CLI starts at v2. The
  releases before it (`0.1.0-alpha.N`, `2.0.0-beta.N`) can break a command or its output. Each
  such change has a line under `BREAKING CHANGES:` in `CHANGELOG.md`. From 2.0.0 on, only a
  new major version can.
- **Pre-releases:** `-alpha.N` for test releases, `-beta.N` before the first release of a
  version, `-rc.N` for a release candidate (`2.0.0-beta.1`, `2.1.0-rc.1`). GitHub marks them as
  pre-releases, and they never become "latest". The install scripts and `coolify update` take a
  pre-release only when there is no stable release yet, or when you name its version.

## Coolify versions

- The CLI supports the **three newest minor versions** of Coolify v4, now v4.5, v4.6, and v4.7:
  Coolify **v4.5.3 and newer**. CI runs the live tests on the newest patch of each of them.
- The oldest supported version is one that the live tests run on (`MINIMUM` in
  `src/versions.rs`). An older patch of the same minor version can have another API. A lint
  step of CI checks that `MINIMUM` is the oldest version of the live test matrix, and that the
  matrix has at most three minor versions.
- **A new minor version of Coolify** (v4.8.0) goes into the matrix of the live job in
  `ci.yml`, and the oldest minor version (v4.5) goes out. `MINIMUM` becomes the oldest version
  of the matrix, and a `note` change file says which versions the CLI now supports. The unit
  tests of `src/versions.rs` then fail for each command that needed a version below the new
  `MINIMUM`: remove those lines, as every supported Coolify has the command.
- **A new patch** (v4.7.11) replaces the patch of its minor version in the matrix. For the
  oldest minor version, `MINIMUM` moves with it.
- The CLI does not ask for the version before each command: that would cost one more request.
  When a command fails on a Coolify that is too old for it, the CLI reads the version once and
  says which version the command needs.
- A request must work on every supported version. The CLI does not send a field that an older
  Coolify refuses, unless the user gave its flag.

## How to release

Each change that a user notices has a change file in `.changes/`, in the same commit as the
change. `CHANGELOG.md` gets the entries only at a release, so branches never conflict in it.

```sh
scripts/change.sh fix storage-list "\`storage list\` no longer crashes when ..."
scripts/change.sh --notes    # the entries of the next release
```

The type is the section: `note` (NOTES), `breaking` (BREAKING CHANGES), `feature` (FEATURES),
or `fix` (BUG FIXES). Write the text for a user, and wrap it at 95 columns.

1. On an up-to-date `main` with a clean tree, run `scripts/release.sh 2.0.0-beta.1`. It:
   - sets the version in `Cargo.toml`, `Cargo.lock`, the snapshots, `docs/public/install.md`,
     `scripts/install.sh`, `examples/`, and the bug report form;
   - writes the change files into a dated section of `CHANGELOG.md` and removes them;
   - makes the commit `chore(release): set the version to 2.0.0-beta.1` and the signed tag
     `v2.0.0-beta.1`;
   - shows the commit and asks to push both. Say no to look at it first; the script prints how
     to undo it.
2. The pushed tag starts the `Release` workflow, which:
   - refuses a tag that is not on `main`, that differs from the version in `Cargo.toml`, or
     that has no dated section in `CHANGELOG.md`;
   - waits for the CI run of the commit on `main`, which the same push started. When it
     passes, the release doesn't run CI again; else it runs every check of the `CI` workflow;
   - builds the archives for Linux, macOS, and Windows (x86-64 and ARM64) and the SBOM;
   - signs `checksums.txt` (keyless, with the identity of the workflow at that tag) and checks
     the signature again;
   - publishes the GitHub release with the changelog section as its text, and build
     provenance attestations;
   - builds and pushes the container image.
3. Check the release: install it with `scripts/install.sh --version X`, and update to it with
   `coolify update` from the release before.

A release is never changed after it is published. A mistake gets a new version.

The release workflow tests and packages the CLI for Linux, macOS, and Windows on x86-64 and
ARM64. Linux binaries are static (musl), and Windows binaries need no Visual C++ runtime. Each
release includes a CycloneDX SBOM, SHA-256 checksums, and GitHub artifact attestations. The
publish job uses the `release` environment, so you can require an approval in the repository
settings.

## Branches and builds

The branches follow [Coolify's](https://github.com/coollabsio/coolify/blob/main/RELEASE.md),
without its CDN.

| Branch | Takes | Releases |
| ------ | ----- | -------- |
| `main` | everything for the Coolify versions that are out | releases with `scripts/release.sh` |
| `v5.x` | the commands and changes for Coolify v5 | a build for each new commit |

- **Merge forward:** each push to `main` merges `main` into every `vN.x` branch
  ([`merge-forward.yml`](../../.github/workflows/merge-forward.yml)), so they have every fix.
  On a conflict, the workflow opens a pull request from `chore/merge-main-into-vN.x`: resolve
  it there and merge it with a merge commit, never a squash.
- **Builds:** [`builds.yml`](../../.github/workflows/builds.yml) runs on each push to a
  `vN.x` branch, and after each merge forward into it. It creates a tag such as
  `v2.1.0-v5.20261202.1` for the newest commit (the next minor version after the branch's
  version, the line, the date, and a count) and starts the `Release` workflow on it. While a
  build waits, a newer push replaces it. A build is a signed GitHub pre-release with every
  archive, and the image tag `v5` moves to it. Its text is the change files of the branch.
- A build is for testers. `coolify update` of a build installs the newest build of its
  branch, and a release of `main` never updates to a build. The install scripts take a build
  only when its version is given: `sh -s -- --version 2.1.0-v5.20261202.1`.
- Commits on `vN.x` get change files as on `main`. The builds don't remove them.
- When Coolify vN is released, merge `vN.x` into `main` with a merge commit, release from
  `main`, and delete `vN.x`. The release for the older Coolify then needs a branch of its own,
  as Coolify keeps `v4.x`.
- The CI workflow runs on pushes and pull requests to `vN.x` too, and the build of a push
  waits for that CI run. A merge that the merge forward workflow pushes starts no workflow
  (GitHub doesn't run workflows for pushes of `GITHUB_TOKEN`), so its build runs every CI
  check itself.

## When the repository moves

The repository is `ShadowsWorkshop/coolify-cli-v2`. Its name is in the install scripts, in
`coolify update` (the download address, and the workflow identity of the signature), in the
container image name, and in the docs. All of them change together when the repository moves.

It moved once, from `ShadowArcanist/coolify-cli-v2`. GitHub sends the old addresses to the new
one, but the signatures of 0.1.0-alpha.4 and older have the identity of the old repository. So
the install scripts and `coolify update` accept a signature of either repository (`OLD_REPO`).
The images of 0.1.0-alpha.4 and older stay at `ghcr.io/shadowarcanist/coolify-cli-v2`.
