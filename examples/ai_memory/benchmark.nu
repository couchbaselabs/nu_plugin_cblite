#!/usr/bin/env nu
# benchmark.nu — Performance benchmarks for the AI memory module
#
# Measures throughput and latency for:
#   - Short-term turn insertion
#   - Long-term fact upsert
#   - FTS recall
#   - Semantic cache store
#   - Vector index update (batch)
#
# Run:  nu benchmark.nu

use ai_memory.nu *

const DB_NAME  = "ai_memory_bench"
const DB_PATH  = "/tmp"
const USER     = "bench_user"
const N_TURNS  = 100
const N_FACTS  = 200
const N_CACHE  = 50
const VEC_DIM  = 4   # small dim for speed; use 384 for real embeddings

def fake_embed [seed: int] {
    [
        (($seed mod 10 | into float) / 10.0)
        ((($seed + 1) mod 10 | into float) / 10.0)
        ((($seed + 2) mod 10 | into float) / 10.0)
        ((($seed + 3) mod 10 | into float) / 10.0)
    ]
}

# Run a closure N times and return timing stats.
def bench [label: string, n: int, body: closure]  {
    let t0  = (date now | into int)
    do $body
    let ms  = ((date now | into int) - $t0) / 1_000_000
    let per = if $n > 0 { ($ms / $n * 100 | math round) / 100.0 } else { 0.0 }
    print $"  ($label): ($ms) ms total  ($per) ms/op  [n=($n)]"
    {label: $label, total_ms: $ms, per_op_ms: $per, n: $n}
}

print "=== AI Memory Benchmark ==="

# Init
memory init $DB_NAME $DB_PATH --reset | ignore
let sess = (memory session new $DB_NAME $USER)
let sid  = $sess.session_id

print $"\nShort-term  (n=$N_TURNS turns):"
let r1 = (bench "turn insert" $N_TURNS {
    for i in 0..($N_TURNS - 1) {
        memory turn add $DB_NAME $sid $"Turn ($i): the quick brown fox" --role "user" | ignore
    }
})

print $"\nLong-term  (n=$N_FACTS facts):"
let r2 = (bench "fact upsert" $N_FACTS {
    for i in 0..($N_FACTS - 1) {
        memory fact store $DB_NAME $USER $"key_($i)" $"value ($i)" | ignore
    }
})

let r3 = (bench "fts recall ×10" 10 {
    for _ in 0..9 {
        memory fact recall $DB_NAME $USER --query "value" --limit 20 | ignore
    }
})

print $"\nSemantic cache  (n=$N_CACHE entries):"
let r4 = (bench "cache store" $N_CACHE {
    for i in 0..($N_CACHE - 1) {
        let emb = (fake_embed $i)
        memory cache store $DB_NAME $"query ($i)" $"response ($i)" $emb | ignore
    }
})

let r5 = (bench "vector index update" 1 {
    memory cache index $DB_NAME | ignore
})

let r6 = (bench "cache lookup ×10" 10 {
    for i in 0..9 {
        let emb = (fake_embed $i)
        memory cache lookup $DB_NAME $emb | ignore
    }
})

print "\n─── Summary ────────────────────────────────"
[$r1, $r2, $r3, $r4, $r5, $r6] | select label n total_ms per_op_ms | table
print "============================================"
