# Workflows

This page is for the team. It tells what each GitHub workflow does, the rules for all of them,
and what to do when one fails. [Releasing](releasing.md) tells how releases and builds work.

## The workflows

| Workflow | Runs on | Does |
| -------- | ------- | ---- |
| [`Tests and checks`](../../.github/workflows/ci.yml) | each push and pull request to `main` and `vN.x`; called by `Publish a release` | every check: see [CI](#ci) |
| [`Publish a release`](../../.github/workflows/release.yml) | a pushed `v*` tag; started by `Build a vN.x branch` | checks the tag, waits for CI, builds, signs, and publishes a release or a build |
| [`Merge main into vN.x`](../../.github/workflows/merge-main.yml) | each push to `main` | merges `main` into each `vN.x` branch, then starts `Build a vN.x branch` for that branch |
| [`Build a vN.x branch`](../../.github/workflows/build-branch.yml) | each push to `vN.x`; started by `Merge main into vN.x` | tags the newest commit of the branch (`v2.1.0-v5.20261202.1`) and starts `Publish a release` on it |

So one push to `main` starts `Tests and checks` on `main`, the merge into `v5.x`, and a v5 build.

GitHub starts no workflow for a push or a tag of `GITHUB_TOKEN`. So `Merge main into vN.x`
starts `Build a vN.x branch` itself, and that starts `Publish a release` itself (`gh workflow
run`), and both need the `actions: write` permission. A merge that `Merge main into vN.x`
pushes gets no `Tests and checks` run on `v5.x`, so the release of its build runs every check
itself.

## CI

| Job | Checks |
| --- | ------ |
| Format and lint | `cargo fmt`, `cargo clippy` |
| Test (3 systems) | every test that needs no Coolify, on Linux x86-64, macOS ARM64, and Windows x86-64 |
| Lint workflows and scripts | `jactionlint`, `shellcheck`; that each `tests/live_*.rs` file is in a live group; that the live tests run on the [supported Coolify versions](releasing.md#coolify-versions) |
| Dependency policy | `cargo deny`: vulnerabilities, licenses, and sources |
| Live tests (group, Coolify version) | the live tests, against a throwaway Coolify on the runner: 4 groups × 3 Coolify versions |
| Fuzz (1/5 … 5/5) | the fuzz tests with many cases, in five parts |

A run takes about 6 minutes. [Tests](testing.md) describes each group of tests.

- **Summaries:** the test, live, and fuzz jobs run their tests through
  [`run-tests.sh`](../../.github/scripts/run-tests.sh). It writes a summary on the page of the
  run: the counts, the test files with a failure, and each failed test with the first 25 lines
  of its output. When the build fails, the summary has the end of the output.
- **Live groups:** a live job runs one or more `tests/live_<group>.rs` files, one after the
  other, against one Coolify. A new file goes into a group of the `group:` list of the `live`
  job; a lint step fails until it is there. Put a long file in a job of its own.
- **Coolify versions:** the `coolify:` list of the `live` job has the newest patch of each
  supported minor version, with the commit of its release. [Releasing](releasing.md#a-new-coolify-version)
  tells how to change it.

## Rules for every workflow

- Every workflow has `permissions: {}`, and each job names the permissions that it needs.
- `cache-mode: none` keeps the Actions cache out of every job, so a poisoned entry can't reach
  a build. Each CI build starts from nothing, so `CARGO_INCREMENTAL=0` and
  `CARGO_PROFILE_DEV_DEBUG=0` save time. The fuzz tests run in five jobs at the same time, and
  each live job builds its tests while its Coolify starts.
- macOS ARM64 jobs run on Blacksmith runners (`blacksmith-6vcpu-macos-26`): GitHub's are often
  all busy. Its free minutes (2000) are few, so only these jobs use it.
- Actions are locked in `.github/workflows/actions.lock`. After a change to a `uses:` line, run
  `gh actions-lock` (the `github/gh-actions-lock` extension) and commit the lock file.
- `jactionlint` checks the workflows with the `pedantic` profile (`.github/jactionlint.yaml`).
  Between pushes, Dependabot alerts show a new vulnerability, and Dependabot proposes updates 7
  days after a release ([`dependabot.yml`](../../.github/dependabot.yml)).

## When a workflow fails

Open the run. The summary at the top tells which tests failed and why.

### A test fails

- Run the same test on your machine: `cargo test --locked --test <file> <name>`.
- A fuzz test prints its `FUZZ_SEED`: set it to repeat the same run.
- A live test needs a Coolify: see [Tests](testing.md#tests-against-a-real-coolify). The
  `Show the Coolify logs` step of the failed job has the logs of Coolify and its containers.
- Fix the cause in a new commit. Do not turn off or skip a test to make CI pass.

### A runner is lost, or a download fails

A job that ends with a runner error, a lost log (`BlobNotFound`), or a network error in a
download is not a failure of the code. Re-run only the failed jobs:

```sh
gh run rerun <run id> --failed
```

### A release fails

- **`Check the tag` refuses the tag:** the tag is not on its branch, or its version is not
  the one in `Cargo.toml`, or `CHANGELOG.md` has no dated section for it. Nothing was published.
  Fix the cause on `main`, and release the next version.
- **A later job fails:** re-run the failed jobs (`gh run rerun <run id> --failed`). When the
  code is wrong, fix it on `main` and release the next version. A published release is never
  changed.
- **`Publish` waits:** the `release` environment can require an approval. Approve it on the
  page of the run.

### A merge forward has a conflict

The workflow pushes `main` to `chore/merge-main-into-vN.x` and opens a pull request into
`vN.x`. Then:

1. Check out the branch of the pull request, merge `vN.x` into it, and resolve the conflicts.
2. Push, and let CI pass on the pull request.
3. Merge the pull request with a **merge commit**, never a squash. A squash loses the merge,
   and the next merge forward conflicts again.

The merge of the pull request is a push to `vN.x`, so a build follows. Until it is merged,
`Merge main into vN.x` merges nothing into that branch.

### A build is missing

- Look at the `Build a vN.x branch` run of the branch. "built at … already" means the commit has a build.
- Start a build by hand: `gh workflow run build-branch.yml --ref v5.x`.
- A build that `Publish a release` refused or that failed: see [A release fails](#a-release-fails). The
  next push to the branch makes a new build.
