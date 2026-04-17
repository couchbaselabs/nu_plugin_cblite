# ai_memory.nu — AI memory management module
#
# Three-tier memory architecture backed by CouchbaseLite via nu_plugin_cblite:
#
#   short_term   — recent conversation turns, TTL-expired (1 h), sliding window
#   long_term    — persistent user facts, FTS-indexed for recall
#   sem_cache    — vector similarity cache to avoid redundant LLM calls
#   sessions     — conversation session metadata
#
# Prerequisites:
#   plugin add nu_plugin_cblite
#   plugin use nu_plugin_cblite
#
# Usage:
#   use ai_memory.nu *
#   memory init "alice" "/tmp/ai_memory"

# ── Constants ─────────────────────────────────────────────────────────────────

const SCOPE         = "memory"
const COL_SHORT     = "short_term"
const COL_LONG      = "long_term"
const COL_CACHE     = "sem_cache"
const COL_SESSIONS  = "sessions"

const SHORT_TTL     = "1h"          # CouchbaseLite duration string
const SHORT_WINDOW  = 20            # max turns kept per session
const CACHE_THRESH  = 0.92          # cosine similarity threshold for a cache hit
const VECTOR_DIM    = 384           # embedding dimensions (e.g. all-MiniLM-L6-v2)

# ── Internal helpers ──────────────────────────────────────────────────────────

# ISO-8601 UTC timestamp
def _now [] { date now | format date "%Y-%m-%dT%H:%M:%SZ" }

# Short random suffix
def _rand_id [prefix: string] {
    let r = (random chars --length 8)
    $"($prefix)_($r)"
}

# Cosine similarity between two equal-length float lists
def _cosine [a: list<float>, b: list<float>] {
    let dot   = ($a | zip $b | each {|p| $p.0 * $p.1} | math sum)
    let mag_a = ($a | each {|x| $x * $x} | math sum | math sqrt)
    let mag_b = ($b | each {|x| $x * $x} | math sum | math sqrt)
    if ($mag_a == 0.0 or $mag_b == 0.0) { 0.0 } else { $dot / ($mag_a * $mag_b) }
}

# ── Initialisation ────────────────────────────────────────────────────────────

# Initialise the memory store for a named database.
# Creates the scope, all four collections, and required indexes.
# Safe to call repeatedly — existing collections and indexes are left intact.
#
# Parameters:
#   db_name  — logical name to register (e.g. "ai_memory")
#   db_path  — directory that will contain <db_name>.cblite2
#   --reset  — drop and recreate all collections (destructive)
export def "memory init" [
    db_name: string   # Logical database name
    db_path: string   # Directory path for the .cblite2 file
    --reset           # Drop all collections before recreating
] {
    cbm-env register cbl $db_name $db_path
    cbm-env use cbl $db_name

    if $reset {
        for col in [$COL_SHORT, $COL_LONG, $COL_CACHE, $COL_SESSIONS] {
            try { cbl collection delete $SCOPE $col }
        }
    }

    for col in [$COL_SHORT, $COL_LONG, $COL_CACHE, $COL_SESSIONS] {
        try { cbl collection create $SCOPE $col }
    }

    # Value index: fast session+turn lookups in short_term
    try {
        cbl index create idx_session_turn '[".session_id", ".turn_index"]' --scope $SCOPE --collection $COL_SHORT
    }

    # Value index: user+key lookups in long_term
    try {
        cbl index create idx_user_key '[".user_id", ".fact_key"]' --scope $SCOPE --collection $COL_LONG
    }

    # FTS index: keyword recall over facts
    try {
        cbl fts index create fts_facts ["content", "tags"] --scope $SCOPE --collection $COL_LONG
    }

    # FTS index: fallback text search in cache
    try {
        cbl fts index create fts_cache ["query_text"] --scope $SCOPE --collection $COL_CACHE
    }

    # Vector index: semantic similarity search in cache
    try {
        cbl vector index create vidx_cache embedding $VECTOR_DIM --distance cosine --scope $SCOPE --collection $COL_CACHE
    }

    {status: "ok", db_name: $db_name, db_path: $db_path}
}

