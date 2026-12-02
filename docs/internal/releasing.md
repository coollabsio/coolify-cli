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

- The CLI supports Coolify **v4.5.3 and newer**. CI runs the live tests on the newest patch of
  each minor version (v4.5, v4.6, v4.7).
- The oldest supported version is one that the live tests run on (`MINIMUM` in
  `src/versions.rs`). An older patch of the same minor version can have another API.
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
   - runs every check of the `CI` workflow, unless CI passed for that commit on `main`
     already (the same workflow on the same code);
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

## A coming Coolify version (later)

Not set up yet. The rule for when work on the next Coolify minor version starts:

- `main` builds the stable releases for the Coolify versions that are out.
- A branch `release/coolify-<x.y>` follows a coming Coolify version, and builds pre-releases:
  `-alpha.N` while that Coolify is not released, `-rc.N` while it is a release candidate.
- When that Coolify is released, the branch merges into `main`, and the next stable release
  has it.
- The release workflow accepts only tags on `main` today. It must then also accept a
  pre-release tag on a `release/*` branch.

## When the repository moves

The repository is `ShadowsWorkshop/coolify-cli-v2`. Its name is in the install scripts, in
`coolify update` (the download address, and the workflow identity of the signature), in the
container image name, and in the docs. All of them change together when the repository moves.

It moved once, from `ShadowArcanist/coolify-cli-v2`. GitHub sends the old addresses to the new
one, but the signatures of 0.1.0-alpha.4 and older have the identity of the old repository. So
the install scripts and `coolify update` accept a signature of either repository (`OLD_REPO`).
The images of 0.1.0-alpha.4 and older stay at `ghcr.io/shadowarcanist/coolify-cli-v2`.
