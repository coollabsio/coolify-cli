# Coolify CLI

Coolify CLI v2 is a rewrite in Rust. It is in its pre-release phase: it has every command of the Go CLI (v1) and of the released Coolify API, but output and flags can still change before 2.0. The Go CLI is on the `legacy` branch. Coming from v1? [MIGRATING.md](MIGRATING.md) lists every change in behavior.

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

The default is the latest stable release, or the newest pre-release if there is no stable release yet. To pin a version, use `sh -s -- --version 0.1.0-alpha.4` or set `COOLIFY_VERSION`. To choose the folder, use `--dir` or `COOLIFY_INSTALL_DIR`. For a reproducible install, load the script from the release tag instead of `main`.

Each release is signed without a stored key ([Sigstore](https://www.sigstore.dev) keyless signing): the release workflow signs `checksums.txt` with its GitHub identity. When [cosign](https://docs.sigstore.dev/cosign/system_config/installation/) is installed, the install scripts and `coolify update` check that signature, and stop if it isn't valid. Without cosign they check the SHA-256 only and say so. To insist on the signature, set `COOLIFY_REQUIRE_SIGNATURE=1` for the scripts, or use `coolify update --require-signature`. Releases up to 0.1.0-alpha.4 have no signature.

To check a download by hand:

```sh
cosign verify-blob --bundle checksums.txt.sigstore.json \
  --certificate-identity https://github.com/ShadowArcanist/coolify-cli-v2/.github/workflows/release.yml@refs/tags/vVERSION \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com checksums.txt
```

Each archive also has a GitHub build attestation: `gh attestation verify <archive> --repo ShadowArcanist/coolify-cli-v2`.

To update, run `coolify update`. It checks the download against `checksums.txt` the same way, and replaces the binary only after the new one runs. `coolify update VERSION` installs one version, and `coolify update --check` only says if a newer release is available.

## Run locally

With the Rust toolchain from `rust-toolchain.toml` installed, run:

```sh
cargo run --locked -- help
cargo run --locked -- version
cargo run --locked -- version --format json
cargo run --locked -- completion zsh
```

Use `cargo test --locked` to run the tests. Use `cargo build --release --locked` to build the binary in `target/release/`.

### Tests against a real Coolify

The `tests/live_*.rs` files run the CLI against a real Coolify. Each file is one group:

| Group | What it does |
|---|---|
| `live_core` | Contexts, projects and environments, keys, tags, shared variables of every scope, cloud-init scripts, teams, notifications, the audit log, GitHub and GitLab apps, `api`, and every list in each format |
| `live_apps` | Applications from an image, a Dockerfile, a public repository, and with a deploy key; settings, variables (also for previews), storages, scheduled tasks (also one that runs now), tags; a deployment by UUID, name, tag, and batch, with `--follow`, cancel, restart, and stop; move and clone. One test is the proof of a deployment: the page of the container must show the variable that was set |
| `live_databases` | Every engine, settings, variables, scheduled backups, storages, tags, a database that runs, makes a backup, and restores a file that the CLI uploads; move and clone. One test is the proof of the credentials: a login with the user, password, and database that were set must work on the public port |
| `live_services` | A Docker Compose service with its parts, a one-click service, variables, tasks, tags, storages, move and clone, and a service that runs: each part stops and starts by itself, and a task runs in a container. A backup file is imported into the PostgreSQL of a service, with a query as the proof, and a file that PostgreSQL refuses ends as an error |
| `live_servers` | The views of a server, destinations, tokens and storages that a provider refuses, and a server that is added, checked, and removed |
| `live_inputs` | Strange and random text as names, identifiers, values, `.env` files, and field values: what Coolify takes must come back as it went in, and no output may break a table or a terminal |
| `live_access` | Who may do what. A read token reads, and each change is refused with the name of the missing permission; secrets go only to a token with `read:sensitive`; deploying needs `deploy`; a second team does not see or reach what the first team has; the team commands with two teams and two members; an expired token |
| `live_backups` | Backups to a real S3 storage (MinIO next to the test Coolify): a storage that works and one with a wrong secret, a database backup that is uploaded and restored from S3, and the backup of a volume of an application and of a service (the service test also runs without S3) |
| `live_races` | More than one client on one thing at the same time. Clients that change different settings lose nothing; many clients that write one value leave one whole value; many clients that create the same thing (when Coolify adds a variable twice, the CLI must say so, change nothing, and repair it by UUID); a delete while others change and read; `env sync` while another client adds variables; three deployments at once, and a stop against a deployment. One test has a writer inside Coolify that saves as the web UI does, against the CLI |

Each test makes its own `clitest-…` resources and deletes them, also when it fails. The tests are skipped unless `COOLIFY_LIVE=1` is set:

```sh
COOLIFY_LIVE=1 COOLIFY_URL=https://coolify.example.com COOLIFY_TOKEN=… \
  cargo test --locked --test 'live_*' -- --test-threads=1
```

The token needs the `root` ability. The tests that change the settings of the whole instance run only with `COOLIFY_LIVE_THROWAWAY=1`. Some tests need what only the CI script makes in the database of its Coolify, and end without a check elsewhere: the server test (an SSH key), the `access` group (tokens with fewer permissions and a second team), the `backups` group (an S3 storage), and the web UI test of the `races` group (the Coolify container on the same machine). `LIVE_RANDOM` sets how many random texts each input test adds.

The [`Nightly`](.github/workflows/nightly.yml) workflow runs the same groups against the newest Coolify release, and the fuzz tests with 20000 cases each.

In CI, each group is one `Live tests` job with a throwaway Coolify of its own, started by [`.github/scripts/coolify-up.sh`](.github/scripts/coolify-up.sh), so the groups run at the same time and need no secret. The Coolify release is set in the matrix of that job in [`ci.yml`](.github/workflows/ci.yml).

### Fuzz tests

`tests/fuzz.rs` needs no Coolify. It runs every command of the CLI with random flags and values against a server that gives random answers (wrong types, cut-off JSON, HTML, any status), and it feeds random `.env` and config files. Whatever comes in, the CLI must end with one of its exit codes, never crash or hang, and print nothing that takes over a terminal.

```sh
cargo test --locked --test fuzz                              # a short run
FUZZ_RUNS=3000 cargo test --locked --test fuzz -- --nocapture  # as the Fuzz job in CI
```

Each test prints its `FUZZ_SEED`. Set that variable to repeat a failed run. For random answers, the fuzz tests also check that no output has the API token, that a secret in any place of an answer never shows without `--show-sensitive`, and that each HTTP status gives its exit code.

### Contract test

`tests/contract.rs` runs every command once with every flag and once with only the flags that it needs, against a server that answers from [`openapi/coolify.json`](openapi/coolify.json). Each request must be in that schema: the method, the path, each query parameter, and each field of the body. With the answer of the schema, each command must end with success. So a wrong path or field name fails here for every command, also for those that need an account at a cloud provider. The known gaps of the schema are a list in the test, each with its reason.

### Broken servers

`tests/faults.rs` gives the CLI servers that break HTTP: a connection that closes early, a body shorter or far longer than its length, chunks without end, redirects, and a server that never answers. The CLI must end in time with an error of its own, stop reading at its limit, never follow a redirect (the token would go to another host), and send the token only in its header.

### Races

`tests/races.rs` plays the moments between two requests of one command, with a server that changes its answer at an exact request: a variable, a tag, an application, or a deployment that another client removes after the CLI read it, a conflict that the server reports, and a connection that closes after a change was sent. The CLI must report "not found" or the conflict as the server gave it, and must never send a change a second time. `env sync` must send only the keys of its file, so it cannot undo the change of another client.

`tests/config_races.rs` runs `coolify` commands that change the config of the machine at the same moment: twelve that add a context, eight that add the same name, changes of different parts of one context, and a delete against a rename. No change may be lost, no name may be there twice, and a command that came too late must say why. A lock that stays must end the command after about ten seconds, and a token is not saved when the address of its context changed during the check of the token. `tests/update.rs` runs two updates at once: the binary must be whole.

### Terminal tests

`tests/terminal.rs` runs the CLI at a pseudo terminal, types into it, and reads the screen (Linux and macOS; it needs `python3` for the pseudo terminal). It covers the connect wizard, a problem and a new answer, the line keys, a paste, the pickers, the question before a delete, Ctrl+C and Esc, Ctrl+Z, and the kill signals, also while the output waits. After each of them the terminal must be as the shell had it. Two more tests check that text from a server can't steer the terminal (in a table and in JSON), and that a table is as wide as the terminal.

### Which commands have a live test

[`tests/live/not-covered.txt`](tests/live/not-covered.txt) lists the commands that no live test runs; most of them need an account at an outside service. `cargo test --test coverage` fails when the list is out of date, so a new command gets a live test or a line there on purpose. `UPDATE_SNAPSHOTS=1 cargo test --test coverage` writes the list again.

### Workflow rules

- One workflow, [`ci.yml`](.github/workflows/ci.yml), has every check as a job: format and lint, the tests on three systems, the workflows and scripts, the dependencies, the fuzz tests, the live tests, and (on `main`) the comparison with the Go CLI. The release workflow calls it before it publishes, and [`nightly.yml`](.github/workflows/nightly.yml) runs the checks that depend on the outside world.
- Every workflow has `permissions: {}`, and each job names the permissions that it needs. `cache-mode: none` keeps the Actions cache out of every build.
- Actions are locked in `.github/workflows/actions.lock`. After a change to a `uses:` line, run `gh actions-lock` (the `github/gh-actions-lock` extension) and commit the lock file.
- `jactionlint` checks the workflows with the `pedantic` profile (`.github/jactionlint.yaml`), and `cargo deny` checks the dependencies for known vulnerabilities, licenses, and sources on each push and pull request. Between pushes, Dependabot alerts show a new vulnerability, and Dependabot proposes updates 7 days after a release ([`dependabot.yml`](.github/dependabot.yml)).

## Contexts and projects

A context is a saved Coolify instance: a name, a URL, and an API token. Contexts are stored in `~/.config/coolify/config.json` on Linux and macOS, or `%APPDATA%\coolify\config.json` on Windows. The file is the same as the Go CLI's, so existing contexts work.

```sh
coolify context add          # asks for the address, token, and name
coolify context list
coolify context get staging --format json
coolify context use staging
coolify context use          # choose from a list
coolify context verify       # check the address and the token
coolify context version      # the Coolify version of the instance
coolify context update staging --name stage --url coolify.example.com
coolify context set-token staging   # asks for the new token, hidden
coolify context delete staging
coolify project list
coolify project list --context production --format json
```

`context add` asks one question at a time: the address (a bare host gets `https://`), an API token from `<address>/security/api-tokens`, and a name (suggested from the address, for example `example` for `coolify.example.com`). It checks the address with `GET /api/health` and the token with `GET /api/v1/version`, and reads the team name if the token may. A wrong answer never ends the flow: fix it and press Enter. The new context becomes the active one. Ctrl+C or Esc stops without saving (exit code 130).

Give values as flags to skip their questions. Without a terminal, `--url` and `--token` are required, and the name comes from the address unless you give `--name`:

```sh
printf '%s' "$TOKEN" | coolify context add --url coolify.example.com --token - --name prod
```

`context set-token` checks the new token against the instance before it saves it. `context update` saves its values as given; run `context verify` after it. `context set-default` is another name for `context use`, as in the Go CLI. When you delete the active context, the first one left becomes active.

`--token -` reads the token from stdin. A token passed as `--token VALUE` shows up in shell history and process lists, so prefer stdin. Without a terminal, a missing value is a usage error (exit code 2): the CLI never waits for input that nobody can give. Context output includes the name, URL, and default flag, never the token. Changes to the config are atomic, and a new config file is readable only by you. A remote instance needs HTTPS; plain HTTP works only for loopback addresses, unless you pass `--insecure` to `context add` (or with `COOLIFY_URL`). Then the token goes over the network unencrypted, and the CLI warns you. Run `coolify context current` to see the effective target and its source without connecting. Use `--context` for a single request or `context use` to change the default. `--token` gives the token of one command and keeps the address of the context, as in the Go CLI; the saved token does not change.

In CI and containers, set `COOLIFY_URL` and `COOLIFY_TOKEN` instead of a config file. API commands then use these values and do not read the config file. `--context` still selects a saved context. If only one of the two variables is set, the command fails, except `COOLIFY_URL` with `--token`.

```sh
COOLIFY_URL=https://coolify.example.com COOLIFY_TOKEN=... coolify project list
```

The project list follows `GET /api/v1/projects` in the pinned API schema. See [API schema](#api-schema).

## Applications

```sh
coolify app list --tag web
coolify app deploy UUID --force       # also: start, stop, restart
coolify app logs UUID -n 200 --follow
coolify app update UUID --domains https://shop.example.com --is-gzip-enabled=false
coolify app update UUID --set limits_memory=512m
coolify app rollback images UUID
coolify app delete UUID               # asks first; --yes skips the question
```

`app create` makes an application from a public repository (`public`), a private one (`github`, `gitea`, `deploy-key`), a Dockerfile, or a Docker image:

```sh
coolify app create public --server-uuid SERVER --project-uuid PROJECT --environment-name production \
  --git-repository https://github.com/coollabsio/coolify-examples --git-branch main --build-pack nixpacks
```

`app env` manages environment variables. Values are hidden unless you pass `-s`.

```sh
printf '%s' "$SECRET" | coolify app env create UUID --key API_KEY --value -
coolify app env sync UUID -f .env.production
coolify app env list UUID --all
```

`app storage`, `app tag`, and `app task` manage volumes and files (with backup schedules), tags, and scheduled tasks.

`app update` has flags for the common fields and settings. `--set key=value` and `--json` change any other field that the API accepts.

## Services

```sh
coolify service create ghost --server-uuid S --project-uuid P --environment-name production
coolify service create --docker-compose - --server-uuid S --project-uuid P --environment-name production < compose.yaml
coolify service logs UUID --sub-service-name ghost --follow
coolify service application update UUID APP_UUID --url https://blog.example.com
```

Services have the same `env`, `storage`, `tag`, `task`, and `secret-manager` commands as applications.

## Deploy

```sh
coolify deploy uuid UUID --force
coolify deploy name shop --wait        # exit 1 when the deployment fails
coolify deploy tag production --cancel-previous queued
coolify deploy list                    # running deployments
coolify app deployments logs UUID --follow
```

A deployment command ends when Coolify has queued the deployment. `--wait` (on `deploy uuid`, `name`, `batch`, `tag`, and `app deploy`, `start`, and `restart`) checks each deployment every two seconds until it ends. It exits with 0 when all finished, and with 1 when one failed or was cancelled; the error names the build log command. `--timeout SECONDS` stops the wait with exit code 1, and the deployment goes on.

## Servers

```sh
coolify server list
coolify server get UUID              # --resources lists what runs on it
coolify server add web-1 203.0.113.7 PRIVATE_KEY_UUID --role both --validate
coolify server update UUID --name web-2 --concurrent-builds 4
coolify server validate UUID --install
coolify server domains UUID
coolify server remove UUID           # asks first; --yes skips the question
```

Each server has settings areas with `get` and `update`: `docker-cleanup` (also `run` and `executions`), `image-scanning`, `log-drains` and `sentinel` (update with `--json`), `cloudflare-tunnel`, and `proxy` (also `set-config` and `restart`). `server registry` logs servers in to Docker registries, `server host-key reset` changes the trusted SSH host key, and `server migrate` moves a server to another Coolify instance.

```sh
coolify server docker-cleanup update UUID --frequency daily --delete-unused-volumes
printf '%s' "$PAT" | coolify server registry login UUID --registry ghcr.io -u me --password-stdin
coolify server proxy restart UUID
```

Servers at cloud providers: `server hetzner`, `digitalocean`, `vultr`, and `hostinger` list what you can choose (locations, types, images, keys) and `create` a server. Each needs the UUID of a cloud provider token saved in Coolify. `hostinger create` buys a VPS, so it asks first.

```sh
coolify server hetzner server-types TOKEN_UUID --location fsn1
coolify server hetzner create --cloud-token TOKEN_UUID --location fsn1 --server-type cx22 \
  --image 114690387 --private-key KEY_UUID --validate
```

`coolify destination` manages the Docker networks that resources deploy into (`server destinations` for one server).

`server remove --force` also deletes the resources on the server, and `--delete-from-provider` also deletes the server at Hetzner, Vultr, or DigitalOcean. Without a terminal, `remove` needs `--yes`, so a script never deletes by accident.

Secrets in API answers (tokens, passwords, API and license keys) show as `********` in every format. Pass `-s` (`--show-sensitive`) to see them. Coolify sends them only to tokens with the `read:sensitive` permission.

## Any API endpoint

`coolify api` sends one request to any endpoint of the [Coolify API](https://coolify.io/docs/api/overview), with the token of the current context. It works like `gh api`:

```sh
coolify api /servers
coolify api /projects -F name=shop -f description='Web shop'
coolify api /applications/UUID -X DELETE
coolify api /applications/UUID/envs/bulk -X PATCH --input envs.json
```

The path is the part after `/api/v1`. The method is GET, or POST when there is a body. `-F key=value` adds a body field and keeps `true`, `false`, `null`, and numbers as JSON values; `-f key=value` always sends a string. `--input FILE` (or `-` for stdin) sends a JSON body. The answer prints as it arrives, so it can go to `jq`; at a terminal it prints as indented JSON, and control characters become spaces. Secrets in a JSON answer show as `********` unless you pass `--show-sensitive`; an answer without secrets stays exactly as sent. The path must stay under `/api/v1` of the context's address: a full URL or `..` is a usage error, so the token never goes to another host. A rejected request (400 or 422) names the fields that Coolify did not accept.

## Output

At a terminal, the CLI works like Astro's installer. A small mascot in a box greets you, each question is a step with a label, answered steps stay on the screen, and the end shows a checklist and the next command:

```text
╭────────╮  Coolify
│ ( •_•) │  Hey, let's connect a Coolify instance.
╰────────╯

    url   Where does it live?
          coolify.example.com
          ( •o•) Found it.

  token   Paste an API token · coolify.example.com/security/api-tokens ↗
          › ••••••••3f9a▍
```

The mascot glances around while it checks something, shows `(•_• ;)` under a step that needs fixing, and puts on sunglasses `(⌐■_■)` when it's done. Terminals without UTF-8 get ASCII faces and box lines. Colors use true color where `COLORTERM=truecolor` is set, else 256 colors; `NO_COLOR=1` turns them off.

### Styles

Pick how the CLI looks at a terminal. Run `coolify style` to choose from a list with a live preview, or name one directly:

```sh
coolify style            # pick from a list
coolify style minimal    # set it
coolify style --list     # see all styles
```

| Style | Look |
|---|---|
| `coolify` (default) | Mascot, step labels, and a checklist, like Astro's installer |
| `minimal` | One quiet line per step, like Vercel's CLI |
| `clack` | A connected gutter of steps, like the Svelte and Nuxt installers |
| `retro` | ASCII boot log with `[ OK ]` and `[FAIL]` |
| `cloud` | A version header, `?` prompts, and emoji status lines, like Cloudflare's Wrangler |
| `boxed` | Rounded boxes around the key moments, like the Netlify CLI |
| `emoji` | An emoji on every line, like the Vue CLI |
| `chat` | Speech bubbles: the mascot asks on the left, your answers appear on the right |
| `receipt` | A printed receipt with dotted leaders, a status total, and a thank-you line |
| `tree` | A file tree: each step is a branch, and its answer hangs off it |

The choice is saved in `cli.json` next to the contexts (`~/.config/coolify/cli.json`). It is a separate file because the Go CLI drops unknown fields when it saves `config.json`. For one run, use `--style <name>`; for a shell, set `COOLIFY_STYLE`. Precedence: `--style`, then `COOLIFY_STYLE`, then the saved style. An unknown `COOLIFY_STYLE` is ignored with a warning, so a typo never stops a command. Styles change only the look at a terminal: plain and JSON output stay the same.

When stdout goes to a pipe or a file, or `CI` or `TERM=dumb` is set, or you pass `--quiet`, the output is plain and stable: no mascot, no animation, tab-separated rows with a header line, and one line for a result such as `Context prod added (Coolify 4.0.0, Root Team)`. At a terminal, a table that is wider than the window shortens its longest cells with `…`; plain output is never shortened. `--format json` always prints JSON, one line per value; `--format pretty` prints the same JSON indented.

## Docker

Each release publishes a multi-arch image (`linux/amd64`, `linux/arm64`) to `ghcr.io/shadowarcanist/coolify-cli-v2`. Tags: the exact version on every release, and `latest` on stable releases only. The image has only the static binary, runs as UID 65532, and has a GitHub build provenance attestation.

```sh
docker run --rm -e COOLIFY_URL -e COOLIFY_TOKEN \
  ghcr.io/shadowarcanist/coolify-cli-v2:0.1.0-alpha.4 project list
```

To use saved contexts, mount the config folder at `/home/coolify/.config/coolify`. See [examples](examples/) for Compose, a Dockerfile, and CI.

## HTTPS certificates

The CLI trusts the certificates that your system trusts, so a Coolify behind a private or company certificate authority (CA) works when the CA is installed on the machine:

- macOS and Windows: the system certificate store.
- Linux: the installed CA bundle (for example from the `ca-certificates` package). `SSL_CERT_FILE=/path/to/ca.pem` names another file.
- A Linux without any CA bundle, such as the Docker image, uses the public roots that are built into the CLI. For a private CA in the image, mount the CA file and set `SSL_CERT_FILE`.

There is no option to turn certificate checks off.

## Coolify versions

The CLI supports Coolify v4.5.1 and newer. Some commands came with a later Coolify: the integrations (`integration-token`, `dns`, `secret-manager`) with v4.6, and Gitea apps, image scanning, and `server host-key` with v4.7. On an older Coolify, such a command says which version it needs. [`RELEASING.md`](RELEASING.md) has the rules.

## API schema

[`openapi/coolify.json`](openapi/coolify.json) is a copy of [`openapi.json` from Coolify commit `7b3511c73`](https://github.com/coollabsio/coolify/blob/7b3511c73ff9f62863675c1f0ffd0c0f9a388e23/openapi.json). Tests check the CLI's API models against it. To update it, copy the file from a newer Coolify commit, change the commit link here, and run `cargo test --locked`.

## Docs for people and agents

[`llms.txt`](llms.txt) has the rules for AI agents and a list of the commands; [`llms-full.txt`](llms-full.txt) has every command with its flags. `coolify docs llms` writes them, and a test fails when they don't match the commands; after a change to the commands, run `UPDATE_SNAPSHOTS=1 cargo test docs` and commit the new files. `coolify docs man` and `coolify docs markdown` write man pages and Markdown pages.

## Exit codes and errors

A failed command says what went wrong in plain words on stderr, for example `That token didn't work.`, followed by a `hint:` line when there is a clear next step. `--verbose` adds the raw cause (`cause: …`), such as the TLS or DNS error. With `--format json`, it prints one JSON line instead: `{"error":{"kind":"auth","message":"...","hint":"..."}}`. The `hint` field is present only when there is a hint, and `cause` only with `--verbose`. A problem that doesn't stop the command is `{"warning":{…}}` in the same form, and the exit code stays 0. Argument errors use kind `usage` and exit code 2.

| Code | Kind | Meaning |
|---|---|---|
| 0 | | Success |
| 1 | `api` | Unexpected HTTP status or invalid API response |
| 2 | `usage` | Invalid command or arguments |
| 3 | `config` | Missing or invalid config, or no usable context |
| 4 | `auth` | The API rejected the token (HTTP 401 or 403) |
| 5 | `not_found` | The API has no such resource (HTTP 404) |
| 6 | `network` | No HTTP response (DNS, connection, TLS, or timeout) |
| 130 | `cancelled` | You stopped a prompt with Ctrl-C or Esc |

## Releases

[`RELEASING.md`](RELEASING.md) has the plan for versions, releases, and the supported Coolify versions, and [`CHANGELOG.md`](CHANGELOG.md) has what each release changed.

A signed Git tag `v<Cargo.toml version>` on a commit of `main` starts the release workflow. It refuses a tag without a dated section in `CHANGELOG.md`. It tests and packages the CLI for Linux, macOS, and Windows on x86-64 and ARM64. Linux binaries are static (musl), and Windows binaries need no Visual C++ runtime. Each release includes a CycloneDX SBOM, SHA-256 checksums, and GitHub artifact attestations. The publish job uses the `release` environment, so you can require an approval in the repository settings.

## License

[Apache License 2.0](LICENSE)