# ── Sessions ──────────────────────────────────────────────────────────────────

# Start a new conversation session.
export def "memory session new" [
    db_name: string    # Database name (registered via memory init)
    user_id: string    # User identifier
    --meta: record     # Optional metadata (model, temperature, …)
] {
    cbm-env use cbl $db_name
    let id  = (_rand_id "sess")
    let ts  = (_now)
    let doc = {
        type:       "session"
        session_id: $id
        user_id:    $user_id
        created_at: $ts
        updated_at: $ts
        turn_count: 0
        meta:       ($meta | default {})
    }
    cbl doc insert $id $doc --scope $SCOPE --collection $COL_SESSIONS
    $doc
}

# Retrieve session metadata.
export def "memory session get" [
    db_name:    string  # Database name
    session_id: string  # Session ID
] {
    cbm-env use cbl $db_name
    cbl doc get $session_id --scope $SCOPE --collection $COL_SESSIONS
}

# List recent sessions for a user.
export def "memory session list" [
    db_name: string   # Database name
    user_id: string   # User identifier
    --limit: int      # Max results (default: 10)
] {
    cbm-env use cbl $db_name
    let lim = ($limit | default 10)
    cbl query $"
        SELECT s.session_id, s.user_id, s.created_at, s.turn_count
        FROM ($SCOPE).($COL_SESSIONS) AS s
        WHERE s.user_id = '($user_id)'
        ORDER BY s.created_at DESC
        LIMIT ($lim)
    "
}

# ── Short-term memory ─────────────────────────────────────────────────────────

# Add a turn to short-term memory.
# Automatically sets a TTL and enforces the sliding window.
export def "memory turn add" [
    db_name:    string  # Database name
    session_id: string  # Session ID
    content:    string  # Message text
    --role: string      # "user" | "assistant" | "system" (default: "user")
    --meta: record      # Optional metadata (tokens, latency_ms, …)
] {
    cbm-env use cbl $db_name
    let session   = (cbl doc get $session_id --scope $SCOPE --collection $COL_SESSIONS)
    let turn_idx  = $session.turn_count
    let turn_id   = $"($session_id)_t($turn_idx)"
    let ts        = (_now)
    let role_val  = ($role | default "user")

    let doc = {
        type:       "turn"
        session_id: $session_id
        turn_index: $turn_idx
        role:       $role_val
        content:    $content
        created_at: $ts
        meta:       ($meta | default {})
    }

    cbl doc insert $turn_id $doc --scope $SCOPE --collection $COL_SHORT
    cbl doc set-expiration $turn_id $SHORT_TTL --scope $SCOPE --collection $COL_SHORT

    # Update session turn count
    cbl doc upsert $session_id (
        $session | update turn_count ($turn_idx + 1) | update updated_at $ts
    ) --scope $SCOPE --collection $COL_SESSIONS

    # Enforce sliding window
    _prune_turns $db_name $session_id

    $doc
}

# Add an assistant response turn (shorthand).
export def "memory turn add-response" [
    db_name:    string  # Database name
    session_id: string  # Session ID
    content:    string  # Response text
    --meta: record
] {
    memory turn add $db_name $session_id $content --role "assistant" --meta $meta
}

# Retrieve the recent conversation window for a session.
export def "memory turn window" [
    db_name:    string  # Database name
    session_id: string  # Session ID
    --limit: int        # Max turns (default: SHORT_WINDOW)
] {
    cbm-env use cbl $db_name
    let lim = ($limit | default $SHORT_WINDOW)
    cbl query $"
        SELECT t.turn_index, t.role, t.content, t.created_at
        FROM ($SCOPE).($COL_SHORT) AS t
        WHERE t.session_id = '($session_id)'
        ORDER BY t.turn_index ASC
        LIMIT ($lim)
    "
}

