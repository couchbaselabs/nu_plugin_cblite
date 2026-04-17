# AI Memory Management — nu_plugin_cblite example

A three-tier memory backend for AI assistants, implemented as a Nushell module
on top of `nu_plugin_cblite`.

```
User input
    │
    ▼
[Semantic cache]  ──hit──▶  cached response
    │ miss
    ▼
[Short-term memory]   recent N turns, TTL-expired
    │
    ▼
[Long-term memory]    persistent facts, FTS-indexed
    │
    ▼
  LLM call  ──▶  response  ──▶  [store in cache]
```

## Memory tiers

| Tier | Collection | Mechanism |
|------|-----------|-----------|
| Short-term | `memory.short_term` | TTL (`1h`), sliding window (20 turns) |
| Long-term | `memory.long_term` | Permanent, FTS-indexed, one record per user+key |
| Semantic cache | `memory.sem_cache` | Lazy vector index, cosine similarity ≥ 0.92 |
| Sessions | `memory.sessions` | Conversation metadata |

## Prerequisites

```nushell
plugin add nu_plugin_cblite
plugin use nu_plugin_cblite
```

## Quick start

```nushell
use ai_memory.nu *

# Initialise (creates DB, scope, collections, indexes)
memory init "mydb" "/tmp"

# Start a session
let sess = (memory session new "mydb" "alice")
let sid  = $sess.session_id

# Store long-term facts
memory fact store "mydb" "alice" "location" "Paris"

# Add a turn
memory turn add "mydb" $sid "What is the capital of France?" --role "user"

# Check semantic cache before calling LLM
let hit = (memory cache lookup "mydb" $my_embedding)
if ($hit | is-not-empty) {
    print $hit.response
} else {
    let response = (my_llm_call ...)
    memory turn add-response "mydb" $sid $response
    memory cache store "mydb" "What is the capital of France?" $response $my_embedding
    memory cache index "mydb"   # feed embeddings into the lazy vector index
}

# Inject facts into a prompt
let context = (memory fact as-context "mydb" "alice" --query "location")

# Export memory
memory export "mydb" "alice" "/tmp/alice_memory.json"
```

## Files

| File | Purpose |
|------|---------|
| `ai_memory.nu` | Module — all exported `memory *` commands |
| `demo.nu` | Walkthrough script with stub LLM and embeddings |
| `benchmark.nu` | Throughput and latency measurements |

## Semantic cache notes

The vector index in CouchbaseLite is **lazy**: embeddings are stored in
documents but not indexed until you call `memory cache index`. Call it after
each batch of `memory cache store` operations, or on a schedule.

The `--threshold` on `memory cache lookup` defaults to `0.92` (cosine
similarity). Lower it to increase recall at the cost of precision.

## Command reference

```
memory init          <db_name> <db_path> [--reset]
memory session new   <db_name> <user_id> [--meta]
memory session get   <db_name> <session_id>
memory session list  <db_name> <user_id> [--limit]
memory turn add      <db_name> <session_id> <content> [--role] [--meta]
memory turn add-response <db_name> <session_id> <content> [--meta]
memory turn window   <db_name> <session_id> [--limit]
memory turn as-prompt <db_name> <session_id> [--limit] [--system]
memory fact store    <db_name> <user_id> <key> <value> [--confidence] [--source] [--tags]
memory fact get      <db_name> <user_id> <key>
memory fact recall   <db_name> <user_id> [--query] [--limit] [--min-confidence]
memory fact delete   <db_name> <user_id> <key>
memory fact as-context <db_name> <user_id> [--query] [--limit]
memory cache lookup  <db_name> <embedding> [--threshold] [--limit]
memory cache store   <db_name> <query_text> <response> <embedding> [--ttl] [--meta]
memory cache index   <db_name>
memory cache stats   <db_name>
memory cache evict   <db_name> [--older-than]
memory summary       <db_name> <user_id>
memory export        <db_name> <user_id> <output_path>
```
