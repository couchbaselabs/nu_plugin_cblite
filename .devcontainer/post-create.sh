#!/usr/bin/env bash
set -euo pipefail

# Build the plugin (enterprise feature requires the CouchbaseLite C library,
# which is downloaded by the crate's build script into the cargo build output).
cargo build --features enterprise

# Install libcblite.so.4 to a system library path so the plugin binary can
# find it at runtime. The .so is placed in the build output directory by the
# couchbase_lite build script; we locate it dynamically to handle any hash
# changes in the output path.
LIBCBLITE=$(find target/debug/build -name "libcblite.so.4" | head -1)
if [ -z "$LIBCBLITE" ]; then
  echo "ERROR: libcblite.so.4 not found in build output" >&2
  exit 1
fi
sudo cp "$LIBCBLITE" /usr/local/lib/
sudo ldconfig

# Install Nu 0.97.1 — the version the plugin is compiled against.
# The system package (from apt.fury.io/nushell) installs a newer version
# which is incompatible with plugins built for 0.97.1.
NU_VERSION="0.97.1"
NU_TARBALL="nu-${NU_VERSION}-x86_64-unknown-linux-gnu.tar.gz"
curl -sSL "https://github.com/nushell/nushell/releases/download/${NU_VERSION}/${NU_TARBALL}" \
  | tar -xz -C /tmp
sudo install "/tmp/nu-${NU_VERSION}-x86_64-unknown-linux-gnu/nu" /usr/local/bin/nu097

# Register the plugin with Nu 0.97.1 so it is available in new sessions.
PLUGIN_CONFIG="${HOME}/.config/nushell/plugin.msgpackz"
mkdir -p "$(dirname "$PLUGIN_CONFIG")"
nu097 --plugin-config "$PLUGIN_CONFIG" -c "plugin add ./target/debug/nu_plugin_cbl"

echo "Setup complete. Use 'nu097' to start Nushell 0.97.1 with the cbl plugin."
