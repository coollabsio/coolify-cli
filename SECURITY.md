# Security Policy

## Supported versions

The Rust CLI is in its pre-release phase. Only the latest release gets security fixes. The Go CLI on the `legacy` branch gets no fixes.

## Report a vulnerability

Do not open a public issue. Report the vulnerability privately with GitHub: open the **Security** tab of this repository and click **Report a vulnerability**.

Include:

- a description of the vulnerability and its impact
- the steps to reproduce it, with the CLI version (`coolify version`) and your operating system

## Scope

In scope:

- the CLI sends a token to a host other than the selected context, or over plain HTTP to a remote host
- the CLI prints a token or other secret in its output, errors, or logs
- the CLI damages or exposes the config file (`~/.config/coolify/config.json`)
- a release archive does not match its checksum or attestation

Out of scope:

- vulnerabilities in Coolify itself. Report them to the [Coolify project](https://github.com/coollabsio/coolify/security/policy).
- actions that a valid API token already allows
