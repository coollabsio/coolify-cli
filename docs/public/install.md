# Install and update

## Install

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/ShadowsWorkshop/coolify-cli-v2/main/scripts/install.ps1 | iex
```

The scripts download a release from GitHub and install it only if its SHA-256 matches the release's `checksums.txt`. They never ask for administrator rights:

- Linux and macOS: `/usr/local/bin` if you can write to it, else `~/.local/bin`.
- Windows: `%LOCALAPPDATA%\Programs\coolify`, which the script adds to your user `PATH`.

The default is the latest stable release, or the newest pre-release if there is no stable release yet. To pin a version, use `sh -s -- --version 2.0.0-beta.1` or set `COOLIFY_VERSION`. To choose the folder, use `--dir` or `COOLIFY_INSTALL_DIR`. For a reproducible install, load the script from the release tag instead of `main`.

## Check a download

Each release is signed without a stored key ([Sigstore](https://www.sigstore.dev) keyless signing): the release workflow signs `checksums.txt` with its GitHub identity. When [cosign](https://docs.sigstore.dev/cosign/system_config/installation/) is installed, the install scripts and `coolify update` check that signature, and stop if it isn't valid. Without cosign they check the SHA-256 only and say so. To insist on the signature, set `COOLIFY_REQUIRE_SIGNATURE=1` for the scripts, or use `coolify update --require-signature`. Only 0.1.0-alpha.1 has no signature.

To check a download by hand:

```sh
cosign verify-blob --bundle checksums.txt.sigstore.json \
  --certificate-identity https://github.com/ShadowsWorkshop/coolify-cli-v2/.github/workflows/release.yml@refs/tags/vVERSION \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com checksums.txt
```

Each archive also has a GitHub build attestation: `gh attestation verify <archive> --repo ShadowsWorkshop/coolify-cli-v2`.

The repository was `ShadowArcanist/coolify-cli-v2` before. For 0.1.0-alpha.4 and older, use that name in `--certificate-identity` and `--repo`. The install scripts and `coolify update` accept both.

## Update

To update, run `coolify update`. It checks the download against `checksums.txt` the same way, and replaces the binary only after the new one runs. `coolify update VERSION` installs one version, and `coolify update --check` only says if a newer release is available.

To find the latest release, `coolify update` asks the GitHub API. GitHub allows 60 requests an hour from one address without a token, and CI runners share their addresses. When `GH_TOKEN` or `GITHUB_TOKEN` is set, the CLI sends it to `api.github.com` only, as `gh` does. `coolify update VERSION` doesn't use the API.

## Docker image

Each release publishes a multi-arch image (`linux/amd64`, `linux/arm64`) to `ghcr.io/shadowsworkshop/coolify-cli-v2`. Tags: the exact version on every release, and `latest` on stable releases only. Test builds for Coolify v5 have the tag `v5`. The image has only the static binary, runs as UID 65532, and has a GitHub build provenance attestation. The images of 0.1.0-alpha.4 and older are at `ghcr.io/shadowarcanist/coolify-cli-v2`.

```sh
docker run --rm -e COOLIFY_URL -e COOLIFY_TOKEN \
  ghcr.io/shadowsworkshop/coolify-cli-v2:2.0.0-beta.1 project list
```

To use saved contexts, mount the config folder at `/home/coolify/.config/coolify`. See [examples](../../examples/) for Compose, a Dockerfile, and CI.

## HTTPS certificates

The CLI trusts the certificates that your system trusts, so a Coolify behind a private or company certificate authority (CA) works when the CA is installed on the machine:

- macOS and Windows: the system certificate store.
- Linux: the installed CA bundle (for example from the `ca-certificates` package). `SSL_CERT_FILE=/path/to/ca.pem` names another file.
- A Linux without any CA bundle, such as the Docker image, uses the public roots that are built into the CLI. For a private CA in the image, mount the CA file and set `SSL_CERT_FILE`.

There is no option to turn certificate checks off.
