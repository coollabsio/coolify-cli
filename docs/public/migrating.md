# Migrating from the Go CLI (v1) to v2

Coolify CLI v2 is a rewrite in Rust. Most commands keep their names and flags, and v2 reads your existing contexts. This page lists every change in behavior, so you know what to expect and what to change in your scripts.

Items marked **Breaking** can stop a script that works with v1.

## Install and config

- **Update from v1.** From 2.0.0 on, `coolify update` of v1 replaces v1 with v2 where it is installed. The install scripts install v2 too, see [Install and update](install.md). They install to `~/.local/bin` when they can't write to `/usr/local/bin`, where the v1 script installs with sudo. If the v1 binary then still comes first in `PATH`, the script says so: remove it, for example with `sudo rm /usr/local/bin/coolify`.
- **Same config file.** v2 reads and writes `~/.config/coolify/config.json` (`%APPDATA%\coolify\config.json` on Windows), so your contexts work without changes. v2 keeps fields that it doesn't use, and writes `default` only when it is true, like v1.
- **One new file.** v2 saves its output style in `cli.json` next to the config. v1 removes unknown fields when it saves `config.json`, so the style can't go there.
- **A lock file stays.** Changes to the config are made under a lock on `config.json.lock`. The lock file stays after the change; this is on purpose.
- **No update check on every run.** v1 asks api.github.com for a newer version each time it starts. v2 doesn't, so it also works offline without a delay. Run `coolify update --check` to check.

## Global flags

