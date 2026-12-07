# Multi-stage build for production deployment
# The same Debian release as the runtime image below: a binary built against a newer glibc does
# not start on an older one
FROM rust:1-bookworm AS builder

# bindgen (Couchbase Lite bindings) needs libclang
RUN apt-get update && apt-get install -y --no-install-recommends libclang-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy manifest files first for better caching
COPY Cargo.toml Cargo.lock ./
COPY openapi-macro ./openapi-macro

# Copy source code
COPY src ./src
# OpenAPI specs embedded with include_str! and read by the openapi macro
COPY data ./data
COPY build.rs ./

# Extra Cargo features, e.g. --build-arg FEATURES=litert (the default build already includes the
# Couchbase Lite enterprise bindings: there is no separate community build)
ARG FEATURES=""

# Build in release mode, with the exact versions of Cargo.lock
RUN cargo build --release --locked ${FEATURES:+--features "$FEATURES"}

# The licences that go with the image: this plugin's (Apache-2.0) and the one the bundled Couchbase
# Lite enterprise library comes with (a Couchbase licence agreement, not Apache-2.0). The second one is
# read from the crate that provides the library; the build fails if it is not there.
COPY LICENSE /licenses/LICENSE
RUN set -e; \
    f=$(ls /usr/local/cargo/git/checkouts/couchbase-lite-rust-*/*/libcblite_enterprise/LICENSE.txt | head -n 1); \
    cp "$f" /licenses/libcblite-enterprise-LICENSE.txt

# Production stage
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    libssl3 \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# Create a non-root user
RUN useradd -r -s /bin/false nu_plugin

# Create application directory
WORKDIR /app

# Copy the binary and its bundled libraries from builder stage
COPY --from=builder /app/target/release/nu_plugin_cbl /usr/local/bin/
COPY --from=builder /app/target/release/libs /usr/local/lib/nu_plugin_cbl/

# Licences: the plugin's, and the Couchbase Lite library's
COPY --from=builder /licenses /usr/share/licenses/nu_plugin_cbl

# Set proper ownership and permissions
RUN chown -R nu_plugin:nu_plugin /usr/local/bin/nu_plugin_cbl /usr/local/lib/nu_plugin_cbl && \
    chmod 755 /usr/local/bin/nu_plugin_cbl && \
    chmod 755 /usr/local/lib/nu_plugin_cbl && \
    chmod 755 /usr/local/lib/nu_plugin_cbl/*

# Update dynamic linker cache
RUN ldconfig /usr/local/lib/nu_plugin_cbl/

# Fail the build if a shared library is missing at run time
RUN LD_LIBRARY_PATH=/usr/local/lib/nu_plugin_cbl ldd /usr/local/bin/nu_plugin_cbl | tee /dev/stderr | { ! grep -q "not found"; }

# Switch to non-root user
USER nu_plugin

# Set the library path for runtime
ENV LD_LIBRARY_PATH="/usr/local/lib/nu_plugin_cbl:$LD_LIBRARY_PATH"

# Default command (can be overridden)
CMD ["/usr/local/bin/nu_plugin_cbl", "--help"]

# Labels for better container management
LABEL org.opencontainers.image.title="Nushell Couchbase Lite Plugin" \
      org.opencontainers.image.description="A Nushell plugin for managing Couchbase Lite databases" \
      org.opencontainers.image.vendor="couchbaselabs" \
      org.opencontainers.image.source="https://github.com/couchbaselabs/nu_plugin_cblite"
