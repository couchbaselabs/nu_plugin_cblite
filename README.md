# Nushell Couchbase Lite Plugin

[![CI/CD Pipeline](https://github.com/couchbaselabs/nu_plugin_cblite/actions/workflows/ci.yml/badge.svg)](https://github.com/couchbaselabs/nu_plugin_cblite/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

A production-ready Nushell plugin for managing Couchbase Lite databases with native library bundling and comprehensive deployment support.

## Features

- 🚀 **Self-contained binaries** with bundled native libraries
- 🐳 **Docker support** with multi-stage builds
- 🔄 **CI/CD integration** with GitHub Actions
- 📦 **Multiple deployment options** (system packages, containers, archives)
- 🔒 **Security hardened** with proper permissions and non-root containers
- ⚡ **High performance** with optimized native library handling
- 🛠️ **Easy installation** with automated setup scripts
- 🌐 **Couchbase Capella App Services** REST API integration
- 👥 **User and role management** for App Services
- 📊 **Metrics and monitoring** capabilities
- 🔗 **Flexible connection modes** (registered syncs or direct parameters)

## Quick Start

### Build from source

```bash
git clone https://github.com/couchbaselabs/nu_plugin_cblite.git
cd nu_plugin_cblite

# The default build
cargo build --release

# Or with all the enterprise commands (see "Which build?" below)
cargo build --release --features enterprise
```

The build puts the Couchbase Lite library in `target/release/libs/`. Keep that folder next to the
binary: on Linux and macOS the binary finds it through its rpath (`$ORIGIN/libs`,
`@executable_path/libs`), and on Windows the DLL must sit next to the `.exe`. If you move the binary,
move `libs/` with it, or point `LD_LIBRARY_PATH` at it.

```bash
# Register with Nushell
plugin add ./target/release/nu_plugin_cbl
plugin use cbl
```

### Which build?

There is no separate "community" build. Both builds link the Couchbase Lite **enterprise** library:
the crate's default feature turns it on, and a build with `--no-default-features` does not compile.

| Build | Command | Commands it adds |
|---|---|---|
| default | `cargo build --release` | the database, document, query, index, full-text, vector, blob, expiration, watch, schema and Sync Gateway replication commands |
| enterprise | `cargo build --release --features enterprise` | the default ones, plus `cbl replication-db`, `cbl listener *`, `cbl embed`, `cbl embedder *`, `cbl model info` and `cbl prediction run` |
| LiteRT | `cargo build --release --features litert` | everything in enterprise, plus `.tflite` models and embedders through LiteRT |

A command that is not part of the default build is simply not registered: `plugin list` does not
show it. Rebuild with `--features enterprise`. Check the licence terms of the Couchbase Lite
enterprise library before you redistribute a build.

## Production Deployment

### 1. Bundle Dependencies with Binary

The plugin automatically bundles `libcblite.so.4` with the binary using relative rpath (`$ORIGIN/libs`) for maximum portability:

```rust
// In build.rs - production-ready library bundling
println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/libs");
println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
```

### 2. Version Management

Dependencies are pinned to specific versions for reproducible builds:

```toml
# Cargo.toml - pinned dependencies
couchbase_lite = { git = "https://github.com/doctolib/couchbase-lite-rust", rev = "392eea0", default-features = false }
nu-plugin = "0.97.1"
nu-protocol = "0.97.1"
```

### 3. Containerization Strategy

Multi-stage Docker build for optimal image size:

```dockerfile
# Multi-stage build
FROM rust:latest AS builder
# ... build stage

FROM debian:bookworm-slim
# ... production stage with bundled libraries
```

**Run with Docker Compose:**

```bash
# Start the service
make docker-run

# Or manually
docker-compose up -d

# Stop the service
make docker-stop
```

### 4. CI/CD Pipeline Integration

Automated testing, building, and deployment:

```yaml
# .github/workflows/ci.yml
- name: Test binary portability
  run: |
    cp target/release/nu_plugin_cbl /tmp/test_deploy/
    cp -r target/release/libs /tmp/test_deploy/
    cd /tmp/test_deploy && ./nu_plugin_cbl --version
```

### 5. Installation Script Improvements

Production-ready installation with proper library handling:

```bash
#!/bin/bash
# install.sh - handles binary and library installation
install -Dm755 "$PLUGIN_BINARY" "$PLUGIN_INSTALL_DIR/"
cp -r "$LIBS_DIR"/* "$LIB_INSTALL_DIR/"
ldconfig "$LIB_INSTALL_DIR"  # Update system library cache
```

## Usage Examples

See [examples/](examples/README.md) for six runnable examples of using the plugin with LLM applications: semantic search with a vector index, a model called from a query with `PREDICTION()`, a chat backend served with http-nu, a benchmark of embedding models, an A2A (Agent2Agent) agent, and a RAG test with a small Ollama model.

### Basic Setup

```nushell
# Register your database files
cbl-env register users ./data/users.cblite2
cbl-env register products ./data/products.cblite2

# List registered databases
cbl-env list

# Switch to a database
cbl-env use users
```

### Document Operations

```nushell
# Create documents
cbl-doc upsert user:alice {
  name: "Alice Johnson",
  email: "alice@example.com",
  age: 28,
  department: "Engineering",
  active: true
}

# Query documents
cbl-query 'SELECT * FROM _ WHERE department = "Engineering"'

# Update documents
cbl-doc upsert user:alice {
  age: 29,
  updated: (date now)
}
```

### Advanced Queries

```nushell
# Parameterized queries
cbl-query 'SELECT * FROM _ WHERE age > $min_age'
  --parameters {min_age: 25}

# Aggregation
cbl-query 'SELECT department, COUNT(*) FROM _ GROUP BY department'

# Complex filtering
cbl-query 'SELECT * FROM _ WHERE skills CONTAINS "Rust"'
```

### Watching for changes

`cbl watch` streams events instead of returning once. Without `--query` it reports which documents
changed in a collection; with `--query` it is a live query, which emits the current results and then
new results whenever they change.

![cbl watch: collection changes, a live query and errors](docs/watch.gif)

```nushell
# Which documents change in shop.orders (Ctrl+C, --max-events or --timeout stops it)
cbl watch -s shop -c orders
# => {type: change, collection: "shop.orders", doc_ids: ["order-1"], timestamp: ...}

# A live query: the current results first, then again after every change
cbl watch --query 'SELECT META().id AS id, item FROM shop.orders ORDER BY id' --max-events 3
# => {type: results, rows: [[id, item]; ["order-1", keyboard], ...], timestamp: ...}
```

A missing collection or an invalid query is an error, not an event. If the reader falls behind, an
`{type: overflow}` event replaces the events that were dropped: the plugin never blocks Couchbase
Lite's threads. The recording above shows real output of the plugin.

A watch holds its own connection to the database until it ends. Nushell only tells the plugin that
the reader is gone (a killed job, `| first 1` on a quiet collection) when the plugin writes
something, so a watch on a quiet collection can outlive its reader and keep the database open (it
blocks `cbl db delete`). Add `--heartbeat 30sec` to make it emit `{type: heartbeat}` events while
idle: the watch then ends within that interval. Heartbeats don't count towards `--max-events`;
filter them with `where type != heartbeat`.

### Feature tour

Recordings of real plugin output (typing and layout are drawn; the commands and results are not).

**Documents and queries**

![Documents and N1QL queries](docs/documents.gif)

**Full-text search** (results come best match first, as `{id, rank, doc}`)

![Full-text search](docs/fts.gif)

**Vector index and search** (enterprise edition; set `CBLITE_VECTOR_SEARCH_PATH` to the extension
directory before the plugin starts, so it is loaded before any database is opened)

![Vector search](docs/vector.gif)

**Replication between two databases**

![Replication](docs/replication.gif)

**Document expiration**

![Expiration](docs/expiration.gif)

**Schema export and import**

![Schema](docs/schema.gif)

### Paths

A relative path given to a command (`--db-path`, `cbm-env register`, files to import or export,
certificates...) is relative to the directory you are in, in nushell. Registered databases keep an
absolute path, so they still open after a `cd`.

### Replicating two databases

```nushell
# Push, pull or sync a database with another local one (enterprise edition)
cbl replication-db pull "_default._default" --name a --db-path ./a --target-name b --target-path ./b
```

When a document changed on both sides, `--conflict-resolver` decides which revision to keep:
`local` (the default), `remote`, `newest` (the revision saved last) or `delete`.

```nushell
cbl replication-db pull "_default._default" --name a --db-path ./a --target-name b --target-path ./b --conflict-resolver newest
```

A closure can decide instead, and merge the two documents. It gets
`{id, local, remote, local_timestamp, remote_timestamp}` (`local` and `remote` are the documents, or
`null` if that side was deleted) and returns `"local"`, `"remote"`, `"delete"`, or a record: the
merged document. A closure only runs while the command runs, so add `--wait` (one-shot replications
only; `cbl replication watch` takes one too):

```nushell
cbl replication-db pull "_default._default" --name a --db-path ./a --target-name b --target-path ./b --wait --conflict-resolver {|c|
  {total: ($c.local.total + $c.remote.total), merged: true}
}
```

If the closure fails or returns something else, the local revision is kept and the output says why.

### P2P listeners (enterprise edition)

`cbl listener start` and `cbl listener start-bg` serve collections to other peers. **A listener is
open (no encryption, no authentication) unless you secure it**, and says so when it starts:

```nushell
# TLS with a new self-signed certificate (written to hub.pem for the clients), and a password
cbl listener start-bg 4984 _default._default --name hub --db-path ./hub --tls --tls-cn 127.0.0.1 --tls-cert-out hub.pem --username peer --password s3cret

# A peer pins that certificate and authenticates
cbl replication both "" _default._default --target-url wss://127.0.0.1:4984/hub --pinned-cert hub.pem --target-username peer --target-password s3cret --continuous --name peer1 --db-path ./peer1
```

Use `--tls-cert` and `--tls-key` for your own certificate. `--client-ca <file>` requires client
certificates signed by that CA instead of a password (it needs TLS); a client presents one with
`--client-cert` and `--client-key`.

### Vector indexes (enterprise edition)

```nushell
# 384-dimensional vectors, product quantizer (smaller index), 8 centroids probed per query
cbl vector index create embed_idx embedding 384 --encoding pq:8x8 --num-probes 8 --extension-path /opt/cblite/extensions

# Nearest neighbours
cbl vector search '[0.1, 0.2, 0.3]' embedding 10
```

`--encoding` is `none` (the default, lossless), `sq4`, `sq6`, `sq8` (scalar quantizer) or
`pq:<subquantizers>x<bits>`. `--min-training-size`, `--max-training-size` and `--num-probes` tune the
index. With `--lazy` the index is filled by you: read the entries to compute with
`cbl vector index pending`, and feed the vectors with `cbl vector index update`.

### Models in queries (enterprise edition)

`cbl prediction register` makes a model callable from a query as `PREDICTION(<name>, {"input": [...]})`:
an ONNX model (`--onnx`, run with tract) or a LiteRT model (`--tflite`, with a plugin built with
`--features litert`). The model takes one input, a list of numbers, and gives a list of numbers (the
first output, as `.output`; its first number is `.score`). Two more commands help to work with models:

```nushell
cbl model info ./model.tflite                 # format, runtime, and the name, type and shape of every
                                              # input and output (of every signature, for a .tflite)
cbl prediction register triage --tflite ./model.tflite
cbl prediction run triage [5 6 1]             # {output: [0.634], score: 0.634, runtime: litert}
cbl query 'SELECT PREDICTION(triage, {"input": [days_open, replies, vip]}).score AS urgency FROM _'
```

`cbl prediction run` calls a registered model from the pipeline, without a query (the list of
numbers is an argument, or comes from the pipeline, or is a record with the model's input field).
`examples/02-prediction` has a tiny model in both formats.

### Local text embeddings (enterprise edition)

`cbl embedder register` loads a sentence-embedding model (ONNX) and its tokenizer, and `cbl embed`
turns text into a vector with it: no embedding server, nothing leaves the machine. It works with
models such as [all-MiniLM-L6-v2](https://huggingface.co/Xenova/all-MiniLM-L6-v2) (the ONNX export
and its `tokenizer.json`; 384 dimensions): the model takes `input_ids` and `attention_mask` (and
`token_type_ids`) and gives a vector per token, which is pooled (`--pooling mean`, the default, or
`cls`), or a vector per text.

```nushell
cbl embedder register minilm --model ./model.onnx --tokenizer ./tokenizer.json
cbl embed "How do I sync two databases?"                  # a list of 384 floats
["first text", "second text"] | cbl embed --model minilm  # a list of vectors
cbl embedder list
```

Texts longer than `--max-length` tokens (128 by default) are cut. The vectors can be stored in
documents, searched with `cbl vector search`, or fed to a lazy vector index (`cbl vector index
pending` / `update`). A loaded embedder can also be called from a query:

```nushell
cbl query 'SELECT META().id AS id, PREDICTION(minilm, {"text": text}).embedding AS embedding FROM _'
```

#### LiteRT (`.tflite`) models

Built with `cargo build --features litert`, the plugin also runs `.tflite` embedders with Google's
[LiteRT](https://ai.google.dev/edge/litert). The inputs (ids, mask, segment ids) are found by their
names, and the model's first signature is used. A good one is IBM's
[granite-embedding-311m-multilingual-r2](https://huggingface.co/litert-community/granite-embedding-311m-multilingual-r2)
(`granite-embedding-311m-r2_wi8fc.tflite`, Apache-2.0, 336 MB, 768 dimensions, 512 tokens, vectors
already normalized), with the `tokenizer.json` of the same repository:

```nushell
cbl embedder register granite --model ./granite-embedding-311m-r2_wi8fc.tflite --tokenizer ./tokenizer.json
cbl embed "How do I sync two databases?" --model granite
```

The scores match TensorFlow Lite's. Google's EmbeddingGemma-300M works too (768 dimensions, 512
tokens, a single `text_batch` input: the mask is inside the model; its `tokenizer.json` is on the
`onnx-community/embeddinggemma-300m-ONNX` repository, and `gemma.tflite` is in the public
`litert-community/MediaPipe-TextEmbedder-EmbeddingGemma-300M` bundle, a zip, under the Gemma license).
It separates texts much more sharply than the other models (unrelated texts score near 0), and expects
prompts such as `task: search result | query: ...` for queries and `title: none | text: ...` for
documents. The MediaPipe BERT embedder (`bert_embedder.tflite`) also works,
and carries its own vocabulary, so it needs no `--tokenizer`, but it is a weak embedder.

The build downloads the LiteRT library (`libLiteRt.dll`, `.so` or `.dylib`) and copies it next to the
plugin binary (`libs/` on Linux and macOS); keep it there when you move the binary. A `.tflite` model
fixes its own length, so `--max-length` must match it.

### Couchbase Capella App Services Integration

The plugin provides comprehensive support for Couchbase Capella App Services REST API operations:

#### User Management

```nushell
# Register App Services connection
cbl-env register appservices https://your-apps.cloud.couchbase.com:4985 admin secret

# Get user information
appservices admin get-user travel-sample user123 --sync appservices

# Create new user
appservices admin create-user travel-sample newuser password123 --sync appservices --email user@example.com

# Delete user
appservices admin delete-user travel-sample olduser --sync appservices
```

#### Role Management

```nushell
# Get role information
appservices admin get-role travel-sample admin --sync appservices
```

#### Session Management

```nushell
# Get current session
appservices public get-session travel-sample --sync appservices
```

#### Metrics and Monitoring

```nushell
# Get system metrics
appservices metrics get --sync appservices
```

#### Direct Connection Mode

For one-off operations or when you don't want to register connections:

```nushell
# Direct connection without registration
appservices admin get-user travel-sample user123 \
  --url https://your-apps.cloud.couchbase.com:4985 \
  --username admin \
  --password secret

# Create user with direct connection
appservices admin create-user travel-sample newuser password123 \
  --url https://your-apps.cloud.couchbase.com:4985 \
  --username admin \
  --password secret \
  --email user@example.com \
  --channels [channel1 channel2] \
  --roles [role1 role2]
```

#### Available App Services Commands

| Command | Description | Example |
|---------|-------------|---------|
| `appservices admin get-user` | Get user information | `appservices admin get-user db user --sync syncname` |
| `appservices admin create-user` | Create new user | `appservices admin create-user db user pass --sync syncname` |
| `appservices admin delete-user` | Delete user | `appservices admin delete-user db user --sync syncname` |
| `appservices admin get-role` | Get role information | `appservices admin get-role db role --sync syncname` |
| `appservices public get-session` | Get session info | `appservices public get-session db --sync syncname` |
| `appservices metrics get` | Get system metrics | `appservices metrics get --sync syncname` |

All commands support both `--sync <name>` for registered connections and direct parameters (`--url`, `--username`, `--password`).

## Development

### Prerequisites

- Rust 1.97.1 or later (the `nu-plugin` 0.117 crates need it)
- Nushell 0.117 (the version the plugin is built for; a plugin and its Nushell must match)
- System dependencies: `libssl-dev`, `pkg-config`, and `clang`/`libclang` (bindgen)
- Windows: the `x86_64-pc-windows-gnu` toolchain (MinGW). The MSVC target isn't supported yet: the
  `couchbase-lite-rust` crate has no libraries for it

### Development Setup

```bash
# Install development dependencies
make setup

# Run tests
make test

# Format code
make fmt

# Lint code
make lint

# Build for development
make dev
```

### Project Structure

```
├── src/                 # Source code
│   ├── main.rs         # Plugin entry point
│   ├── lib.rs          # Library definitions
│   └── commands/       # Command implementations
├── build.rs            # Build script for native libraries
├── install.sh          # Installation script
├── Dockerfile          # Container definition
├── docker-compose.yml  # Container orchestration
├── Makefile           # Build automation
└── .github/workflows/ # CI/CD pipelines
```

## Deployment Options

### 1. System Installation

```bash
# Put the binary and its libs/ folder together, then register the binary
mkdir -p ~/.local/share/nu_plugin_cbl
cp target/release/nu_plugin_cbl ~/.local/share/nu_plugin_cbl/
cp -r target/release/libs ~/.local/share/nu_plugin_cbl/
plugin add ~/.local/share/nu_plugin_cbl/nu_plugin_cbl
```

### 2. Container Deployment

```bash
# Build and run container
make docker-build
make docker-run

# Access at http://nu-plugin-cbl.localhost (if using Traefik)
```

### 3. Release Archives

```bash
# Create release packages
make release

# Archives created in release/ directory with checksums
```

### 4. CI/CD Deployment

The GitHub Actions workflow automatically:
- Runs tests on all pushes/PRs
- Builds Docker images on main branch
- Creates GitHub releases with binaries
- Tests binary portability across locations

## Security Considerations

- **Non-root containers** for production deployment
- **Proper file permissions** (755 for binaries, 644 for configs)
- **Library validation** through checksums in releases
- **Minimal base images** (Debian Bookworm Slim)
- **Regular dependency updates** for security patches

## Performance

- **Native library bundling** eliminates runtime dependency issues
- **Relative rpath** ensures portability across deployment locations
- **Optimized Docker layers** for faster builds and smaller images
- **Multi-stage builds** reduce final image size

### Embedding models

Measured with [examples/04-embedding-benchmark.nu](examples/04-embedding-benchmark.nu) on a release build
(`cargo build --release --features litert`), Windows 11, CPU only, on the example's 18 questions.
`ms/text` is the mean time to embed one text; your texts and machine will differ, so run the benchmark
on yours.

| model | runtime | recall@1 | mrr | ms/text | dimensions |
|-|-|-|-|-|-|
| Granite Embedding 311M (int8) | LiteRT | 0.94 | 0.97 | 841 | 768 |
| EmbeddingGemma 300M | LiteRT | 0.94 | 0.96 | 870 | 768 |
| all-MiniLM-L6-v2 | ONNX (tract) | 0.72 | 0.84 | 137 | 384 |
| MediaPipe BERT embedder | LiteRT | 0.11 | 0.30 | 35 | 512 |
| offline stand-in (hashed words) | built in | 0.44 | 0.62 | 3 | 128 |

The MediaPipe model is small and fast but ranks poorly: use it to try things out, not for search.

## Known limits

- **Enterprise edition.** Vector indexes, `PREDICTION()`, the model commands and the embedders need
  the enterprise feature (`--features enterprise`) and, for vector search, the Couchbase Lite Vector
  Search extension, a separate download (`CBLITE_VECTOR_SEARCH_PATH`).
- **`.tflite` in `PREDICTION()`** takes one float32 input. The embedders (`cbl embedder register`)
  take one to three inputs (ids, mask, segment ids, or a single text input), matched by name.
- **Plugins are stopped when idle.** Nushell stops a plugin after 10 seconds without a call
  (`plugin_gc`), and what it held in memory goes with it: loaded embedders and registered models.
  Turn it off for this plugin with
  `$env.config.plugin_gc.plugins.cbl.enabled = false`; the examples' `setup` does it.
- **Vector search has no filter.** `cbl vector search` returns the nearest neighbours of the whole
  index; to restrict them (to one conversation, say) take more than you need and filter afterwards, as
  [examples/05-a2a](examples/05-a2a/agent.nu) does.
- **LiteRT logs on stderr.** It prints a few `INFO` and `WARNING` lines (no NPU or GPU accelerator was
  found, the model runs on the CPU). They are harmless, and the plugin's attempt to lower the log level
  has no effect.
- **Tokenizers.** The text embedders read a Hugging Face `tokenizer.json` (or the WordPiece vocabulary
  attached to a MediaPipe `.tflite`): a model that comes with only a SentencePiece `.model` file needs a
  `tokenizer.json` made from it.
- **Platforms tested:** Windows 11 (gnu toolchain) and Ubuntu x86_64 (WSL), with the enterprise edition
  and `--features litert`: the unit tests, the integration suite and examples 1, 2, 4 and 5. macOS is
  not tested.
- **LiteRT bindings come from a fork** ([ldoguin/litert-rs](https://github.com/ldoguin/litert-rs),
  tag `v0.2.1-cbl.1`): upstream 0.2.1 with the Windows bindings fixed for the MSVC-built runtime.
- **Running `cargo test` on Linux** with `--features litert` needs the libraries that `build.rs` stages in
  `target/debug/libs` on the library path: `LD_LIBRARY_PATH=$PWD/target/debug/libs cargo test --features litert`.

## Troubleshooting

See [TROUBLESHOOTING.md](TROUBLESHOOTING.md) for common issues and solutions.

## Contributing

1. Fork the repository
2. Create a feature branch
3. Make your changes
4. Add tests if applicable
5. Run the full test suite: `make test`
6. Submit a pull request

## License

Apache License 2.0, see the [LICENSE](LICENSE) file.

The Couchbase Lite libraries that the plugin links and bundles, and the Vector Search extension, are
separate downloads under their own licenses; the enterprise edition is under Couchbase's license
terms. They are not covered by this license.

## Support

- 📖 [Documentation](https://github.com/couchbaselabs/nu_plugin_cblite)
- 🐛 [Issues](https://github.com/couchbaselabs/nu_plugin_cblite/issues)
- 💬 [Discussions](https://github.com/couchbaselabs/nu_plugin_cblite/discussions)

---

**Note**: This plugin bundles Couchbase Lite native libraries for seamless deployment. The libraries are automatically copied to the output directory during build, making the binary completely self-contained and portable across different Linux systems.
