# Examples: LLMs and the plugin

Couchbase Lite has no LLM inside, but it is a good local home for the data an LLM application uses.
Thirteen examples show thirteen ways, each runnable offline:

| | what it shows | needs |
|-|-|-|
| [01-semantic-search.nu](01-semantic-search.nu) | **Embeddings and vector search**, the retrieval half of RAG: a lazy vector index that you fill with embeddings | enterprise plugin, Vector Search extension |
| [02-prediction/triage.nu](02-prediction/triage.nu) | **A model inside a query**: an ONNX model called with `PREDICTION()` to sort and filter rows | enterprise plugin |
| [03-chat-app/app.nu](03-chat-app/app.nu) | **The storage layer of an LLM app**: a chat backend served with [http-nu](https://github.com/cablehead/http-nu), with a knowledge base, a semantic cache and the conversation history | enterprise plugin, Vector Search extension, http-nu |
| [04-embedding-benchmark.nu](04-embedding-benchmark.nu) | **A benchmark for embedding models**: recall, ranking quality, speed and size of the models you list in models.nuon (ONNX or LiteRT), against an offline baseline | enterprise plugin (--features litert for .tflite) |
| [05-a2a/agent.nu](05-a2a/agent.nu) | **An A2A agent** (Agent2Agent protocol 1.0): an agent card, JSON-RPC `SendMessage` / `GetTask` / `ListTasks` / `CancelTask`, an input-required multi-turn exchange; an embedding model routes each message to one of two skills and searches the knowledge base and the memory of the conversation, an LLM answers with the conversation as history; tasks, knowledge and memory live in Couchbase Lite, and the knowledge and the memory are searched with vector indexes; [client.nu](05-a2a/client.nu) talks to it | enterprise plugin, Vector Search extension, http-nu |
| [06-rag-ollama.nu](06-rag-ollama.nu) | **A RAG test with a small Ollama model**: 8 questions about a made-up product, answered with and without retrieval from a Couchbase Lite knowledge base; it checks retrieval and answers and fails below a minimum accuracy (works as a test) | enterprise plugin, Ollama (`ollama pull llama3.2:1b`) |
| [07-machine-telemetry/telemetry.nu](07-machine-telemetry/telemetry.nu) | **Edge telemetry**: a simulated publisher, a spool file as the buffer (what mosquitto_sub -c -q 1 or an OPC UA gateway would write), a reader that writes batches with cbl doc import, one query that averages each machine and asks an ONNX model for a failure risk with PREDICTION(), a cbl watch alert on risky machines, and a time to live on the readings | enterprise plugin |
| [08-watch/watch.nu](08-watch/watch.nu) | **Reacting to changes**: `cbl watch` on a collection, on a live query, and with a heartbeat, three watchers running as background jobs while documents are written | plugin |
| [09-building-energy/energy.nu](09-building-energy/energy.nu) | **Abnormal power draw in a building**: meter readings buffered in a spool file and written in batches, each meter's recent draw compared with its usual one, an ONNX model that scores the comparison (so a big meter and a small one need no separate thresholds), and a `cbl watch` alert on the anomalous ones; | enterprise plugin |
| [10-dashboard/dashboard.nu](10-dashboard/dashboard.nu) | **A live dashboard** served by http-nu and fed by a `cbl watch` live query over server-sent events: readings are posted, scored inside the query, and the page updates with no polling | enterprise plugin, http-nu 0.19 |
| [11-edge-agents/agents.nu](11-edge-agents/agents.nu) | **Edge agents in three warehouses** that sync over a local network only (TLS listeners, pinned certificates, a conflict closure): a risky SKU is requested, the site with the most spare stock wins the claim and ships | enterprise plugin |
| [12-agent-template/agent.nu](12-agent-template/agent.nu) | **A starting point for your own edge agent**: a single-site loop (simulated sensor, spool, one batch write, an aggregate query that calls a model, a task document, a `cbl watch` alert), with the parts to change marked | enterprise plugin |
| [13-tui/plant.nu](13-tui/plant.nu) | **A live terminal UI** with nushell's `tui` commands: two `cbl watch` live queries push into a machines table (current state, through a job mailbox and the `--refresh` hook) and an event log (only what changed, through `generate`); buttons write a fault flag the plant job reads. `--snapshot` paints it without a terminal; a [recording](../docs/tui-demo.mp4) | enterprise plugin, nushell 0.117 |

**Example 5 running:** a real run of the agent and its client with MiniLM and qwen2.5:7b, with the
client and agent code on screen, the output, and the agent's request log (2 min 20 s). The same
recording is also an [MP4](../docs/a2a-demo.mp4), smoother and sharper.

![The A2A example running: client and agent code, output and request log](../docs/a2a-demo.gif)

## Running them

Build and register the plugin with the enterprise edition (`cargo build --features enterprise`,
then `plugin add`), with nushell 0.117 (the version the plugin is built for). The Couchbase Lite
Vector Search extension is a separate download from
`https://packages.couchbase.com/releases/couchbase-lite-vector-search/`; unpack it and point to its
directory:

```nushell
$env.CBLITE_VECTOR_SEARCH_PATH = "C:/path/to/couchbase-lite-vector-search/bin"

nu examples/01-semantic-search.nu
nu examples/02-prediction/triage.nu
```

The examples keep their data in `./example-data` (relative to where you run them). Examples 1 and 2
delete their own folder when they start.

For the chat app, [http-nu](https://github.com/cablehead/http-nu) 0.19 or later embeds the same
nushell version as the plugin and can load it:

```nushell
http-nu --plugin path/to/nu_plugin_cbl.exe 127.0.0.1:3001 examples/03-chat-app/app.nu
```

```nushell
http post --content-type application/json http://127.0.0.1:3001/chat {session: "s1", message: "How do I keep two databases in sync?"}
# {answer: ..., source: "llm", documents: [...]}
http post --content-type application/json http://127.0.0.1:3001/chat {session: "s1", message: "How can I keep two databases in sync?"}
# {answer: ..., source: "cache", matched_question: ..., distance: 0.333}   <- no LLM call
http get http://127.0.0.1:3001/history/s1
```

## Using real models

The examples use stand-ins so they run anywhere. [embeddings.nu](embeddings.nu) is the one place to
change:

- **Embeddings**: a hashed bag of words by default, which finds shared words, not meaning. For real
  embeddings with no server, load a sentence-embedding model into the plugin: set `EMBED_MODEL_FILE`
  and `EMBED_TOKENIZER` to a model and its `tokenizer.json` (see `cbl embedder register`): an ONNX
  model such as all-MiniLM-L6-v2, or, with a plugin built with `--features litert`, a `.tflite` one
  such as IBM Granite or EmbeddingGemma (no tokenizer file for the MediaPipe BERT embedder, which
  carries its vocabulary). Models that want prefixes (EmbeddingGemma: `EMBED_QUERY_PREFIX="task: search
  result | query: "`, `EMBED_DOCUMENT_PREFIX="title: none | text: "`) get them from `EMBED_QUERY_PREFIX`
  and `EMBED_DOCUMENT_PREFIX`. Or set
  `EMBED_URL` (and `EMBED_MODEL`) to an Ollama-style embeddings endpoint, and `EMBED_DIM` to the
  model's dimension (the vector indexes are created with that many dimensions).
- **The LLM** in the chat app and the A2A agent: a stub that quotes the best document by default. Set
  `LLM_URL` (and `LLM_MODEL`) to an Ollama-style chat endpoint (`http://localhost:11434/api/chat`) or
  an OpenAI-compatible one (`.../v1/chat/completions`, with `LLM_API_KEY` if it needs one): LM Studio,
  llama.cpp's server and vLLM serve small local models that way. The A2A agent sends the earlier
  messages of the conversation along.
- **The ONNX model** of example 2: `02-prediction/make_model.py` writes a tiny model with nothing but
  the standard library. Export your own from your framework instead; the plugin passes the model the
  list of numbers under the `input` key and returns the first output as `.score`
  (`cbl prediction register <name> --onnx model.onnx --input-field ... --output-field ...`) or `--tflite model.tflite` (a LiteRT model, with a plugin built with `--features litert`; `make_tflite.py` writes the `.tflite` twin of the example model). `cbl model info <file>` shows what a model takes and gives, and `cbl prediction run <name> [..numbers..]` calls a registered model without a query.

## How the pieces fit

- A **vector index** (example 1, 3) answers "which stored items are closest to this vector". *Eager*
  indexes use a vector stored in the document; a *lazy* index asks you for the vectors (the text to
  embed comes from `cbl vector index pending`, the vectors go back with `cbl vector index update`),
  which keeps the embedding model outside the database.
- **`PREDICTION()`** (example 2) runs a model per row, inside the query. ONNX models run on the CPU,
  so they suit small models. An LLM belongs behind an inference server, called from your app.
- The **chat app** (example 3) shows the pattern around an LLM: retrieve context from a vector
  index (RAG), skip the LLM when a *semantically* similar question was already answered (the cache is
  a vector index too), and keep the conversation, all in one local database that can also sync.
