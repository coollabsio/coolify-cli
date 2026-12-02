# Coolify CLI

The command-line interface of [Coolify](https://coolify.io), a self-hostable platform for applications, databases, and services.

Coolify CLI v2 is a rewrite in Rust. It is in its pre-release phase: it has every command of the Go CLI (v1) and of the released Coolify API, but output and flags can still change before 2.0. The Go CLI is on the `legacy` branch. Coming from v1? [The migration guide](docs/public/migrating.md) lists every change in behavior.

## Install

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.ps1 | iex
```

The scripts check the download against the release's checksums, and its signature when cosign is installed. [Install and update](docs/public/install.md) has the details, the Docker image, and how to pin a version.

## Start

```sh
coolify context add          # connect an instance: the address, an API token, and a name
coolify project list
coolify deploy name shop --wait
coolify app logs UUID --follow
```

In CI, set `COOLIFY_URL` and `COOLIFY_TOKEN` instead of a saved context. Add `--format json` to read the output in a script.

## Docs

- [Use the CLI](docs/public/usage.md): every area of the CLI by task, output, and exit codes.
- The [Coolify docs](https://coolify.io/docs/cli/what-is-the-coolify-cli) have the CLI pages and a command reference that is generated from this repository.
- [`llms.txt`](llms.txt) has the rules for AI agents.
- [`CHANGELOG.md`](CHANGELOG.md) has what each release changed.
- [All docs](docs/README.md), also those for the team.

## Report a bug

Open an [issue](https://github.com/ShadowsWorkshop/coolify-cli-v2/issues/new/choose) with the bug report form. Report a vulnerability privately, as the [security policy](.github/SECURITY.md) says.

## Contributing

Only the Coolify team changes this repository, and pull requests from outside the team are not accepted. See [CONTRIBUTING](.github/CONTRIBUTING.md).

## License

[Apache License 2.0](LICENSE)
