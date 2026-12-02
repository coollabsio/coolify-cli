---
type: fix
---
`coolify update` and `update --check` send `GH_TOKEN` or `GITHUB_TOKEN`, when set, to the
GitHub API, as `gh` does. Without a token, GitHub allows few requests from one address, and
in CI the command failed with `Couldn't download`. When the limit is used up, the error now
says so.
