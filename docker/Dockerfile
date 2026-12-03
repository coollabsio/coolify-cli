# The release workflow builds this image from the static Linux binaries
# that it has already built and tested. It does not compile Rust again.
#
# Build context: a folder with linux_amd64/coolify and linux_arm64/coolify.
#   docker buildx build --platform linux/amd64,linux/arm64 \
#     --file docker/Dockerfile <context>
#
# The binary is static and has its own public TLS root certificates, so the
# image needs no base system. For a Coolify behind a private CA, mount the CA
# file and set SSL_CERT_FILE to its path.
FROM scratch
ARG TARGETARCH
COPY --chmod=0755 linux_${TARGETARCH}/coolify /usr/local/bin/coolify
# Not root. Mount a config at /home/coolify/.config/coolify, or set
# COOLIFY_URL and COOLIFY_TOKEN.
ENV HOME=/home/coolify
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/coolify"]
