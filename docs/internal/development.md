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

Every change of behavior from the Go CLI (v1) goes into [the migration guide](../public/migrating.md), with a **Breaking** mark when it can stop a script that works with v1. Every change that users see gets a change file in `.changes/` (`scripts/change.sh`); a release writes them into [`CHANGELOG.md`](../../CHANGELOG.md), as [Releasing](releasing.md#change-files) says.

## Commits

- Header: `type(scope): subject`, as in [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/). The scope is always there.
- Types: `feat`, `fix`, `refactor`, `perf`, `test`, `build`, `ci`, `docs`, `chore`.
- Scopes: `cli`, `api`, `config` (code); `cargo`, `docker` (build); `scripts` (install scripts); `workflows`, `security`, `deps`, `release` (CI); `security`, `examples`, `contributing` (docs). Add a scope only for a new area.
- Subject: imperative, lowercase, no period, at most 60 characters.
- Body: always. What changed and why, wrapped at 72 columns.
- Every commit is signed. One change per commit.

## API schema

[`openapi/coolify.json`](../../openapi/coolify.json) is a copy of [`openapi.json` from Coolify commit `3307d01e9`](https://github.com/coollabsio/coolify/blob/3307d01e99d9a37aae8917ef0b978735483d5c65/openapi.json) of the `next` branch (Coolify v4.8; on `main`, the newest release). Tests check the CLI's API models against it. To update it, copy the file from a newer Coolify commit, change the commit link here, and run `cargo test --locked`.

## Generated docs

[`llms.txt`](../../llms.txt) and [`llms-full.txt`](../../llms-full.txt) are made by `coolify docs llms` from the command definitions. A test fails when they don't match the commands; after a change to the commands, run `UPDATE_SNAPSHOTS=1 cargo test docs` and commit the new files. `coolify docs man` and `coolify docs markdown` write man pages and Markdown pages.

The CLI pages of the [Coolify docs](https://coolify.io/docs/cli/what-is-the-coolify-cli) have a command reference that is generated, not written by hand. The script `scripts/generate-cli-command-reference.mjs` of the docs repository clones the CLI repository and reads `llms-full.txt` from its root. So:

- `llms-full.txt` stays in the root of this repository.
- The script reads the format of the Go CLI's `llms-full.txt` today: a `## Command Reference` section with `Command:` blocks. The v2 file has another format, so the script must change before the docs use v2.

## Workflows

[Workflows](workflows.md) has what each GitHub workflow does, the rules for all of them, and what to do when one fails.

## Releases

[Releasing](releasing.md) has the versions, change files, the release steps, the version branches (`v4.8.x`, `v5.x`) and their builds, and the supported Coolify versions.
