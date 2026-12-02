# Versions and releases

This is the plan for versions, releases, and the Coolify versions that the CLI supports. It
follows the plan of the Coolify Terraform provider.

## Version numbers

- The CLI has its own [semantic version](https://semver.org), not the version of Coolify.
  `CHANGELOG.md` says which Coolify versions each CLI version supports.
- **0.x:** a release can break a command or its output. Each such change has a line under
  `BREAKING CHANGES:` in `CHANGELOG.md`. From 1.0.0 on, only a new major version can.
- **Pre-releases:** `-alpha.N` for test releases, `-rc.N` for a release candidate
  (`0.1.0-alpha.2`, `0.1.0-rc.1`). GitHub marks them as pre-releases, and they never become
  "latest". The install scripts and `coolify update` take a pre-release only when there is no
  stable release yet, or when you name its version.
- Until 0.1.0, the releases are test releases (`0.1.0-alpha.N`). They prove the release
  workflow, the install scripts, and `coolify update`.

## Coolify versions

- The CLI supports Coolify **v4.5.3 and newer**. CI runs the live tests on the newest patch of
  each minor version (v4.5, v4.6, v4.7), and each night on the newest release.
- The oldest supported version is one that the live tests run on (`MINIMUM` in
  `src/versions.rs`). An older patch of the same minor version can have another API.
- The CLI does not ask for the version before each command: that would cost one more request.
  When a command fails on a Coolify that is too old for it, the CLI reads the version once and
  says which version the command needs.
- A request must work on every supported version. The CLI does not send a field that an older
  Coolify refuses, unless the user gave its flag.

## How to release

1. Set the version: `version` in `Cargo.toml`, then `cargo build` (updates `Cargo.lock`),
   `UPDATE_SNAPSHOTS=1 cargo test --bin coolify`, and the version in
   `docs/public/install.md`, `scripts/install.sh`, and `examples/`.
2. In `CHANGELOG.md`, give the section of the version a date: `## 0.1.0 (2026-12-01)`, not
   `(Unreleased)`. Commit and push to `main`. Wait for a green CI run.
3. Tag that commit with a signed tag and push the tag:
   `git tag -s v0.1.0 -m v0.1.0 && git push origin v0.1.0`.
4. The `Release` workflow then:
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
5. Check the release: install it with `scripts/install.sh --version X`, and update to it with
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