| v1 | v2 | |
| --- | --- | --- |
| `--token TOKEN` | `--token TOKEN` | Same: the token of one command, with the address of the context. v2 also takes it with `COOLIFY_URL` instead of `COOLIFY_TOKEN`. `--token -` reads it from stdin, or asks for it hidden at a terminal. A token as a value shows up in shell history and process lists. |
| `--context NAME` | `--context NAME` | Same, before or behind the command. |
| `--format table\|json\|pretty` | `--format table\|json\|pretty` | Same, in any letter case. Errors stay one JSON line on stderr with `pretty`. A flag given twice is not an error: the last one counts. |
| `--show-sensitive`, `-s` | `--show-sensitive`, `-s` | Same flag. See [Secrets](#secrets). |
| `--debug` | `--verbose`, `-v`, `--debug` | `--debug` is another name for `--verbose`. It adds the raw cause of an error (`cause: …`). |
| | `--quiet`, `-q` | New: plain output, also at a terminal. |
| | `--style NAME` | New: the look at a terminal. See `coolify style`. |

## Output

- **Two kinds of output.** At a terminal, v2 shows rich output: colors, a small mascot, a spinner while it waits, and aligned tables. When the output goes to a pipe or a file, or when `CI` or `TERM=dumb` is set, it is plain text with tab-separated columns. Scripts always get the plain form.
- **Tables changed.** Plain tables are tab-separated, with an upper-case header line. Columns can differ from v1. For example, `server list` has `UUID NAME IP USER PORT REACHABLE USABLE`. If a script reads columns, use `--format json` instead.
- **JSON has all the fields.** In v1, `--format json` printed the fields of v1's own data types. v2 prints the whole answer of the API. The fields of v1 are still there with the same names, so `jq` filters keep working, but there are more fields.
- **Errors go to stderr.** An error is one plain sentence, with a `hint:` line when there is a clear next step. With `--format json`, the error is JSON on stderr: `{"error":{"kind":"auth","message":"…","hint":"…"}}`.

## Exit codes

**Breaking.** v1 exits with 1 for every error. v2 uses an exit code for each kind of error, so scripts can react without reading the message:

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | The API answered with an error, or an answer the CLI can't read |
| 2 | Wrong arguments, or a value that is missing and can't be asked for |
| 3 | Config problem: no context, bad address, bad input file |
| 4 | The token was rejected (401 or 403) |
| 5 | Not found (404) |
| 6 | Network problem: DNS, connection, TLS, timeout |
| 130 | Stopped by the user (Ctrl+C, Esc, or "No" at a question) |

## Security

- **Plain HTTP needs `--insecure`.** **Breaking.** v1 sends the token over plain `http://` to any host. v2 does that only for `localhost` and loopback addresses. For a remote `http://` address, such as a default install on `http://IP:8000`, pass `--insecure` to `context add`, `context update`, or with `COOLIFY_URL`. A context that is already saved with `http://` keeps working.
- **Tokens from stdin.** `--token -` reads the token from stdin. At a terminal, v2 asks for it and hides what you type.
- **HTTPS certificates** come from the system's certificate store, as in v1, so a private CA that the machine trusts works. A Linux without a CA bundle uses built-in public roots.
- **Redirects are not followed**, so the token never goes to another host. If your instance redirects `http://` to `https://`, save the `https://` address.

## Secrets

- v2 hides tokens, passwords, and API or license keys as `********` in every format, like v1. `-s` shows them. Coolify sends them only to tokens with the `read:sensitive` permission.
- **Server IP, user, and port are shown.** v1 masked them; v2 doesn't, because they identify a server. They aren't secrets that give access.

## Deleting

v2 asks before every delete and every change that can't be undone. Without a terminal it needs `--yes` (`-y`), so a script can't delete by accident. Three commands that are easy to undo don't ask: `tag remove` on a resource (it only takes the tag off), `server host-key reset`, and `mcp disable`. Where v1 asked too (for example `app delete`), its `-f` and `--force` still work. **Breaking:** where v1 deleted without asking (for example `server remove` and `destination delete`), scripts must add `--yes`:

```sh
coolify server remove UUID --yes
```

## Contexts

| v1 | v2 |
| --- | --- |
| `context add NAME URL TOKEN` | **Breaking:** `context add --name NAME --url URL --token -` (the token from stdin). Without `--name`, the name comes from the address. At a terminal, `context add` asks for each value and checks the address and the token first. The new context always becomes the active one, so `--default` (`-d`) is gone. A name that exists is an error, so `--force` (`-f`) is gone too: use `context update` or `context delete` first. |
| `context set-token NAME TOKEN` | **Breaking:** `context set-token NAME --token -`, or no `--token` at a terminal to type it hidden. v2 checks the new token before it saves it. |
| `context delete NAME` | **Breaking:** it asks first, because the saved token is deleted too. Without a terminal it needs `--yes`. |
| `context update NAME --name --url --token` | Same flags. `--token -` reads stdin. Short flags (`-n`, `-u`, `-t`) are not available. **Breaking:** `--url` with a new host needs `--token` too; v1 kept the old token and sent it to the new host. |
| `context use`, `set-default` | Same. Without a name at a terminal, `use` lets you pick from a list. |
| `context get`, `list`, `verify`, `version` | Same. |

A new context address without a scheme gets `https://`, and a trailing slash is removed.

New: a `.coolify.json` file (`{"context": "production"}`) in a folder or above it chooses the context of the commands in it, after `--context` and `COOLIFY_URL` with `COOLIFY_TOKEN`, and before the active context. A file that names a context you don't have is an error. `context current` shows the file. Asked for in coollabsio/coolify-cli#58.

## Servers

- `server list`, `get`, `add`, `update`, `remove`, `validate`, and `domains` keep their names and arguments.
- `server remove` asks first; see [Deleting](#deleting).
- `server add` prints `Added server NAME.` and then the new UUID on its own line. With `--format json`, it prints the API answer (`{"uuid":"…"}`).
- `server update` drops `--is-terminal-enabled`: the API doesn't accept that field. It adds `--wildcard-domain` and `--timezone`. It also adds `--public-ipv4` and `--public-ipv6`. `server remove` adds `--keep-resources-on-server` (with `--force`) and `--remove-ssh-key`.
- `server docker-cleanup`, `log-drains`, `sentinel`, `cloudflare-tunnel`, and `proxy` keep their sub-commands and flags. Set a flag to false with `=`, as in v1: `--force=false`. `--proxy-type` accepts any case (`TRAEFIK` or `traefik`), and adds `nginx`. `server docker-cleanup run` deletes unused volumes and networks only with its flags; v1 left them out of the request, and Coolify then used the server's saved settings. **Breaking:** `server docker-cleanup run --delete-unused-volumes` asks first, because unused volumes include the volumes of stopped resources; without a terminal it needs `--yes`. New: `server docker-cleanup executions --page` and `--per-page`, for Coolify v4.8, which sends the cleanups in pages of 20.
- `server log-drains update --json` and `server sentinel update --json` also accept `-` to read the JSON from stdin, so keys in it stay out of shell history. `server proxy set-config --configuration-file -` reads stdin too.
- `server proxy update` adds `--error-page` and `--certificate-resolver`.
- `server registry logout` asks first, like v1. `-f` and `--force` still skip the question; `--yes` (`-y`) does the same.
- `server registry login` asks for the password, hidden, at a terminal. Elsewhere it needs `--password-stdin`, as in v1.
- New: `server image-scanning`, `server host-key reset`, `server migrate` (move a server to another instance), and `server transfer status` / `complete`.
- `server metrics`, `app metrics`, `database metrics`, `app traffic`, and `service traffic` keep their flags: `--minutes`, `--from`, `--to`, `--types`, and `--range`. They need Coolify v4.8. `--format json` prints the answer of Coolify, as in v1. The metrics table has the columns `SERIES`, `UNIT`, `POINTS`, `LATEST`, `AVERAGE`, and `MAX` (v1: series, points, latest, avg, max, unit). `traffic` prints one table of the top paths and the top values of each dimension, with the columns `GROUP`, `VALUE`, `REQUESTS`, and `BYTES OUT`; at a terminal the totals (requests, visitors, errors, latency, status codes) show above it. v1 printed a table of the totals and one table for each dimension. When traffic analytics is off, v1 printed a line on stdout; v2 says so only at a terminal.

## Projects

- `project` (also `projects`) keeps `list`, `get`, `create`, `update`, `delete`, `environments` (also `environment`, `env`) with `list`, `get`, and `create`, and `update-environment`, with the same arguments and flags.
- `project delete` asks first, like v1; `-f` and `--force` skip the question.
- New: `project environments update` and `delete`. An environment name with spaces works in the path.

## Teams, keys, tokens, and storages

- `resource list`, `teams` (`list`, `get`, `current`, `members list`, `update`), `private-key` (`list`, `get`, `add`, `update`, `remove`), `cloud-token` (`list`, `get`, `create`, `update`, `delete`, `validate`), `s3` (`list`, `get`, `create`, `update`, `delete`, `validate`), and `cloud-init` (`list`, `get`, `create`, `update`, `delete`) keep their names, arguments, and flags.
- `cloud-init create` and `update`: `--script -` reads the script from stdin, as `-` does for other values; v1 saved the text `-`. `cloud-init list` leaves the scripts out; `get` and `--format json` show them.
- `s3 validate` fails (exit 1) when Coolify's check fails; Coolify answers 200 for a failed check, which v1 reported as success. `teams get` no longer shows a server limit, which Coolify doesn't send, and `server get` shows the proxy type.
- **Breaking:** `private-key remove`, `cloud-token delete`, `s3 delete`, and `cloud-init delete` now ask first; v1 didn't. Without a terminal they need `--yes` (`-f` and `--force` work too).
- Secrets no longer need to be arguments: `private-key add NAME -` reads the key from stdin, `cloud-token create --provider-token -` and `s3 create --secret -` read stdin, and at a terminal `cloud-token create` asks for the token, hidden.
- `private-key list` and `get` hide the private key unless `-s` is set.
- `cloud-token validate` exits with code 4 when the provider rejects the token.
- `integration-token` keeps `create` (`--provider`, `--name`, `--provider-token-stdin`, `--metadata`) and adds `list`, `get`, `update`, `delete` (asks first), and `sync-zones`.
- `s3` adds `--type` (s3, sftp, ftps, webdav), `--use-path-style-endpoint`, `--skip-tls-verification`, and `--private-key-uuid`. `teams update` adds `--scan-images-on-new-servers`.

## Git apps and tags

- `github` (also `gh`, `github-app`, `github-apps`) keeps `list`, `get`, `create`, `update`, `delete`, `repos`, and `branches`; `gitlab` (also `gl`) keeps `list`, `get`, `create`, `update`, and `delete`. The flags are the same, and an app can be named by its ID or its UUID. `github create` also needs `--webhook-secret`, which Coolify requires.
- `--client-secret`, `--webhook-secret`, and `--webhook-token` take `-` to read the secret from stdin (one of them per command).
- `github delete` and `gitlab delete` ask first, like v1; `-f` and `--force` skip the question.
- New: `gitea list`.
- `tag` (also `tags`) keeps `list`, `create`, `update`, and `delete`. **Breaking:** `tag delete` now asks first; v1 didn't, so scripts must add `--yes`.

## Shared variables

- `shared-env` (also `shared-envs`, `sharedenv`) keeps the `team`, `project`, `environment`, and `server` scopes, each with `list`, `create`, `update`, and `delete`, and the same flags (`--key`, `--value`, `--comment`, `--literal`, `--multiline`, `--shown-once`).
- Values show as `********` unless `-s` is set, and `--value -` reads the value from stdin.
- **Breaking:** `delete` now asks first; v1 didn't, so scripts must add `--yes`.

## Notifications, settings, and more

- `notification` (also `notifications`) keeps `get CHANNEL` and `update CHANNEL --json`, and adds the `ntfy` channel (Coolify v4.8); `settings email get` and `update --json`, `audit list` (with `--per-page`, `--page`, `--search`, `--action`, `--source`), and `mcp enable` and `disable` stay too.
- `--json -` reads the JSON from stdin. Webhook URLs, tokens, and keys in the settings show as `********` unless `-s` is set.
- New: `vulnerabilities list` and `vulnerabilities show app|service|database UUID`, and `dns` (`zones`, `get`, `create`, `replace`, `release`) for Cloudflare records of domains. `dns release` deletes the Cloudflare record only with `--delete-record`, and a record that exists already (409) shows the `--record-id` and `--current` that `dns replace` needs.

## Applications

- `app` (also `apps`, `application`, `applications`) keeps `list`, `get`, `update`, `delete`, `start` (also `deploy`), `stop`, `restart`, `logs`, `move`, `clone`, `rollback images` / `run`, and `destinations list` / `add` / `remove`, with the same arguments and flags.
- `app update` keeps v1's flags (`--name`, `--domains`, `--compose-domain`, `--git-branch`, the build and settings flags, and the others). Set a flag to false with `=`: `--is-gzip-enabled=false`. New: `--git-commit-sha` (a SHA, or `HEAD` to build the newest commit of the branch again), `--dockerfile-location`, and `--is-preserve-repository-enabled`; the `app create` commands for Git repositories take the last two too. `--set key=value` and `--json` change any other field of the API.
- `app delete` asks first, like v1; `-f` and `--force` still skip the question. New: `--keep-volumes`, `--keep-configurations`, `--keep-networks`, `--no-docker-cleanup`, and `--delete-backups`.
- `app start` prints `Deploying application UUID.` and `app restart` prints `Restarting application UUID.`, each followed by the deployment UUID on its own line.
- `app logs` keeps `-n`, `-f`, `--show-timestamps`, and `--service`; `-n all` returns all lines. With `--follow`, v2 prints only the new lines; v1 printed the whole window again when it moved. Escape sequences (colors, cursor moves) and other control characters in log lines are not printed, at a terminal and on a pipe; `--format json` has the log as it is. `--follow` tries again after a failed poll, as in v1, but stops with an error when the token is rejected or the application is gone; v1 then polled forever without output.
- `app destinations remove` asks first. **Breaking:** without a terminal it needs `--yes`.
- New: `app migrate` (move to another destination or server), and `app stop --no-docker-cleanup`. Coolify has the migrate endpoints only in development mode for now; on other instances `migrate` says so.
- `--set key=value` sends a number only for a field that is a number in the API; `--set limits_cpus=2` sends the text `2`, which Coolify needs. `app create dockerfile --ports-exposes` now takes effect: Coolify overwrote the ports with 80, so v2 sets them again after the create.
- `app create public`, `github`, `deploy-key`, `dockerfile`, and `dockerimage` keep their flags (`--server-uuid`, `--project-uuid`, `--environment-name` or `--environment-uuid`, `--git-repository`, `--git-branch`, `--build-pack`, `--tag`, `--tags`, and the build and settings flags). They print `Created the application.` and then the new UUID on its own line.
- `app create`: `--ports-exposes` is optional (Docker Compose apps don't need it), `--build-pack` adds `railpack`, `--dockerfile -` reads the Dockerfile from stdin, and `--set` and `--json` reach every other field. New: `app create gitea`.
- `app env` (also `envs`, `environment`) keeps `list` (`--preview`, `--all`), `get`, `create`, `update`, `delete`, and `sync`, with the same flags. Values show as `********` in every format, like v1; `-s` shows them. `env update` with the UUID of a preview variable changes that variable; v1 changed the normal variable with the same key. **Breaking:** for services and databases, `--preview`, `--build-time`, and `--runtime` are a usage error; Coolify ignored them there without a word.
- `app env create` and `update` accept `--value -` to read the value from stdin, so it stays out of shell history. New: `--is-shown-once`.
- `app env update` drops `--key`. **Breaking:** the API finds the variable by its key, so v1's rename didn't change the variable you named. To rename, delete the variable and create it again.
- `app env delete` takes the key or the UUID, and asks first; `-f` and `--force` skip the question.
- `env sync` refuses a line whose key isn't a variable name (letters, digits, `_`, and `.`; no digit first), with the line number, before it sends anything. v1 sent such a line, and Coolify refused the whole file.
- An application can have two variables with one key: the normal one, and the copy for preview deployments that Coolify makes of each new variable. **Breaking:** in `app env get`, `update`, and `delete`, a key means the normal variable; `--preview` (new for `get` and `delete`) means the preview one. v1 and earlier v2 builds took the first variable with the key, so after a delete the same command acted on the preview copy without a word. A UUID still means exactly that variable.
- `app env sync` keeps `-f FILE` and its flags; `-f -` reads the file from stdin, and `export KEY=value` lines work. It prints one summary line. A quoted value can have a comment after its closing quote (`A="x" # note`); v1 then took the next lines into the value. A key that is in the file twice is sent once, with its last value.
- `app storage` (also `storages`) keeps `list`, `create`, `update`, `delete`, `set-backup`, `delete-backup`, and `run-backup`, with the same flags; `app run-storage-backup` stays too. `storage update` drops the old `--id`; use `--uuid`. `--content -` reads the file content from stdin. `set-backup` adds `--s3-storage-uuids` and `--missing-backup-notification-days`. New: `get-backup` shows the backup schedule of a volume (Coolify v4.8), in `app`, `database`, and `service storage`.
- **Breaking:** `storage create` and `storage update` (for apps, services, and databases) drop `--host-path`. Coolify refuses the field ("host_path: This field is not allowed."), so it never worked in v1.
- `app storage delete` and `delete-backup` ask first. **Breaking:** v1 didn't ask, so scripts must add `--yes`.
- `env create`, `task create`, and `project environments create` print the UUID of the new item on a second line, as the other `create` commands do. `service application get` and `service database get` show named fields, not every raw field.
- `app tag` (also `tags`) keeps `list`, `add`, and `remove`. `add` takes more than one name. `remove` takes the tag's name too, not only its UUID.
- `app task` (also `tasks`, `scheduled-task`, `scheduled-tasks`) keeps `list`, `create`, `update`, `delete`, `executions`, and `execute` (also `execute-task`). `create` and `update` add `--use-shell`.
- `app task delete` asks first. **Breaking:** v1 didn't ask, so scripts must add `--yes`.
- `app previews` (also `preview`) keeps `list`, `get`, `create`, `update`, `delete`, and `logs`, with the same flags. `delete` asks first, like v1; `-f` and `--force` skip the question. `logs -n` takes a number, `all`, or `-1`.
- `app secret-manager` (also `secret-managers`) keeps `set` with `--integration-token` and `--settings`. New: `get`, `unset` (asks first), `keys`, `reference`, and `import`.
- `app create dockerfile` and `dockerimage` drop `--dockerfile-target-build` and the build-command flags: the API doesn't take them for these kinds.
- `app create dockerfile` and `app update --dockerfile` send the Dockerfile base64-encoded, as Coolify requires. v1 sent the text, which Coolify refused with "The dockerfile should be base64 encoded."

## Services

- `service` (also `services`, `svc`) keeps `list`, `get`, `create`, `delete`, `start`, `stop`, `restart`, `logs`, `move`, `clone`, `run-storage-backup`, `env`, `storage`, `tag`, `task`, `application`, and `database`, with the same arguments and flags. The shared commands (`env`, `storage`, `tag`, `task`) work as described for applications.
- `service create` fixes two v1 bugs: v1 sent `--environment-uuid` and `--docker-compose` under names the API ignores. v2 sends them as `environment_uuid` and `docker_compose_raw` (base64), so they now take effect. The type is optional with `--docker-compose`, and `--docker-compose -` reads the file from stdin. New: `--url SERVICE=URLS` and `--connect-to-docker-network`.
- **Breaking:** `service create --list-types` is gone. v1 had a fixed list that went out of date; the types are at https://coolify.io/docs/services/all, and the API names a wrong type.
- `service delete` asks first, like v1; `-f` and `--force` skip the question. It keeps `--delete-configurations`, `--delete-volumes`, `--docker-cleanup`, and `--delete-connected-networks` (set them to false with `=false`), and adds `--delete-backups`. `service delete` and `database delete` also take the flags of `app delete`: `--keep-volumes`, `--keep-configurations`, `--keep-networks`, and `--no-docker-cleanup`.
- `service logs` keeps `--sub-service-name`, `-n`, and `--show-timestamps`, and adds `--follow`.
- `service application` and `service database` (also `app`, `db`) keep `list`, `get`, `update`, `logs`, `start`, `restart`, and `stop`. `application update` adds `--force-https-enabled`, `--redirect`, and `--max-restart-count`.
- New: `service update`, `service migrate`, `service stop --no-docker-cleanup`, `service restart --latest`, and `service secret-manager`. With Coolify v4.8, `service start` and `restart` print the ID of their activity on stderr, and `service activity SERVICE ID` shows its status and output; `--wait` waits until it ends, and a failed activity exits with 1.

## Databases

- `database` (also `databases`, `db`) keeps `list`, `get`, `create TYPE`, `update`, `delete`, `start`, `stop`, `restart`, `logs`, `move`, `clone`, `run-storage-backup`, `env`, `storage`, and `tag`, with the same arguments and flags.
- `database get` hides passwords and connection URLs (`internal_db_url`, `external_db_url`) unless `-s` is set.
- `database create` checks before it sends anything that each engine flag fits the type: `--mysql-user` with `postgresql` is an error, and so is a public SQLite database. Without password flags, Coolify generates the passwords; prefer that to a password in an argument. New: `--postgres-conf`, `--redis-conf`, and the other `--*-conf FILE` flags (`-` reads stdin), and the limits and engine fields of the API. New: the `influxdb` engine and its `--influxdb-*` flags (Coolify v4.8).
- `database create mongodb` keeps `--mongo-database` and `--mongo-root-password`. **Breaking:** `database create --is-public` needs `--public-port`; without a port, Coolify saved the database as private without an error.
- `database update` adds the engine fields, health checks, limits, `--is-log-drain-enabled`, and `--set` and `--json`.
- `database delete` asks first, like v1; `-f` and `--force` skip the question. It keeps `--delete-configurations`, `--delete-volumes`, `--docker-cleanup`, and `--delete-connected-networks`, and adds `--delete-backups`.
- `database backup` (also `backups`) keeps `list`, `create`, `update`, `delete`, `executions`, `delete-execution`, and `trigger`, with the same flags. `delete` and `delete-execution` ask first, like v1; `-f` and `--force` skip the question. New: `--s3-storage-uuids`, `--backup-now`, `--missing-backup-notification-days`, and `--timeout` on `update`.
- `database import` and `service database import` keep `upload`, `start` (with `--file`, `--upload-id`, `--s3-storage-uuid` and `--s3-path`, or `--server-path`), and `status`, with `--wait` and `--poll-interval` (`5` or `5s`). **Breaking:** `start --replace-existing` asks first, because it drops objects; without a terminal it needs `--yes`. An upload stops with an error if the file changes during it.
- `database logs` adds `--follow`. New: `database migrate`, `database stop --no-docker-cleanup`, and `database secret-manager`.

## Deploy

- `deploy uuid`, `name`, `batch`, `list`, `get`, and `cancel` keep their arguments and `--force`, `--pull-request-id`, and `--docker-tag`. They print the new deployment UUIDs, one per line. New: `--wait` waits until the deployments end and exits with 1 when one fails, also on `app deploy`, `start`, and `restart`; `--timeout` caps the wait.
- `deploy uuid` takes more than one UUID, comma-separated, and `deploy batch` sends one request for all names. `deploy name` stops when two resources have the same name; deploy those by UUID.
- New: `deploy tag` (every resource with a tag), `--cancel-previous none|queued|building`, and `--pr` for `--pull-request-id`.
- `deploy cancel` asks first, like v1; `-f` and `--force` skip the question.
- `deploy FOLDER` uploads a folder as a static site and needs Coolify v4.8. It keeps `--app`, `--no-link`, `--server`, `--project`, `--environment`, `--name`, `--domain`, and `--spa`, and the link file `.coolify.json`. It skips `node_modules` and hidden files and folders except `.well-known`, and refuses symlinks, as v1 does. New: `--wait`, the aliases `--server-uuid`, `--project-uuid`, `--environment-name`, and `--domains`, and instances that keep uploads in S3 (v1 stopped with an error there). The link file can be read only by its owner. The default output is the deployment UUID on its own line; `--format json` prints the same fields as in v1. With `COOLIFY_URL` and `COOLIFY_TOKEN`, the link file names no context; v1 has no such variables.
- **Breaking:** `coolify deploy` without a folder or a sub-command is a usage error. v1 deployed the current folder, so a command in the wrong folder could publish its files. Give the folder: `coolify deploy .`.
- `deploy tag` lowercases the tag (Coolify saves tags in lowercase) and reads the deployments from the answer; v1 and earlier v2 builds printed none. **Breaking:** `deploy tag` refuses `--pull-request-id` and `--docker-tag` (Coolify refuses them for a tag), and `--pull-request-id 0` is a usage error (Coolify would deploy production). An entry that isn't a deployment (a service, or a preview that doesn't exist) and a UUID that Coolify skipped show as messages on stderr.
- `app deployments logs --format json` prints `{"logs": …}`, the same shape as `app logs`, and `-n all` works as in the other log commands. `storage update` takes the storage as an argument (`storage update APP STORAGE`), as the other storage commands do; `--uuid` still works.
- `app deployments list` adds `--take` and `--skip`. `app deployments logs` keeps `-n`, `-f`, and `--debuglogs`; with `--follow` it prints only new lines. **Breaking:** `--follow` ends when the deployment is finished, failed, or cancelled; v1 kept polling until Ctrl-C. It also stops with an error when the token is rejected or the deployment is gone.

## coolify.json

- `config` without a sub-command prints the path of the config file, as in v1.
- `config export`, `plan`, `link create`, `get`, `update`, and `delete`, `revisions`, `apply`, `suspend`, `resume`, `approve`, `release`, and `retry` keep their arguments and flags. They need Coolify v4.8. New: `--source-type gitlab_app`, and `--delete-data` also takes a comma-separated list.
- New: `config export --app APP` exports one application, and `config template plan` and `create` create resources one time from a coolify.json file in a repository.
- `config link delete` and `config approve --delete-data` take `--yes` (`-f` and `--force` still work). Without a terminal they need it; v1 read the answer from stdin.
- Links and revisions show as a list of fields; `--format json` prints the answer of Coolify. The plan of a revision shows only at a terminal. A plan prints its changes on stdout, and its warnings and missing values on stderr. The errors of a plan, and the reason of a failed revision, are the error of the command (exit code 1); v1 printed them on stdout. `config export -o FILE` prints nothing on stdout without a terminal; v1 printed `Exported to FILE.`

## Cloud providers

- `server hetzner`, `digitalocean` (also `do`), `vultr`, and `hostinger` keep their list commands, `create`, and the `create` flags (`--cloud-token`, `--private-key`, `--name`, `--cloud-init`, `--validate`, and the provider flags).
- `create` prints `Created a server at PROVIDER.` and then the new UUID on its own line.
- The DigitalOcean and Vultr tables take their columns from the data, because the API doesn't describe those lists.
- `server hostinger create` buys a VPS, so it asks first, like v1. `-f` and `--force` still skip the question. **Breaking:** v1 also read `yes` from stdin; v2 doesn't, so without a terminal it needs `-f` or `--yes`.
- `server hostinger catalog` shows prices in the currency (`USD 13.99`), not in cents. **Breaking:** with `--format json`, it prints the API answer (catalog items with their `prices`), not v1's rows with one billing option each.

## Destinations

- `destination` (also `destinations`) keeps `list` (with `--server`), `get`, `create`, `update`, and `delete` (also `remove`), with the same flags. `server destinations list` and `create` stay too.
- `destination delete` asks first; see [Deleting](#deleting).

## New in v2

- `coolify api PATH` sends a request to any endpoint of the API, like `gh api`. It works for everything that doesn't have its own command yet.
- A name works in place of a UUID, as `list` shows it: `coolify app logs shop`. v1 needed the UUID everywhere except `deploy name`. When two resources have the name, the command lists their UUIDs and exits with code 3.
- New commands for Coolify v4.8: `app exec` and `server exec` run one shell command in a container or on a server, and end with its exit code. `app previews approve --commit SHA` approves the reviewed commit of a fork pull request, and `app destinations deploy` deploys to one destination only. `app previews get` shows the approval fields.
- `coolify style` chooses the look at a terminal.
- `coolify completion SHELL` prints a completion script for bash, zsh, fish, elvish, or PowerShell.
- `coolify update` (also `upgrade`) installs the latest release, as in v1. It installs a release only when its SHA-256 matches the release's `checksums.txt`, and only after the new binary runs and reports the expected version; v1 checked neither. New: `coolify update VERSION` installs that version (also an older one), `--check` only says if a newer release is available, and `COOLIFY_DOWNLOAD_URL` sets a mirror, as for the install scripts; it must be an `https://` address (plain `http://` only for localhost). Without a stable release, it uses the newest pre-release. It needs `tar`, which Linux, macOS, and Windows 10 and later have. When cosign is installed, it also checks the keyless signature of the release; `--require-signature` stops when that check can't be done.
- `coolify docs` (hidden, as in v1) writes man pages (`docs man`), Markdown pages (`docs markdown`), or `llms.txt` and `llms-full.txt` (`docs llms`). The output paths and their defaults are the same as in v1. The file names are the same as in v1 (`coolify-app-create.1`, `coolify_app_create.md`), but v2 makes the pages with its own generator, so their layout is different. `llms-full.txt` lists every command with its usage and flags, without the global and connection flags that the head of `llms.txt` describes once. The repository has current copies of both llms files.

## Coolify versions

Some commands need a newer Coolify than v4.5.3: `metrics`, `traffic`, `exec`, `deploy FOLDER`, `config`, `app previews approve`, `app destinations deploy`, `database create influxdb`, `notification get ntfy` and `update ntfy`, `storage get-backup`, and `service activity` need v4.8. On an older Coolify, such a command says which version it needs.

## Not in v2

v2 doesn't have v1's commands for Coolify v5:

- `init` (with `init upgrade`) set up Coolify v5 servers and their WireGuard network over SSH. It was an alpha.
- `firewall` was an unregistered test command.
