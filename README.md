# Coolify CLI

The Rust CLI is in early development. Help, version, and context commands run offline. Project listing uses the selected Coolify instance. The Go CLI is on the `legacy` branch.

## Install

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/ShadowArcanist/coolify-cli-v2/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/ShadowArcanist/coolify-cli-v2/main/scripts/install.ps1 | iex
```

The scripts download a release from GitHub and install it only if its SHA-256 matches the release's `checksums.txt`. They never ask for administrator rights:

- Linux and macOS: `/usr/local/bin` if you can write to it, else `~/.local/bin`.
- Windows: `%LOCALAPPDATA%\Programs\coolify`, which the script adds to your user `PATH`.

The default is the latest stable release, or the newest pre-release if there is no stable release yet. To pin a version, use `sh -s -- --version 0.1.0-alpha.1` or set `COOLIFY_VERSION`. To choose the folder, use `--dir` or `COOLIFY_INSTALL_DIR`. For a reproducible install, load the script from the release tag instead of `main`.

To check where a downloaded archive was built, run `gh attestation verify <archive> --repo ShadowArcanist/coolify-cli-v2`.

## Run locally

With the Rust toolchain from `rust-toolchain.toml` installed, run:

```sh
cargo run --locked -- help
cargo run --locked -- version
cargo run --locked -- version --format json
cargo run --locked -- completion zsh
```

Use `cargo test --locked` to run the tests. Use `cargo build --release --locked` to build the binary in `target/release/`.

## Contexts and projects

A context is a saved Coolify instance: a name, a URL, and an API token. Contexts are stored in `~/.config/coolify/config.json` on Linux and macOS, or `%APPDATA%\coolify\config.json` on Windows. The file is the same as the Go CLI's, so existing contexts work.

```sh
coolify context add          # asks for the name, URL, and token
coolify context list
coolify context get staging --format json
coolify context use staging
coolify context use          # choose from a list
coolify project list
coolify project list --context production --format json
```

`context add` checks the token with `GET /version` before it saves the context. Use `--no-verify` to skip the check. The first context becomes the default. The token is never a command-line argument, so it stays out of shell history and process lists. Without a terminal, give every value up front:

```sh
printf '%s' "$TOKEN" | coolify context add ci --url https://coolify.example.com --token-stdin
COOLIFY_TOKEN=... coolify context add ci --url https://coolify.example.com
```

Without a terminal, a missing name, URL, or token is a usage error (exit code 2). The CLI never waits for input that nobody can give. Context output includes the name, URL, and default flag, never the token. Changes to the config are atomic, and a new config file is readable only by you. The project command requires HTTPS for remote instances and accepts HTTP for loopback addresses. Use `--context` for a single request or `context use` to change the default.

In CI and containers, set `COOLIFY_URL` and `COOLIFY_TOKEN` instead of a config file. API commands then use these values and do not read the config file. `--context` still selects a saved context. If only one of the two variables is set, the command fails.

```sh
COOLIFY_URL=https://coolify.example.com COOLIFY_TOKEN=... coolify project list
```

The project list follows `GET /api/v1/projects` in the pinned API schema. See [API schema](#api-schema).

## Output

At a terminal, commands use the Coolify look: a purple `coolify` header, a label column for prompts and status lines, aligned tables, a summary card, and errors with a red `error` badge and the next step. The exact Coolify purple needs a true-color terminal (`COLORTERM=truecolor`); other terminals get the nearest 256-color purple. When stdout goes to a pipe or a file, or `CI` or `TERM=dumb` is set, the output is plain and stable: tab-separated rows with a header line. `--format json` always prints JSON. Spinners and status lines go to stderr, so stdout has only data. Set `NO_COLOR=1` to turn off colors.

## Docker

Each release publishes a multi-arch image (`linux/amd64`, `linux/arm64`) to `ghcr.io/shadowarcanist/coolify-cli-v2`. Tags: the exact version on every release, and `latest` on stable releases only. The image has only the static binary, runs as UID 65532, and has a GitHub build provenance attestation.

```sh
docker run --rm -e COOLIFY_URL -e COOLIFY_TOKEN \
  ghcr.io/shadowarcanist/coolify-cli-v2:0.1.0-alpha.1 project list
```

To use saved contexts, mount the config folder at `/home/coolify/.config/coolify`. See [examples](examples/) for Compose, a Dockerfile, and CI.

## API schema

[`openapi/coolify.json`](openapi/coolify.json) is a copy of [`openapi.json` from Coolify commit `7b3511c73`](https://github.com/coollabsio/coolify/blob/7b3511c73ff9f62863675c1f0ffd0c0f9a388e23/openapi.json). Tests check the CLI's API models against it. To update it, copy the file from a newer Coolify commit, change the commit link here, and run `cargo test --locked`.

## Exit codes and errors

A failed command prints `error:` and, when there is a clear next step, `hint:` on stderr. With `--format json`, it prints one JSON line instead: `{"error":{"kind":"auth","message":"...","hint":"..."}}`. The `hint` field is present only when there is a hint. Argument errors are always plain text.

| Code | Kind | Meaning |
|---|---|---|
| 0 | | Success |
| 1 | `api` | Unexpected HTTP status or invalid API response |
| 2 | | Invalid command or arguments |
| 3 | `config` | Missing or invalid config, or no usable context |
| 4 | `auth` | The API rejected the token (HTTP 401 or 403) |
| 5 | `not_found` | The API has no such resource (HTTP 404) |
| 6 | `network` | No HTTP response (DNS, connection, TLS, or timeout) |
| 130 | `cancelled` | You stopped a prompt with Ctrl-C or Esc |

## Releases

A Git tag matching `v<Cargo.toml version>` starts the release workflow. It tests and packages the CLI for Linux, macOS, and Windows on x86-64 and ARM64. Linux binaries are static (musl), and Windows binaries need no Visual C++ runtime. Each release includes a CycloneDX SBOM, SHA-256 checksums, and GitHub artifact attestations. The publish job uses the `release` environment, so you can require an approval in the repository settings.

## License

[Apache License 2.0](LICENSE)
