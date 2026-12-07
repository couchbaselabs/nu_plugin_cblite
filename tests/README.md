# Tests

Three Nushell suites run the plugin against real Couchbase Lite databases, and against a real Sync
Gateway. The Rust unit tests are in `src/` and run with `cargo test`.

| Suite | File | Tests | Needs |
|---|---|---|---|
| Integration | `cblite_integration_test.nu` | 26 | the plugin, registered in Nushell |
| Acceptance | `cblite_acceptance_test.nu` | 5 | Docker: it starts a Couchbase Server and Sync Gateway sandbox |
| Sync Gateway | `cblite_sg_test.nu` | 2 | Docker, the same sandbox |

The other files are helpers: `test_utils.nu` (running a command and checking its result, `run_tests`),
`ctrf_reporter.nu` (the CTRF reports), `setup.nu` (starting and stopping the sandbox, built from
`../Sandbox_Dockerfile`) and `config` and `.cbm/config` (the Sync Gateway connections the suites load
with `cbm init`).

## Running them

You need Nushell 0.117 (the version the plugin is built for) and a build of the plugin, registered:

```bash
cargo build --features enterprise
nu -c 'plugin add ./target/debug/nu_plugin_cbl'

cd tests
nu cblite_integration_test.nu
nu cblite_acceptance_test.nu     # Docker must be running
nu cblite_sg_test.nu             # Docker must be running
```

A suite exits with a non-zero code when a test fails. `--only <test>` runs one test of the integration
or Sync Gateway suite, for example `nu cblite_integration_test.nu --only test_watch`.

### What the tests look for in the environment

- `CBLITE_VECTOR_SEARCH_PATH`: the folder with the Couchbase Lite Vector Search extension. Without it
  the vector index tests fail; set `CBLITE_SKIP_VECTOR=1` to skip the one in the acceptance suite.
- The embedding model tests (`test_embedder_models`) each run when their variable is set and are
  skipped when it is not: `CBLITE_ONNX_MINILM`, `CBLITE_TFLITE_EMBEDDER`, `CBLITE_TFLITE_GRANITE` and
  `CBLITE_TFLITE_GEMMA` name the folders or files. A variable that points at a missing file fails the
  test. The LiteRT ones also need a plugin built with `--features litert`. The header of the test in
  `cblite_integration_test.nu` lists what each expects.
- A client certificate check is skipped when `openssl` is not on the PATH.

## What they cover

The integration suite (in this order): plugin initialization, memory database creation, scopes and
collections, export of a database structure, import into a second database, deleting collections,
importing sample data, document operations, queries and indexes, closing the plugin, database
operations, document expiration, `cbl watch`, full-text search, blobs, the replication registry,
peer-to-peer listeners, standalone blobs, field encryption keys, value types, conflict resolvers,
secure listeners, vector indexes, embedders, embedding models and prediction models.

The acceptance suite: the replication stream (document events, then status events), a one-shot
replication that reaches Sync Gateway promptly, a vector index and its nearest neighbour, and a
predictive query. The Sync Gateway suite: replication with a user, and replication that survives the
sandbox being stopped and restarted.

## Files they create

Each suite works in a folder of its own (`test_data`, `test_data_acceptance`) and writes a CTRF report
(`ctrf-report.json`, `ctrf-report-acceptance.json`, `ctrf-report-sg.json`). None of these is tracked by
git. CI uploads the reports as artifacts and fails if the acceptance or Sync Gateway report is missing.

## In CI

`.github/workflows/tests.yml` runs the unit tests (with formatting and clippy), the integration suite,
a Linux job with LiteRT and the models, and the acceptance and Sync Gateway suites against the Docker
sandbox.
