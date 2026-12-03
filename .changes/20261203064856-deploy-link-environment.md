---
type: fix
---
`deploy FOLDER` with `COOLIFY_URL` wrote the host as the context of the link file
- Other commands in the folder then stopped, because `.coolify.json` named a context that
  was not saved. The link now names no context for a target from `COOLIFY_URL`
