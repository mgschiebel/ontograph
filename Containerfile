# Copyright (C) 2026 Michael Schiebel
# SPDX-License-Identifier: AGPL-3.0-only
# The release image: a static-musl binary and nothing else (ticket #63).
# There is no base image and no userland; the runtime rootfs is /ontograph.
FROM scratch

ARG VERSION=dev
LABEL org.opencontainers.image.title="Ontograph" \
      org.opencontainers.image.description="Local RDF graph MCP service, stdio and loopback HTTP" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$VERSION" \
      org.opencontainers.image.source="https://github.com/mgschiebel/ontograph" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      io.modelcontextprotocol.server.name="ontograph"

COPY ontograph /ontograph

# The store lives under a mounted directory, not at the mount point itself: `install` swaps the
# store directory with `rename(2)`, and renaming over a mount point returns EBUSY.
ENTRYPOINT ["/ontograph"]
CMD ["/data/store"]
