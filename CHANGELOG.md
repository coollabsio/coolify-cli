## 2.0.0-beta.1 (2026-12-02)

NOTES:

* Supports Coolify v4.5.3 and newer, the oldest version that the live tests run on. v4.5.1 and
  v4.5.2 have another API for applications, databases, and token abilities, and security bugs
  that v4.5.3 fixed. `context add` and `context verify` warn on them.
* The repository moved to `ShadowsWorkshop/coolify-cli-v2`, and new images go to
  `ghcr.io/shadowsworkshop/coolify-cli-v2`. The install scripts and `coolify update` download
  from the new name and accept a signature of the old name too, so older releases still
  install. The images of 0.1.0-alpha.4 and older stay at
  `ghcr.io/shadowarcanist/coolify-cli-v2`.

FEATURES:

* `--debug` is another name for `--verbose`, as in v1: it shows the raw cause of an error.
* A name works in place of a UUID: `coolify app logs shop`, `coolify server get web-1`. This
  works for every resource that has a name, but not for deployments. A UUID in Coolify's
  current format goes to the API as it is. For any other value, the CLI looks for the name
  when Coolify answers 404, or at once when the value has a character that a UUID can't
  have, such as a space. When two resources have the name, the command lists their UUIDs
  with project and environment, and exits with code 3.
* `coolify update` of a build for a coming Coolify version, such as `2.1.0-v5.20261202.1`,
  installs the newest build for that Coolify version, not the newest release for the current
  Coolify. A release for the current Coolify never updates to such a build. `coolify update
  VERSION` still installs any version. The install scripts never pick such a build unless you
  name its version.

BUG FIXES:

* `coolify update` and `update --check` send `GH_TOKEN` or `GITHUB_TOKEN`, when set, to the
  GitHub API, as `gh` does. Without a token, GitHub allows few requests from one address, and
  in CI the command failed with `Couldn't download`. When the limit is used up, the error now
  says so.
* An unknown subcommand gets a subcommand with the same meaning, not only one with nearly the
  same spelling: `context remove` suggests `delete`, `app ls` suggests `list`, and
  `project show` suggests `get`.

## 0.1.0-alpha.5 (2026-12-02)

NOTES:

* Supports Coolify v4.5.1 and newer, as before. The live tests run on v4.5.3, v4.6.0, and
  v4.7.10.

FEATURES:

* `--token` is back, as in v1: the API token of one command. It replaces the token of the
  context or of `COOLIFY_TOKEN`, and the address stays. `--token -` reads the first line of
  stdin, so `--value -` of the same command still gets the rest; at a terminal it asks for
  the token, hidden. The saved token does not change.
* `--wait` on `deploy uuid`, `name`, `batch`, and `tag`, and on `app deploy`, `start`, and
  `restart`: the command ends with the deployments. It exits with 1 when one fails or is
  cancelled, and the error names its build log command. `--timeout SECONDS` stops the wait
  with exit code 1; the deployment goes on.
* `llms-full.txt` lists `--context`, `--insecure`, and `--token` once, in the section of
  `coolify`, with the global flags. The Coolify docs make their global options page from it.
* `--tail` is another name for `--lines` on the logs commands, as in `docker logs`.
* `app create dockerimage` and `app update` take both names of the image flags:
  `--docker-registry-image-name` or `--docker-image`, and `--docker-registry-image-tag` or
  `--docker-tag`.
* `context add` without a terminal takes the name from the address, as at a terminal, when
  `--name` is not given.

BUG FIXES:

* A mistyped flag gets the nearest flag of its command (`--yse`: `--yes`). clap's tip to pass
  it as a value after `--` is gone.
* A 404 of a command that takes a UUID says where to find it, for example
  `Find the UUID with: coolify app list`. A name, a part of a UUID, or a deleted resource
  all end there.
* `app logs` of an application that isn't running points at its last build log.
  `deploy get` of a failed deployment names the real application in its build log command,
  not `<application-uuid>`.
* Every argument and flag has a help text. 204 of them had none, such as `--key` of
  `app env create` and `<STORAGE>` of `app storage delete`, so `--help`, `llms-full.txt`,
  and the command reference of the Coolify docs showed an empty line.
* Help pages no longer list the ten styles under `--style`; `coolify style --list` shows them.
* `storage list` no longer crashes when an item of Coolify's answer isn't an object. It says
  that it can't read the answer, as for other answers of the wrong shape.

## 0.1.0-alpha.4 (2026-12-02)

NOTES:

* The logs commands, `--follow` of a deployment, and `database import` print log text without
  escape sequences and other control characters on a pipe too, not only at a terminal, so
  `coolify app logs … | grep error` can't send them to the terminal. A color escape is
  removed as a whole and leaves no `[31m` behind. `--format json` has the log as it is.
* `env sync` says how many keys of the file were there before and how many are new:
  `Synced 3 variables: 2 existing, 1 added.` The JSON has `existing` and `added`, and
  `changed` with the same number as `existing` for scripts that read it. No count compares
  values.

FEATURES:

* `context current` shows which Coolify a command will use and why: `--context`, the
  `COOLIFY_URL` and `COOLIFY_TOKEN` variables, or the active context. It sends no request and
  never shows the token.
* `coolify login` is a short name for `context add`. The help of `context add` says where a
  token comes from in Coolify.
