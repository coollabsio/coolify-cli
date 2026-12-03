# Docs

## For users

- [Install and update](public/install.md): the install scripts, signature checks, the Docker image, and HTTPS certificates.
- [Use the CLI](public/usage.md): contexts, applications, services, deployments, servers, any API endpoint, output, and exit codes.
- [Migrate from v1](public/migrating.md): every change in behavior from the Go CLI, with **Breaking** marks.
- [`llms.txt`](../llms.txt) and [`llms-full.txt`](../llms-full.txt): the rules for AI agents, and every command with its flags.
- The [Coolify docs](https://coolify.io/docs/cli/what-is-the-coolify-cli) have the CLI pages and a command reference that is generated from this repository.

## For the team

- [Development](internal/development.md): run the CLI, commits, the API schema, and generated docs.
- [Tests](internal/testing.md): the test groups, live tests against a real Coolify, fuzz, contract, and terminal tests.
- [Releasing](internal/releasing.md): versions, change files, the release steps, the version branches (`v4.8.x`, `v5.x`) and their builds, and the supported Coolify versions.
- [Workflows](internal/workflows.md): what each GitHub workflow does, CI, and what to do when a workflow fails.
