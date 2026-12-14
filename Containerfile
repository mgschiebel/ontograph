# The release image: a static-musl binary and nothing else (ticket #63).
# There is no base image and no userland; the runtime rootfs is /graph-rag.
FROM scratch

ARG VERSION=dev
LABEL org.opencontainers.image.title="graph-rag" \
      org.opencontainers.image.description="Local RDF graph MCP service, stdio and loopback HTTP" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      io.modelcontextprotocol.server.name="graph-rag"

COPY graph-rag /graph-rag

# The store lives under a mounted directory, not at the mount point itself: `install` swaps the
# store directory with `rename(2)`, and renaming over a mount point returns EBUSY.
ENTRYPOINT ["/graph-rag"]
CMD ["/data/store"]
