# Why this plugin?

`nu_plugin_cbl` puts an embedded [Couchbase Lite](https://www.couchbase.com/products/lite/) database
inside [Nushell](https://www.nushell.sh/). You get a real database (documents, N1QL queries, indexes,
full-text and vector search, sync) as shell commands that read and write nushell tables. There is no
server to run: the database is a folder on disk, opened by the plugin.

This page says when that is a good idea, when it is not, and what you get. The commands themselves
are in the [README](README.md); the [examples](examples/README.md) run end to end.

## The short version

Use it when **the work is data in, data out**: tools produce JSON or CSV, a script reshapes it, you
want to store it, query it, search it, react to changes and maybe sync it to another machine, and no
person needs a screen in the middle. The users are operators, engineers and **agents**: things that
already live in a shell.

Do not use it when people need to look at something or touch something. A driver's proof-of-delivery,
a till, an inspector's checklist with photos: that is a mobile or web app. Couchbase Lite has SDKs for
those, and it is the same engine and the same sync protocol, so the two ends of a system can meet.

## When it fits

| Situation | Why the plugin helps |
|---|---|
| Output of CLI tools (`git`, `gh`, `kubectl`, `syft`, `trivy`, `docker`, `ffprobe`...) that you want to keep, query and compare over time | Nushell already turns that output into tables. `cbl doc import` stores a table in one batch, and `cbl query` asks questions across runs. |
| An **edge box** next to machines, in a plant room, in a warehouse, on a build server | It runs unattended, buffers data when the network is down, and syncs later. See [07](examples/07-machine-telemetry/telemetry.nu), [09](examples/09-building-energy/energy.nu), [11](examples/11-edge-agents/agents.nu). |
| **Offline first, then sync** | Replication to Sync Gateway or App Services, or directly between machines over a local network, with conflict resolution you control. |
| A small, local **model** next to the data | An ONNX or LiteRT model is called from a query with `PREDICTION()`, so you filter and rank on what the model says without exporting anything. |
| **Reacting to changes** without polling | `cbl watch` streams collection changes or the rows of a live query. A script, an alert or a dashboard sits on it. |
| **Memory and knowledge for an agent** | Documents, full-text search and vector search in one embedded file, with expiry and encryption. See [03](examples/03-chat-app/app.nu) and [05](examples/05-a2a/agent.nu). |
| Prototyping something that would later be an app | One script is faster than an app plus a backend, and the data model carries over to a real Couchbase Lite app. |

## When it does not fit

- **There are screens and non-technical users.** Build an app. The plugin has no UI toolkit; the
  dashboard in [example 10](examples/10-dashboard/dashboard.nu) is a small web page served by
  [http-nu](https://github.com/cablehead/http-nu), not a product front end.
- **Many processes need the same database file at once.** Couchbase Lite is an embedded database: one
  process owns a file. Share data between processes through sync (a listener and a replication), or
  put one process in front, as the examples do.
- **You need a large server database** with many concurrent clients, a cluster, or analytics over
  terabytes. That is Couchbase Server or Capella, which this plugin can sync with but does not replace.
- **You need heavy inference.** The models run on the CPU (`tract` for ONNX, LiteRT for `.tflite`). Tiny
  scorers and embedding models are fine; a large LLM belongs on an inference server.
- **A hard compliance claim.** The examples show techniques with simulated data. They are not
  certified products.

## What you get

**Databases and documents.** Create, copy, delete and maintain databases; scopes and collections;
`cbl doc upsert / insert / get / list / remove / import`; blobs; encryption at rest (`-k`); document
expiry (`cbl doc set-expiration`); schema export and import. Values keep their types: records and
lists are stored as real dictionaries and arrays, not as JSON text.

**Queries and indexes.** N1QL through `cbl query`, with value, array and full-text indexes. Results are
nushell tables, so the rest of the pipeline is ordinary nushell.

**Search.** Full-text search with `MATCH` and ranking (`cbl fts`). Vector search (`cbl vector`, with the
Couchbase Lite Vector Search extension) and local embedders (`cbl embed`, `cbl embedder`) so that text
becomes vectors on the machine.

**Models.** `cbl prediction register` makes an ONNX or LiteRT model callable as
`PREDICTION(name, {...})` in a query; `cbl prediction run` and `cbl model info` work without a query.

**Change streams.** `cbl watch` for collection changes and live queries, with `--max-events`,
`--timeout` and `--heartbeat`. Events are records (`change`, `results`, `error`, `overflow`,
`heartbeat`) that you filter and route with nushell.

**Sync.**
- To Sync Gateway or App Services: `cbl replication` and `cbl replication watch`, one-shot or
  continuous, with a conflict resolver (`local`, `remote`, `newest`, `delete`, or a closure that
  returns a winner or a merged document).
- Peer to peer: `cbl listener start-bg` serves collections to other machines, with TLS, a password or
  client certificates; peers pin the certificate. `cbl replication-db` syncs two local databases.
- Several machines on a local network can sync with no internet and no central server
  ([example 11](examples/11-edge-agents/agents.nu)).

**Operations.** Contexts (`cbm-env`) to keep several databases and sync targets by name, and an
App Services REST integration for users, roles and metrics. Builds are self-contained: the native
library travels with the binary, and there is a container image.

## What it costs, honestly

- **It is one process's database.** See above: share through sync, not through the file.
- **Nushell stops idle plugins** after 10 seconds, and what the plugin held in memory (registered
  models, loaded embedders) goes with it. Turn it off for this plugin, or register again before use, as
  the examples do.
- **Some features need the enterprise build and extra downloads:** listeners, `replication-db`,
  vector search (a separate extension), embedders and models.
- **Measured speed.** On the author's Windows machine with a release build: `cbl doc import` writes
  roughly 17,000 to 46,000 small documents per second in one batch, against about 2,000 per second one
  call at a time; an aggregate query over 11,000 documents took about 11 ms. Embedding models and their
  speed are in the README's Performance section. Your hardware and data will differ, so measure.
- **Tested on Windows.** Linux and macOS builds are supported by the project's CI and Docker image, but
  the examples and the real Sync Gateway interaction have mostly been exercised on Windows.
- **A Couchbase Lite 4.1.3 quirk.** A `PREDICTION()` whose inputs are windowed aggregates
  (`AVG(CASE ...)`) hung a query during testing; [example 9](examples/09-building-energy/energy.nu)
  works around it.

## Building one with an AI agent

The edge-agent skill for coding agents (Claude Code) lives in its own repository, so that it can change without a plugin release. It interviews you, starts from [examples/12-agent-template](examples/12-agent-template/agent.nu) and the closest example, and checks the result against the pitfalls found while building the examples.

## Which example to start with

| You want to see | Start with |
|---|---|
| A model inside a query | [02-prediction](examples/02-prediction/triage.nu) |
| Reacting to changes | [08-watch](examples/08-watch/watch.nu) |
| Buffered sensor data, batch writes, a model and an alert | [07-machine-telemetry](examples/07-machine-telemetry/telemetry.nu) |
| A live dashboard fed by a live query | [10-dashboard](examples/10-dashboard/dashboard.nu) |
| Several sites syncing with no internet, and a conflict resolved | [11-edge-agents](examples/11-edge-agents/agents.nu) |
| Memory and retrieval for an agent | [03-chat-app](examples/03-chat-app/app.nu), [05-a2a](examples/05-a2a/agent.nu) |

## One picture

Mobile and web apps (Couchbase Lite SDKs) capture and show. Nushell scripts with this plugin, on
gateways, build servers and edge boxes, ingest, score, alert and report. Both sync through the same
protocol, to Sync Gateway or App Services, or to each other.
