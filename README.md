# Nushell Couchbase Lite Plugin

[![CI/CD Pipeline](https://github.com/couchbaselabs/nu_plugin_cblite/actions/workflows/ci.yml/badge.svg)](https://github.com/couchbaselabs/nu_plugin_cblite/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

A production-ready Nushell plugin for managing Couchbase Lite databases with native library bundling and comprehensive deployment support.

**New here?** [why.md](why.md) explains when to use it, when not to, and what you get.

## Features

- 🚀 **Self-contained binaries** with bundled native libraries
- 🐳 **Docker support** with multi-stage builds
- 🔄 **CI/CD integration** with GitHub Actions
- 📦 **Several ways to get it**: build from source, release archives (Linux), or the container image
- 🔒 **Non-root container** with the plugin's libraries registered for the linker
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

`Cargo.lock` is committed: build with `--locked` to get exactly its versions. The Couchbase Lite and
LiteRT bindings are git dependencies, pinned to a revision or a tag in `Cargo.toml`:

```toml
couchbase_lite = { git = "https://github.com/ldoguin/couchbase-lite-rust", rev = "aed8656", default-features = false }
litert = { git = "https://github.com/ldoguin/litert-rs", tag = "v0.2.1-cbl.1", optional = true }
```

Be careful with `cargo update -p <crate>`: it re-resolves the whole lockfile, and can pair `bindgen`
with the wrong `syn` so that it no longer compiles. Check with `cargo check --locked` before you
commit a changed `Cargo.lock`.

### 3. Containers

```bash
# The default build
docker build -t nu-plugin-cbl .

# Extra Cargo features, e.g. the enterprise build
docker build -t nu-plugin-cbl:enterprise --build-arg FEATURES=enterprise .
```

The image (Debian Bookworm, non-root user) holds the plugin in `/usr/local/bin/nu_plugin_cbl` and its
libraries in `/usr/local/lib/nu_plugin_cbl/`. A Nushell plugin runs under a Nushell host, so use the
image as a source to copy the plugin from:

```dockerfile
COPY --from=ghcr.io/couchbaselabs/nu_plugin_cblite:latest /usr/local/bin/nu_plugin_cbl /usr/local/bin/
COPY --from=ghcr.io/couchbaselabs/nu_plugin_cblite:latest /usr/local/lib/nu_plugin_cbl /usr/local/lib/nu_plugin_cbl
ENV LD_LIBRARY_PATH=/usr/local/lib/nu_plugin_cbl
```

CI pushes the image to the GitHub Container Registry on every push to `main`. The package's
visibility is a setting of the organization's package.

### 4. CI/CD

Three workflows in `.github/workflows/`:

- `tests.yml`: formatting, clippy and the unit tests; the Nushell integration suite; a Linux job with
  LiteRT, vector search and the examples; the acceptance and Sync Gateway suites against a Couchbase
  Server + Sync Gateway sandbox in Docker.
- `supply-chain.yml`: `cargo deny` and `cargo audit` (also every Monday). The advisories that were
  reviewed and accepted are listed, with the reason, in `deny.toml` and `.cargo/audit.toml`.
- `ci.yml`: builds the default and the enterprise release binaries, checks that each loads with the
  libraries it ships with, and builds and pushes the Docker image.

A newer push to a branch cancels the runs still going for the older one.
## Usage Examples

See [examples/](examples/README.md) for eleven runnable examples of using the plugin with LLM applications and edge data: semantic search with a vector index, a model called from a query with `PREDICTION()`, a chat backend served with http-nu, a benchmark of embedding models, an A2A (Agent2Agent) agent, a RAG test with a small Ollama model, and machine telemetry buffered, batch-written and scored by a model, a cbl watch example, abnormal power draw in a building, a live dashboard, and edge agents syncing over a local network.

### Basic Setup

```nushell
# Register your databases: the folder that holds the database (name.cblite2)
cbm-env register cbl users ./data
cbm-env register cbl products ./data

# List registered databases
cbm-env list

# Switch to a database
cbm-env use cbl users
```

### Document Operations

```nushell
# Create documents
cbl doc upsert user:alice {
  name: "Alice Johnson",
  email: "alice@example.com",
  age: 28,
  department: "Engineering",
  active: true
}

# Query documents
cbl query 'SELECT * FROM _ WHERE department = "Engineering"'

# Update documents
cbl doc upsert user:alice {
  age: 29,
  updated: (date now)
}
```

### Advanced Queries

```nushell
# A value from nushell: interpolate it into the query text
let min_age = 25
cbl query $"SELECT name FROM _ WHERE age > ($min_age)"

# Aggregation
cbl query 'SELECT department, COUNT(*) AS n FROM _ GROUP BY department'

# Arrays
cbl query 'SELECT name FROM _ WHERE ARRAY_CONTAINS(skills, "Rust")'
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

### Syncing with Sync Gateway

Recordings of real output against Sync Gateway 4.0.4 (enterprise), run in memory. In them Sync Gateway
listens on 14984 (public) and 14985 (admin), because 4984 and 4985 were taken on the recording machine.

**Push local documents, pull remote ones**: `cbl replication push` and `pull`, and `sga` to look at
the Sync Gateway side.

![Push and pull](docs/sg-push-pull.gif)

**Live two-way sync**: `cbl replication watch --continuous` streams a `document` event for each
document that is pushed or pulled, while one terminal writes locally and the other through Sync Gateway.

![Live sync](docs/sg-live-sync.gif)

**The same document edited on both sides**: `--conflict-resolver` takes `local`, `remote`, `newest` or
`delete` (or a closure, with `cbl replication watch`). With `local` the local version wins locally, and
a one-shot `cbl replication both` leaves Sync Gateway with its own version: one more sync pushes the
winner, as the last steps of the recording show.

![Conflicts](docs/sg-conflicts.gif)

Couchbase Lite 4.x needs **Sync Gateway 4.0 or later**. Against Sync Gateway 3.3.0 pulling worked but
every push was rejected with `HTTP 400 'Invalid revision ID'`: the new revision IDs (version vectors)
are not understood by 3.x.

To try it without a Couchbase Server, run Sync Gateway on an in-memory bucket. This config disables
the admin authentication, so use it for local experiments only:

```bash
cat > sg.json <<'EOF'
{
  "bootstrap": {"server": "walrus:"},
  "api": {
    "public_interface": ":4984",
    "admin_interface": "0.0.0.0:4985",
    "admin_interface_authentication": false,
    "metrics_interface_authentication": false
  }
}
EOF
docker run -d --name sg -p 4984:4984 -p 4985:4985 -v "$PWD/sg.json:/etc/sync_gateway/sg.json:ro" \
  couchbase/sync-gateway:4.0.4-enterprise /etc/sync_gateway/sg.json

# a database and a user (the data is lost when the container stops)
curl -X PUT http://127.0.0.1:4985/mobile/ -H 'Content-Type: application/json' \
  -d '{"bucket":"mobile","num_index_replicas":0}'
curl -X PUT http://127.0.0.1:4985/mobile/_user/testuser -H 'Content-Type: application/json' \
  -d '{"password":"testpass","admin_channels":["*"]}'
```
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

### Couchbase Capella App Services and Sync Gateway

The plugin generates commands from the App Services and Sync Gateway OpenAPI specs (in
`data/openapi/`). They have four prefixes: `apps` (App Services public API), `appsa` (App Services
admin API), `sg` (Sync Gateway public API) and `sga` (Sync Gateway admin API). List them with
`help commands | where name =~ '^appsa'`.

Each command takes the operation's arguments (usually the database, then a name or an id) and
connection flags: `--sync <name>` for a registered connection, or `--endpoint`, `--username` and
`--password` for a one-off call.

#### Registering connections

Connections are read from a `.cbm/config` file in the current folder, or from `~/.cbm/config`:
`[[syncs]]` for the public APIs and `[[admin_syncs]]` for the admin APIs.

```toml
version = 1

[[admin_syncs]]
identifier = "appservices"
endpoint = "https://your-apps.cloud.couchbase.com:4985"
username = "admin"
password = "secret"
```

```nushell
# Load the configuration (cbm init -c <folder> reads another one)
cbm init

appsa user get travel-sample user123 --sync appservices
appsa role get travel-sample admin --sync appservices
appsa metrics --sync appservices
```

#### Direct connection

```nushell
appsa user get travel-sample user123 \
  --endpoint https://your-apps.cloud.couchbase.com:4985 \
  --username admin \
  --password secret
```

#### Some of the App Services admin commands

| Command | What it does |
|---------|--------------|
| `appsa user get`, `appsa user upsert`, `appsa user delete` | read, create or update, and delete a user: `<db> <name>` |
| `appsa role get`, `appsa role list`, `appsa role upsert`, `appsa role delete` | the same for roles |
| `appsa session login`, `appsa session get`, `appsa session delete` | sessions |
| `appsa user logout all`, `appsa user logout current` | end a user's sessions |
| `appsa metrics` | system metrics |

`help <command>` shows the exact arguments of any of them.
## Development

### Prerequisites

- Rust 1.97.1 or later (the `nu-plugin` 0.117 crates need it)
- Nushell 0.117 (the version the plugin is built for; a plugin and its Nushell must match)
- System dependencies: `libssl-dev`, `pkg-config`, and `clang`/`libclang` (bindgen)
- Windows: the `x86_64-pc-windows-gnu` toolchain (MinGW). The MSVC target isn't supported yet: the
  `couchbase-lite-rust` crate has no libraries for it

### Development Setup

```bash
# Format, lint and unit tests
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features enterprise -- -D warnings
cargo test

# The Nushell integration suite: build the plugin, register it, run it
cargo build --features enterprise
nu -c 'plugin add ./target/debug/nu_plugin_cbl'
cd tests && nu cblite_integration_test.nu
```

`tests/cblite_acceptance_test.nu` and `tests/cblite_sg_test.nu` start a Couchbase Server + Sync Gateway
sandbox in Docker (`Sandbox_Dockerfile`), so Docker must be running.

### Project Structure

```
├── src/                 # Source code: commands/, ops/, embedder.rs, ...
├── openapi-macro/       # Macro that builds the Sync Gateway and App Services commands
├── data/openapi/        # The OpenAPI specs that macro reads
├── build.rs             # Build script: stages the native libraries next to the binary
├── tests/               # Unit-style Nushell suites (integration, acceptance, Sync Gateway)
├── examples/            # Runnable examples
├── docs/                # The recordings used in this README
├── Dockerfile           # Container image
├── Sandbox_Dockerfile   # Couchbase Server + Sync Gateway sandbox for the tests
├── deny.toml            # cargo-deny configuration (advisories, licences, sources)
└── .github/workflows/   # CI/CD pipelines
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
docker build -t nu-plugin-cbl .
```

See "Containers" above for how to copy the plugin out of the image.

### 3. Release Archives

Pushing a tag that starts with `v` (for example `v0.2.0`) makes CI build
`nu_plugin_cbl-linux-default.tar.gz` and `nu_plugin_cbl-linux-enterprise.tar.gz` (the binary, its
`libs/` and a `licenses/` folder with this plugin's licence and the one the Couchbase Lite library comes with) and a `checksums.txt`, and publish them as a GitHub release with generated notes. A tag with a
`-` in it, such as `v0.2.0-rc1`, makes a prerelease. The tag must match `version` in `Cargo.toml`
(without the `-rc1` part), or the job stops before building anything. The archives bundle the Couchbase
Lite enterprise library: see "Which build?" above.

```bash
git tag v0.2.0 && git push origin v0.2.0
```

The same tag also pushes the Docker image with the version tags (`0.2.0`, `0.2`).

### 4. CI/CD Deployment

The workflows automatically:
- run the tests on all pushes and pull requests (`tests.yml`);
- check the dependencies for known advisories and licences (`supply-chain.yml`);
- build the release binaries and check that each loads with its libraries (`ci.yml`);
- build the Docker image and push it to the GitHub Container Registry on `main` and on version tags;
- publish a GitHub release with the archives when a `v*` tag is pushed.
## Security Considerations

- **Non-root containers** for production deployment
- **Proper file permissions** (755 for binaries, 644 for configs)
- **Checksums** (`checksums.txt`) are generated with the release archives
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

### Writing readings in batches

Measured on the same machine with the release build, in a database on local disk (the first figure is
the best run, the second a slower one; yours will differ). `cbl doc import` writes a whole list in one
transaction; `cbl doc upsert` is one call, and one transaction, per document.

| what | time | rate |
|-|-|-|
| `cbl doc import`, 10,000 readings in one batch | 0.22 to 0.6 s | 17,000 to 46,000 docs/s |
| `cbl doc import`, 100 readings | 3 to 8 ms | 12,000 to 35,000 docs/s |
| `cbl doc upsert`, one reading per call | about 0.5 ms each | about 2,000 docs/s |
| `cbl doc set-expiration`, one document per call | 0.55 to 1.4 ms each | |
| an aggregate query (`AVG`, `MAX`, `GROUP BY`) over 11,000 readings | about 11 ms | |

So batch what comes in (a few hundred readings a second is nothing, ten thousand a second needs batches),
and give readings a time to live in a pass of their own rather than per reading as they arrive.
[examples/07-machine-telemetry](examples/07-machine-telemetry/telemetry.nu) does all of this: a spool
file buffers the readings (as `mosquitto_sub -c -q 1` would), a reader writes them in batches, one query
averages each machine's last 30 seconds and asks an ONNX model for a failure risk, and `cbl watch` raises
the alert.

![Machine telemetry](docs/telemetry.gif)

[examples/10-dashboard](examples/10-dashboard/dashboard.nu) serves a live dashboard for it with http-nu. A cbl watch --query over the scores is pushed to the browser as Server-Sent Events, so the page updates when a score changes, with no polling (--heartbeat lets the watcher notice that the browser has gone):

![Dashboard](docs/dashboard.png)

A [100-second recording](docs/dashboard-demo.mp4) of the dashboard while [feed.nu](examples/10-dashboard/feed.nu) sends readings: press-03 starts to overheat after 30 seconds and the banner appears when its risk crosses 0.5.
### Edge agents on a local network

[examples/11-edge-agents](examples/11-edge-agents/agents.nu) runs three warehouses with no internet: each has a database, a TLS and password listener (`cbl listener start-bg --tls --username --password`) and a small agent. They sync with each other directly (`cbl replication watch` with a pinned certificate), share a request board, and a closure resolves a double claim on the same request. The three sites run on localhost in the example; on a real network they would be three machines.

![Edge agents](docs/agents.gif)

A [narrated 2-minute walkthrough](docs/edge-agents-demo.mp4) explains each step (synthetic voice, with subtitles).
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
5. Run the checks: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` and `cargo test`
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