* With `--format json`, an argument error is one JSON line on stderr too, with the kind
  `usage` and exit code 2.

BUG FIXES:

* `env sync` refuses a key of the file that is there more than once in Coolify, and sends
  nothing. Before, the bulk request went out and changed one of them.
* `env get`, `env update`, and `env delete`: a key that is there more than once is not
  guessed. Coolify v4.5 and v4.6 can add a variable twice when two clients add it at the same
  moment (v4.7.10 refuses the second one). The command names the UUID of each one and changes
  nothing; `env delete` with a UUID removes the one that is not wanted.
* `deploy name` with a name that more than one resource has gives the UUID of each one.
  `deploy get` of a failed deployment gives the command that shows its build log.
* `database backup list` says when a database has no scheduled backups. `database import
  start` gives the command to follow the import, and a failed import says when Coolify sent no
  output about the cause.
* `context update --url`: a new host needs its own token (`--token`). Before, the token of the
  old address stayed, and the next command sent it to the new host without a check. The same
  host with another scheme, path, or letter case keeps its token.
* `context set-token`: the token is not saved when another command changed the address of the
  context while the token was checked. The token was checked for the old address, and it
  would be sent to the new one.
* An error no longer ends with exit code 101 when nothing reads stderr.

## 0.1.0-alpha.3 (2026-12-01)

NOTES:

* Supports Coolify v4.5.1 and newer. The live tests run on v4.5.3, v4.6.0, and v4.7.10 on
  each push, and on the newest Coolify release each night.

FEATURES:

* A command that the Coolify of the user is too old for says which version it needs, for
  example: `coolify gitea list` needs Coolify v4.7.0 or newer. The integrations
  (`integration-token`, `dns`, `secret-manager`) need v4.6; Gitea apps, image scanning
  (`vulnerabilities`, `server image-scanning`), and `server host-key` need v4.7.
* `context add` and `context verify` warn when a Coolify is older than v4.5.1.

BUG FIXES:

* `env sync`: a quoted value of more than one line lost the spaces at the end of its first
  line.
* `teams update`, `s3`, and scheduled tasks: a flag that an older Coolify refuses now says
  which Coolify version it needs.

## 0.1.0-alpha.2 (2026-12-01)

The first release with every command. It is a test release: see [Releasing](docs/internal/releasing.md).

This version was tagged but never published: GitHub had no free runner for the macOS ARM
package, twice. Version 0.1.0-alpha.3 has everything of it.

NOTES:

* Tested with Coolify v4.7.10. Support for Coolify v4.5 and v4.6 is in work.
* The token needs the `root` ability for every command, or the abilities of the commands that
  you use (`read`, `write`, `deploy`, `read:sensitive`).
* Releases are signed from this one on (Sigstore keyless signing of `checksums.txt`). The
  install scripts and `coolify update` check the signature when `cosign` is installed.

BREAKING CHANGES (from the Go CLI, v1):

* Every change of behavior from v1 is in [the migration guide](docs/public/migrating.md), with a **Breaking** mark
  where a script must change.

FEATURES:

* **Contexts:** `context add`, `list`, `get`, `use`, `update`, `set-token`, `delete`, `verify`,
  and `version`; a connect wizard at a terminal; `COOLIFY_URL` and `COOLIFY_TOKEN`
* **Projects:** `project` and its `environments`
* **Applications:** `app` with `create` (public, GitHub App, Gitea, deploy key, Dockerfile,
  Docker image), `update`, `env`, `storage`, `task`, `tag`, `previews`, `deployments`,
  `secret-manager`, `rollback`, `destinations`, `move`, `clone`, and logs
* **Deployments:** `deploy uuid`, `name`, `batch`, `tag`, `list`, `get`, and `cancel`, with
  `--follow` for the build log
* **Services:** `service` with its application and database parts, `env`, `storage`, `task`,
  `tag`, `secret-manager`, `move`, and `clone`
* **Databases:** `database` for every engine, with `backup`, `import` (upload in chunks), `env`,
  `storage`, `tag`, and `secret-manager`
* **Servers:** `server` with its settings, proxy, registry logins, Docker cleanup, image
  scanning, Cloudflare Tunnel, transfer, and the cloud providers Hetzner, DigitalOcean, Vultr,
  and Hostinger; `destination`
* **Team and instance:** `teams`, `private-key`, `cloud-token`, `integration-token`, `s3`,
  `cloud-init`, `github`, `gitlab`, `gitea`, `tag`, `shared-env`, `notification`, `settings`,
  `audit`, `mcp`, `vulnerabilities`, `dns`, and `resource`
* **Any endpoint:** `coolify api PATH`, like `gh api`
* **Output:** tables at a terminal, tab-separated text in a pipe, `--format json` and
  `--format pretty`, switchable styles, and next-step hints in errors
* **For scripts and agents:** fixed exit codes, JSON errors, `llms.txt`, and `docs man`,
  `docs markdown`
* **Install and update:** install scripts for Linux, macOS, and Windows, a container image,
  and `coolify update` with a SHA-256 and signature check

BUG FIXES:

* See the Git history: this is the first release of the command set.

## 0.1.0-alpha.1 (2026-11-30)

NOTES:

* The first test of the release workflow: the binary had `version` and `completion` only.
