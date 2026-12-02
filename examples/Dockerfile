# Add the Coolify CLI to your own image, for example a tools or CI image.
# The binary is static, so it runs on any Linux base image (Alpine, Debian,
# distroless) for amd64 and arm64.
FROM alpine:3.22

COPY --from=ghcr.io/shadowsworkshop/coolify-cli-v2:0.1.0-alpha.5 \
  /usr/local/bin/coolify /usr/local/bin/coolify

# Pass COOLIFY_URL and COOLIFY_TOKEN when the container runs. Never bake
# the token into the image.
RUN coolify version
