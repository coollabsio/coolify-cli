# Coolify CLI

The Rust CLI is in early development. Its first commands run offline and require no configuration or API token. The Go CLI is on the `legacy` branch.

## Run locally

With the Rust toolchain from `rust-toolchain.toml` installed, run:

```sh
cargo run --locked -- help
cargo run --locked -- version
cargo run --locked -- version --format json
```

Use `cargo test --locked` to run the tests. Use `cargo build --release --locked` to build the binary in `target/release/`.

## Releases

A Git tag matching `v<Cargo.toml version>` starts the release workflow. It tests and packages the CLI for Linux, macOS, and Windows on x86-64 and ARM64. Each release includes SHA-256 checksums and GitHub artifact attestations.

## License

[Apache License 2.0](LICENSE)
