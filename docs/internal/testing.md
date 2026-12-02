# Tests

`cargo test --locked` runs every test that needs no Coolify. Run the narrowest test that proves a change, and the full suite once before a commit.

In CI, the test, live, and fuzz jobs run their tests through [`.github/scripts/run-tests.sh`](../../.github/scripts/run-tests.sh). It writes a summary on the page of the run: the counts, the test files with a failure, and each failed test with the first lines of its output, such as the panic and `FUZZ_SEED`.

## Tests against a real Coolify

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

In CI, the groups run in four `Live tests` jobs for each Coolify version: the short groups share a job, one after the other. Each job has a throwaway Coolify of its own, started by [`.github/scripts/coolify-up.sh`](../../.github/scripts/coolify-up.sh), so the groups run at the same time and need no secret. The Coolify release is set in the matrix of that job in [`ci.yml`](../../.github/workflows/ci.yml).

## Fuzz tests

`tests/fuzz.rs` needs no Coolify. It runs every command of the CLI with random flags and values against a server that gives random answers (wrong types, cut-off JSON, HTML, any status), and it feeds random `.env` and config files. Whatever comes in, the CLI must end with one of its exit codes, never crash or hang, and print nothing that takes over a terminal.

```sh
cargo test --locked --test fuzz                              # a short run
FUZZ_RUNS=3000 cargo test --locked --test fuzz -- --nocapture  # as the Fuzz jobs in CI
```

In CI, five `Fuzz` jobs run the tests at the same time: [`.github/scripts/fuzz-part.sh`](../../.github/scripts/fuzz-part.sh) gives each job every fifth test of the sorted list, so a new test needs no change in the workflows.

Each test prints its `FUZZ_SEED`. Set that variable to repeat a failed run. For random answers, the fuzz tests also check that no output has the API token, that a secret in any place of an answer never shows without `--show-sensitive`, and that each HTTP status gives its exit code.

## Update

`tests/update.rs` installs releases from a local mirror (`COOLIFY_DOWNLOAD_URL`) into a copy of the CLI: a good archive, a wrong checksum, a wrong version in the archive, signatures, and two updates at once (Linux and macOS).

The `Test` jobs of CI also run [`.github/scripts/test-update.sh`](../../.github/scripts/test-update.sh) on Linux, macOS, and Windows. It builds the CLI of the commit as version 0.0.1 and updates copies of it from the real releases on GitHub: `update --check` must name the latest release, `update` must install it, `update VERSION` must install that version, and an update to a version without a release must fail and change nothing. It needs a published release other than the latest one (0.1.0-alpha.1 in `ci.yml`).

```sh
.github/scripts/test-update.sh 0.1.0-alpha.1   # changes Cargo.toml and Cargo.lock: run it in a copy
```

## Contract test

`tests/contract.rs` runs every command once with every flag and once with only the flags that it needs, against a server that answers from [`openapi/coolify.json`](../../openapi/coolify.json). Each request must be in that schema: the method, the path, each query parameter, and each field of the body. With the answer of the schema, each command must end with success. So a wrong path or field name fails here for every command, also for those that need an account at a cloud provider. The known gaps of the schema are a list in the test, each with its reason.

## Broken servers

`tests/faults.rs` gives the CLI servers that break HTTP: a connection that closes early, a body shorter or far longer than its length, chunks without end, redirects, and a server that never answers. The CLI must end in time with an error of its own, stop reading at its limit, never follow a redirect (the token would go to another host), and send the token only in its header.

## Races

`tests/races.rs` plays the moments between two requests of one command, with a server that changes its answer at an exact request: a variable, a tag, an application, or a deployment that another client removes after the CLI read it, a conflict that the server reports, and a connection that closes after a change was sent. The CLI must report "not found" or the conflict as the server gave it, and must never send a change a second time. `env sync` must send only the keys of its file, so it cannot undo the change of another client.

`tests/config_races.rs` runs `coolify` commands that change the config of the machine at the same moment: twelve that add a context, eight that add the same name, changes of different parts of one context, and a delete against a rename. No change may be lost, no name may be there twice, and a command that came too late must say why. A lock that stays must end the command after about ten seconds, and a token is not saved when the address of its context changed during the check of the token. `tests/update.rs` runs two updates at once: the binary must be whole.

## Terminal tests

`tests/terminal.rs` runs the CLI at a pseudo terminal, types into it, and reads the screen (Linux and macOS; it needs `python3` for the pseudo terminal). It covers the connect wizard, a problem and a new answer, the line keys, a paste, the pickers, the question before a delete, Ctrl+C and Esc, Ctrl+Z, and the kill signals, also while the output waits. After each of them the terminal must be as the shell had it. Two more tests check that text from a server can't steer the terminal (in a table and in JSON), and that a table is as wide as the terminal.

## Which commands have a live test

[`tests/live/not-covered.txt`](../../tests/live/not-covered.txt) lists the commands that no live test runs; most of them need an account at an outside service. `cargo test --test coverage` fails when the list is out of date, so a new command gets a live test or a line there on purpose. `UPDATE_SNAPSHOTS=1 cargo test --test coverage` writes the list again.
