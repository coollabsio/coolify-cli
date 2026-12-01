## 0.1.0-alpha.2 (2026-12-01)

The first release with every command. It is a test release: see [RELEASING.md](RELEASING.md).

NOTES:

* Tested with Coolify v4.7.10. Support for Coolify v4.5 and v4.6 is in work.
* The token needs the `root` ability for every command, or the abilities of the commands that
  you use (`read`, `write`, `deploy`, `read:sensitive`).
* Releases are signed from this one on (Sigstore keyless signing of `checksums.txt`). The
  install scripts and `coolify update` check the signature when `cosign` is installed.

BREAKING CHANGES (from the Go CLI, v1):

* Every change of behavior from v1 is in [MIGRATING.md](MIGRATING.md), with a **Breaking** mark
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
