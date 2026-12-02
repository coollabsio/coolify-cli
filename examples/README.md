# Examples

Copy these files into your own project. Each file pins CLI version `0.1.0-alpha.5`. Change it to the release you want.

| File | Use |
|---|---|
| [`compose.yaml`](compose.yaml) | Run the CLI with Docker Compose, from environment variables or saved contexts |
| [`Dockerfile`](Dockerfile) | Add the CLI to your own image |
| [`github-actions.yml`](github-actions.yml) | Call Coolify from a GitHub Actions workflow |
| [`gitlab-ci.yml`](gitlab-ci.yml) | Call Coolify from a GitLab CI job |
| [`.env.example`](.env.example) | The two variables that select an instance |

## Credentials

Set two variables, or use a saved context from `~/.config/coolify/config.json`:

- `COOLIFY_URL`: the address of your Coolify instance, with `https://`
- `COOLIFY_TOKEN`: an API token from **Keys & Tokens** in Coolify. Give it only the permissions that the job needs.

Keep the token in your CI system's secret store or in a `.env` file that git ignores. Do not put it in a Dockerfile or an image.

## The image has no shell

`ghcr.io/shadowsworkshop/coolify-cli-v2` has only the `coolify` binary. You can run it with `docker run` or Compose. A CI system that runs shell commands inside the job image (GitLab `image:`, GitHub `container:`) needs an image with a shell. Use the install script, or copy the binary into your own image as in [`Dockerfile`](Dockerfile).