# Format the conversation window as a prompt-ready string.
export def "memory turn as-prompt" [
    db_name:    string  # Database name
    session_id: string  # Session ID
    --limit: int        # Max turns
    --system: string    # Optional system prompt to prepend
] {
    let turns = (memory turn window $db_name $session_id --limit ($limit | default $SHORT_WINDOW))
    let body  = ($turns | each {|t|
        $"($t.role | str upcase): ($t.content)"
    } | str join "\n")

    let sys = ($system | default "")
    if ($sys | is-not-empty) { $"SYSTEM: ($sys)\n($body)" } else { $body }
}

# Remove oldest turns beyond the sliding window (internal).
def _prune_turns [db_name: string, session_id: string] {
    cbm-env use cbl $db_name
    let rows = (cbl query $"
        SELECT META().id AS doc_id, t.turn_index
        FROM ($SCOPE).($COL_SHORT) AS t
        WHERE t.session_id = '($session_id)'
        ORDER BY t.turn_index ASC
    ")
    let count = ($rows | length)
    if $count > $SHORT_WINDOW {
        let stale = ($rows | first ($count - $SHORT_WINDOW))
        for row in $stale {
            cbl doc remove $row.doc_id --scope $SCOPE --collection $COL_SHORT
        }
    }
}

# ── Long-term memory ──────────────────────────────────────────────────────────

# Store a persistent fact about a user (upsert — one record per user+key).
export def "memory fact store" [
    db_name: string      # Database name
    user_id: string      # User identifier
    key:     string      # Fact key (e.g. "location", "preference.language")
    value:   string      # Fact value
    --confidence: float  # 0.0–1.0 (default: 1.0)
    --source: string     # Provenance (default: "user_stated")
    --tags: list<string> # Tags for FTS
] {
    cbm-env use cbl $db_name
    let fact_id  = $"fact_($user_id)_($key | str replace --all '.' '_')"
    let ts       = (_now)
    let doc = {
        type:       "fact"
        user_id:    $user_id
        fact_key:   $key
        content:    $"($key): ($value)"
        value:      $value
        confidence: ($confidence | default 1.0)
        source:     ($source | default "user_stated")
        tags:       ($tags | default [] | str join " ")
        created_at: $ts
        updated_at: $ts
    }
    cbl doc upsert $fact_id $doc --scope $SCOPE --collection $COL_LONG
    $doc
}

# Retrieve a specific fact by key.
export def "memory fact get" [
    db_name: string  # Database name
    user_id: string  # User identifier
    key:     string  # Fact key
] {
    cbm-env use cbl $db_name
    let fact_id = $"fact_($user_id)_($key | str replace --all '.' '_')"
    try { cbl doc get $fact_id --scope $SCOPE --collection $COL_LONG } catch { null }
}

# Search long-term facts using full-text search.
# Falls back to a full scan when no query is given.
export def "memory fact recall" [
    db_name: string   # Database name
    user_id: string   # User identifier
    --query: string   # FTS query string
    --limit: int      # Max results (default: 15)
    --min-confidence: float  # Minimum confidence threshold (default: 0.0)
] {
    cbm-env use cbl $db_name
    let lim      = ($limit | default 15)
    let min_conf = ($min_confidence | default 0.0)

    if ($query | is-not-empty) {
        cbl fts search fts_facts $query --scope $SCOPE --collection $COL_LONG --limit $lim
        | where user_id == $user_id
        | where confidence >= $min_conf
        | select fact_key value confidence source updated_at
    } else {
        cbl query $"
            SELECT f.fact_key, f.value, f.confidence, f.source, f.updated_at
            FROM ($SCOPE).($COL_LONG) AS f
            WHERE f.user_id = '($user_id)'
              AND f.confidence >= ($min_conf)
            ORDER BY f.updated_at DESC
            LIMIT ($lim)
        "
    }
}

# Delete a fact.
export def "memory fact delete" [
    db_name: string  # Database name
    user_id: string  # User identifier
    key:     string  # Fact key
] {
    cbm-env use cbl $db_name
    let fact_id = $"fact_($user_id)_($key | str replace --all '.' '_')"
    cbl doc remove $fact_id --scope $SCOPE --collection $COL_LONG
}

# Format facts as a context block for prompt injection.
export def "memory fact as-context" [
    db_name: string   # Database name
    user_id: string   # User identifier
    --query: string   # Optional FTS filter
    --limit: int      # Max facts (default: 15)
] {
    let facts = (memory fact recall $db_name $user_id --query $query --limit ($limit | default 15))
    if ($facts | is-empty) { return "" }
    let lines = ($facts | each {|f| $"- ($f.fact_key): ($f.value)"} | str join "\n")
    $"Known facts about user:\n($lines)"
}

# ── Semantic cache ────────────────────────────────────────────────────────────

# Look up a cached LLM response by vector similarity.
# Returns the best matching record if similarity >= threshold, else null.
export def "memory cache lookup" [
    db_name:   string        # Database name
    query_vec: list<float>   # Query embedding
    --threshold: float       # Similarity threshold (default: CACHE_THRESH)
    --limit: int             # Candidates to retrieve (default: 5)
] {
    cbm-env use cbl $db_name
    let thresh = ($threshold | default $CACHE_THRESH)
    let lim    = ($limit | default 5)

    # cbl vector search takes the vector as a JSON string
    let vec_json = ($query_vec | to json --raw)

    let candidates = (
        cbl vector search $vec_json embedding $lim
            --index vidx_cache
            --distance cosine
            --scope $SCOPE
            --collection $COL_CACHE
    )

    if ($candidates | is-empty) { return null }

    # The plugin returns a distance; convert to similarity (1 - distance for cosine)
    # and filter by threshold
    let hits = ($candidates | each {|row|
        $row | insert similarity (1.0 - ($row.distance? | default 0.0))
    } | where similarity >= $thresh | sort-by similarity --reverse)

    if ($hits | is-empty) { return null }

    let best    = ($hits | first)
    let doc     = (cbl doc get $best.id --scope $SCOPE --collection $COL_CACHE)
    let updated = ($doc | update hit_count (($doc.hit_count? | default 0) + 1) | update last_hit_at (_now))
    cbl doc upsert $best.id $updated --scope $SCOPE --collection $COL_CACHE

    $best | merge {response: $doc.response, query_text: $doc.query_text}
}

# Store an LLM response in the semantic cache.
export def "memory cache store" [
    db_name:   string       # Database name
    query_text: string      # Original user query
    response:  string       # LLM response
    embedding: list<float>  # Query embedding vector
    --ttl: string           # Optional TTL (e.g. "7d", "24h")
    --meta: record          # Optional metadata (model, tokens, latency_ms)
] {
    cbm-env use cbl $db_name
    let cache_id = (_rand_id "cache")
    let ts       = (_now)
    let doc = {
        type:        "cache_entry"
        query_text:  $query_text
        response:    $response
        embedding:   $embedding
        created_at:  $ts
        hit_count:   0
        last_hit_at: null
        meta:        ($meta | default {})
    }
    cbl doc insert $cache_id $doc --scope $SCOPE --collection $COL_CACHE

    if ($ttl | is-not-empty) {
        cbl doc set-expiration $cache_id $ttl --scope $SCOPE --collection $COL_CACHE
    }

    $doc
}

# Feed stored embeddings into the lazy vector index.
# Must be called after inserting cache entries before vector search works.
export def "memory cache index" [
    db_name: string  # Database name
] {
    cbm-env use cbl $db_name

    # Retrieve pending entries (documents whose embedding hasn't been indexed yet)
    let pending = (cbl vector index pending vidx_cache --scope $SCOPE --collection $COL_CACHE)

    if ($pending | is-empty) { return {indexed: 0} }

    # Build {id, vector} records and feed them to the index
    let updates = ($pending | each {|row|
        let doc = (cbl doc get $row.id --scope $SCOPE --collection $COL_CACHE)
        {id: $row.id, vector: $doc.embedding}
    })

    $updates | cbl vector index update vidx_cache --scope $SCOPE --collection $COL_CACHE
    {indexed: ($updates | length)}
}

# Show cache statistics.
export def "memory cache stats" [db_name: string] {
    cbm-env use cbl $db_name

    let total = (cbl query $"SELECT COUNT(*) AS n FROM ($SCOPE).($COL_CACHE)" | get n | first)
    let hits  = (cbl query $"SELECT SUM(c.hit_count) AS h FROM ($SCOPE).($COL_CACHE) AS c" | get h | first)
    let top   = (cbl query $"
        SELECT c.query_text, c.hit_count, c.created_at
        FROM ($SCOPE).($COL_CACHE) AS c
        ORDER BY c.hit_count DESC
        LIMIT 5
    ")

    {total_entries: $total, total_hits: ($hits | default 0), top_queries: $top}
}

# Evict zero-hit cache entries older than N days.
export def "memory cache evict" [
    db_name: string    # Database name
    --older-than: int  # Days threshold (default: 7)
] {
    cbm-env use cbl $db_name
    let days   = ($older_than | default 7)
    let cutoff = (date now) - ($days * 24hr)
    let cutoff_iso = ($cutoff | format date "%Y-%m-%dT%H:%M:%SZ")

    let stale = (cbl query $"
        SELECT META().id AS doc_id
        FROM ($SCOPE).($COL_CACHE) AS c
        WHERE c.hit_count = 0
          AND c.created_at < '($cutoff_iso)'
    ")

    for row in $stale {
        cbl doc remove $row.doc_id --scope $SCOPE --collection $COL_CACHE
    }

    {evicted: ($stale | length), cutoff: $cutoff_iso}
}

# ── Summary & maintenance ─────────────────────────────────────────────────────

# Cross-tier memory summary for a user.
export def "memory summary" [
    db_name: string  # Database name
    user_id: string  # User identifier
] {
    cbm-env use cbl $db_name

    let facts = (cbl query $"
        SELECT COUNT(*) AS n FROM ($SCOPE).($COL_LONG) AS f WHERE f.user_id = '($user_id)'
    " | get n | first)

    let sessions = (cbl query $"
        SELECT COUNT(*) AS n FROM ($SCOPE).($COL_SESSIONS) AS s WHERE s.user_id = '($user_id)'
    " | get n | first)

    let turns = (cbl query $"
        SELECT COUNT(*) AS n
        FROM ($SCOPE).($COL_SHORT) AS t
        INNER JOIN ($SCOPE).($COL_SESSIONS) AS s ON t.session_id = s.session_id
        WHERE s.user_id = '($user_id)'
    " | get n | first)

    let cache = (memory cache stats $db_name)

    {
        user_id:       $user_id
        facts:         $facts
        sessions:      $sessions
        active_turns:  $turns
        cache_entries: $cache.total_entries
        cache_hits:    $cache.total_hits
    }
}

# Export all memory for a user to a JSON file.
export def "memory export" [
    db_name: string   # Database name
    user_id: string   # User identifier
    output:  string   # Output file path
] {
    cbm-env use cbl $db_name

    let facts    = (cbl query $"SELECT * FROM ($SCOPE).($COL_LONG) AS f WHERE f.user_id = '($user_id)'")
    let sessions = (cbl query $"SELECT * FROM ($SCOPE).($COL_SESSIONS) AS s WHERE s.user_id = '($user_id)'")

    {user_id: $user_id, exported_at: (_now), facts: $facts, sessions: $sessions}
    | to json
    | save --force $output

    {exported_to: $output, facts: ($facts | length), sessions: ($sessions | length)}
}
