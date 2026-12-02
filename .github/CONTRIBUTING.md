# Contributing

Only the Coolify team changes this repository. Pull requests from outside the team are not accepted, and are closed without review.

## Report a bug

Open an [issue](https://github.com/ShadowsWorkshop/coolify-cli-v2/issues/new/choose) with the bug report form. Give:

- the CLI version (`coolify version`) and the Coolify version (`coolify context version`)
- your operating system
- the command, what it did, and what you expected
- the output with `--verbose`

Remove tokens, passwords, and addresses that you want to keep private before you post. The CLI never prints a token unless you pass `--show-sensitive`.

A bug in Coolify itself, not in the CLI, goes to the [Coolify repository](https://github.com/coollabsio/coolify/issues).

## Report a vulnerability

Do not open an issue. Follow the [security policy](SECURITY.md).

## For the team

Start with [Development](../docs/internal/development.md). A change that a user notices needs a change file (`scripts/change.sh`), as [Releasing](../docs/internal/releasing.md#how-to-release) says. Do not edit `CHANGELOG.md` by hand.
