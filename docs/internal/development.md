# Development

This page is for the team. Only team members change this repository; see
[CONTRIBUTING](../../.github/CONTRIBUTING.md).

## Run locally

With the Rust toolchain from `rust-toolchain.toml` installed, run:

```sh
cargo run --locked -- help
cargo run --locked -- version
cargo run --locked -- version --format json
cargo run --locked -- completion zsh
```

Use `cargo test --locked` to run the tests. Use `cargo build --release --locked` to build the binary in `target/release/`. [Tests](testing.md) describes each group of tests.

## Changes of behavior

Every change of behavior from the Go CLI (v1) goes into [the migration guide](../public/migrating.md), with a **Breaking** mark when it can stop a script that works with v1. Every change that users see gets a change file in `.changes/` (`scripts/change.sh`); a release writes them into [`CHANGELOG.md`](../../CHANGELOG.md), as [Releasing](releasing.md#how-to-release) says.

## Commits

- Header: `type(scope): subject`, as in [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/). The scope is always there.
- Types: `feat`, `fix`, `refactor`, `perf`, `test`, `build`, `ci`, `docs`, `chore`.
- Scopes: `cli`, `api`, `config` (code); `cargo`, `docker` (build); `scripts` (install scripts); `workflows`, `security`, `deps`, `release` (CI); `security`, `examples`, `contributing` (docs). Add a scope only for a new area.
- Subject: imperative, lowercase, no period, at most 60 characters.
- Body: always. What changed and why, wrapped at 72 columns.
- Every commit is signed. One change per commit.

## API schema

[`openapi/coolify.json`](../../openapi/coolify.json) is a copy of [`openapi.json` from Coolify commit `7b3511c73`](https://github.com/coollabsio/coolify/blob/7b3511c73ff9f62863675c1f0ffd0c0f9a388e23/openapi.json). Tests check the CLI's API models against it. To update it, copy the file from a newer Coolify commit, change the commit link here, and run `cargo test --locked`.

## Generated docs

[`llms.txt`](../../llms.txt) and [`llms-full.txt`](../../llms-full.txt) are made by `coolify docs llms` from the command definitions. A test fails when they don't match the commands; after a change to the commands, run `UPDATE_SNAPSHOTS=1 cargo test docs` and commit the new files. `coolify docs man` and `coolify docs markdown` write man pages and Markdown pages.

The CLI pages of the [Coolify docs](https://coolify.io/docs/cli/what-is-the-coolify-cli) have a command reference that is generated, not written by hand. The script `scripts/generate-cli-command-reference.mjs` of the docs repository clones the CLI repository and reads `llms-full.txt` from its root. So:

- `llms-full.txt` stays in the root of this repository.
- The script reads the format of the Go CLI's `llms-full.txt` today: a `## Command Reference` section with `Command:` blocks. The v2 file has another format, so the script must change before the docs use v2.

## Workflow rules

- One workflow, [`ci.yml`](../../.github/workflows/ci.yml), has every check as a job: format and lint, the tests on three systems, the workflows and scripts, the dependencies, the fuzz tests, the live tests, and (on `main`) the comparison with the Go CLI. The release workflow calls it before it publishes, unless the CI run of the commit passes. [`merge-forward.yml`](../../.github/workflows/merge-forward.yml) and [`builds.yml`](../../.github/workflows/builds.yml) keep the `vN.x` branches, as [Releasing](releasing.md#branches-and-builds) says.
- Every workflow has `permissions: {}`, and each job names the permissions that it needs. `cache-mode: none` keeps the Actions cache out of every build.
- Each CI build starts from nothing, so `CARGO_INCREMENTAL=0` and `CARGO_PROFILE_DEV_DEBUG=0` save time. The fuzz tests run in five jobs at the same time, and each live job builds its tests while its Coolify starts.
- macOS ARM64 jobs run on Blacksmith runners (`blacksmith-6vcpu-macos-26`): GitHub's are often all busy. Its free minutes (2000) are few, so only these jobs use it.
- Actions are locked in `.github/workflows/actions.lock`. After a change to a `uses:` line, run `gh actions-lock` (the `github/gh-actions-lock` extension) and commit the lock file.
- `jactionlint` checks the workflows with the `pedantic` profile (`.github/jactionlint.yaml`), and `cargo deny` checks the dependencies for known vulnerabilities, licenses, and sources on each push and pull request. Between pushes, Dependabot alerts show a new vulnerability, and Dependabot proposes updates 7 days after a release ([`dependabot.yml`](../../.github/dependabot.yml)).

## Releases

[Releasing](releasing.md) has the plan for versions, releases, and the supported Coolify versions.
