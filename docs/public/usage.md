# Use the CLI

This page shows the CLI by task. `coolify <command> --help` has every flag, and [`llms-full.txt`](../../llms-full.txt) has every command with its flags in one file.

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

A repository can name its context in a `.coolify.json` file. Commands in that folder, and in the folders under it, then use that context instead of the active one:

```json
{ "context": "production" }
```

The file holds only the name; the token stays in your config file. The CLI uses the nearest `.coolify.json` above the current folder. The order is: `--context`, then `COOLIFY_URL` and `COOLIFY_TOKEN`, then `.coolify.json`, then the active context. A file that names a context you don't have, or that isn't valid JSON, is an error: the CLI never falls back to another Coolify. `coolify context current` shows which file chose the context.

## UUIDs and names

Every command that takes the UUID of a resource also takes its name, as `list` shows it: `coolify app logs shop`, `coolify server get web-1`. Only deployments need the UUID. When two resources have the name, the command lists their UUIDs with project and environment, and exits with code 3; give the UUID then.

A UUID in Coolify's current format (24 lowercase letters and digits) goes to the API as it is. Older UUIDs and names can look the same, so for any other value the CLI looks for the name only when Coolify answers 404. A name with a character that a UUID can't have, such as a space, is looked up at once.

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

With Coolify v4.8, a preview of a fork pull request can wait for approval of its commit: `app previews get` shows it as PENDING COMMIT, and `app previews approve APP PR --commit SHA` approves the commit that you reviewed and deploys it. `app destinations deploy APP DESTINATION` deploys to one destination of an application only.

`app update` has flags for the common fields and settings. `--set key=value` and `--json` change any other field that the API accepts.

### Run a command

With Coolify v4.8, `app exec` runs one shell command in the container of an application, and `server exec` on a server:

```sh
coolify app exec shop -- php artisan migrate:status
coolify server exec UUID 'df -h | head -n 3'
```

The command gets no input and stops after 10 seconds (`--timeout` sets fewer). Its output goes to stdout and stderr, and the CLI ends with its exit code, as `docker exec` does; 124 means it timed out. Put the flags of the CLI before the command: the words after it are the command. When an application has more than one container, `--container` (and `--server`) chooses one; the error lists them. The server needs terminal access on in Coolify.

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
coolify deploy ./dist                  # a folder as a static site (Coolify v4.8)
coolify deploy uuid UUID --force
coolify deploy name shop --wait        # exit 1 when the deployment fails
coolify deploy tag production --cancel-previous queued
coolify deploy list                    # running deployments
coolify app deployments logs UUID --follow
```

A deployment command ends when Coolify has queued the deployment. `--wait` (on `deploy uuid`, `name`, `batch`, `tag`, and `app deploy`, `start`, and `restart`) checks each deployment every two seconds until it ends. It exits with 0 when all finished, and with 1 when one failed or was cancelled; the error names the build log command. `--timeout SECONDS` stops the wait with exit code 1, and the deployment goes on.

`deploy FOLDER` packs the folder and deploys it as a static site. It skips `node_modules` and hidden files and folders, except `.well-known`, and refuses symlinks. Put `index.html` at the root of the folder. The first deploy creates the application on the only usable server and in the only project (else give `--server` and `--project`), and writes `.coolify.json` in the current folder. Later deploys from that folder, with the same context, update that application. `--app UUID` deploys to another one, and `--no-link` writes no link file. With `COOLIFY_URL` and `COOLIFY_TOKEN`, the link file names no context, so only deploys with these variables use it, and the other commands in the folder keep their context.

## coolify.json

With Coolify v4.8, a coolify.json file defines the resources of an environment. `config` exports, plans, and applies it:

```sh
coolify config export ENVIRONMENT -o coolify.json
coolify config plan ENVIRONMENT                 # exit 1 when the file has errors
coolify config link create --project shop --environment production
coolify config apply LINK -f coolify.json
coolify config approve REVISION                 # a plan with destructive changes
```

A link connects an environment to the file. An api link applies the files of `config apply`; a git link (`--mode git`) reads the file from its branch on each push. A plan without destructive changes applies at once; one with them waits for `config approve`. `config revisions LINK` lists what the link applied. `config` without a sub-command prints the path of the CLI's config file.

`config export --app APP` exports one application. A template creates resources one time from a coolify.json file in a repository; the file doesn't manage them after that, and nothing deploys:

```sh
coolify config template plan ENVIRONMENT --repository https://github.com/acme/shop \
  --branch main --source-type public --server-uuid SERVER
coolify config template create ENVIRONMENT ...same flags... --commit SHA   # the commit of the plan
```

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

With Coolify v4.8, `metrics` shows what Sentinel records: for a server (`--types cpu,memory,disk,network,load`), an application, or a database. `traffic` shows the requests to an application or a service, from the proxy access log. The table sums up each series; `--format json` gives every point.

```sh
coolify server metrics UUID --minutes 60 --types cpu,memory,disk
coolify app metrics UUID --from 2026-11-20T08:00:00Z --to 2026-11-20T09:00:00Z
coolify app traffic UUID --range 7d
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

## Coolify versions

The CLI supports Coolify v4.5.3 and newer: the three newest minor versions of Coolify v4. When Coolify releases a new minor version, a new CLI release supports it, and the oldest one leaves. Some commands came with a later Coolify: the integrations (`integration-token`, `dns`, `secret-manager`) with v4.6, Gitea apps, image scanning, and `server host-key` with v4.7, and `metrics`, `traffic`, `exec`, `deploy FOLDER`, `config`, `app previews approve`, and `app destinations deploy` with v4.8. On an older Coolify, such a command says which version it needs. [Releasing](../internal/releasing.md#coolify-versions) has the rules.

## AI agents

[`llms.txt`](../../llms.txt) has the rules for AI agents and a list of the commands; [`llms-full.txt`](../../llms-full.txt) has every command with its flags.
