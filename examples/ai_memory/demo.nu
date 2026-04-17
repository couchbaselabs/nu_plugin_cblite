#!/usr/bin/env nu
# demo.nu — End-to-end walkthrough of the AI memory module
#
# Simulates a two-turn conversation with user "alice", demonstrating:
#   - session creation
#   - long-term fact storage and recall
#   - short-term turn tracking
#   - semantic cache miss → store → hit cycle
#
# Run:  nu demo.nu

use ai_memory.nu *

const DB_NAME = "ai_memory_demo"
const DB_PATH = "/tmp"
const USER    = "alice"

# ── Stubs — replace with real embedding model and LLM API calls ───────────────

# Deterministic pseudo-embedding for demo purposes (dim=4 for brevity).
# In production: call your embedding model (e.g. all-MiniLM-L6-v2).
def embed [text: string] {
    let seed = ($text | str length)
    [
        (($seed mod 10 | into float) / 10.0)
        ((($seed + 1) mod 10 | into float) / 10.0)
        ((($seed + 2) mod 10 | into float) / 10.0)
        ((($seed + 3) mod 10 | into float) / 10.0)
    ]
}

# Stub LLM call — replace with your actual API.
def llm [prompt: string] {
    $"[LLM response to: '($prompt | str substring 0..50)...']"
}

# ─────────────────────────────────────────────────────────────────────────────

print "=== AI Memory Demo ==="

# 1. Init
print "\n[1] Initialising memory store..."
memory init $DB_NAME $DB_PATH --reset | ignore
print "    done"

# 2. Session
print "\n[2] Creating session..."
let sess = (memory session new $DB_NAME $USER --meta {model: "gpt-4o"})
let sid  = $sess.session_id
print $"    session_id: ($sid)"

# 3. Long-term facts
print "\n[3] Storing long-term facts..."
memory fact store $DB_NAME $USER "location"          "Paris, France"      | ignore
memory fact store $DB_NAME $USER "language"          "French and English"  | ignore
memory fact store $DB_NAME $USER "preference.format" "bullet points"       --confidence 0.85 | ignore
memory fact store $DB_NAME $USER "occupation"        "software engineer"   --tags ["work" "tech"] | ignore
print "    4 facts stored"

# 4. Turn 1 — cache miss
print "\n[4] Turn 1: 'What is the capital of France?'"
let q1   = "What is the capital of France?"
let emb1 = (embed $q1)
let hit1 = (memory cache lookup $DB_NAME $emb1)

if ($hit1 | is-not-empty) {
    print $"    cache HIT  → ($hit1.response)"
} else {
    print "    cache MISS → calling LLM..."
    let ctx      = (memory fact as-context $DB_NAME $USER --query "location")
    let history  = (memory turn as-prompt $DB_NAME $sid)
    let prompt   = ([$ctx $history $"USER: ($q1)"] | str join "\n")
    let response = (llm $prompt)
    print $"    LLM → ($response)"

    memory turn add          $DB_NAME $sid $q1        --role "user"      | ignore
    memory turn add-response $DB_NAME $sid $response                     | ignore
    memory cache store       $DB_NAME $q1 $response $emb1 --ttl "7d"    | ignore
    memory cache index       $DB_NAME | ignore
    print "    response cached"
}

# 5. Turn 2 — same question, expect cache hit
print "\n[5] Turn 2: same question (expect cache hit)..."
let hit2 = (memory cache lookup $DB_NAME $emb1)
if ($hit2 | is-not-empty) {
    print $"    cache HIT  \(similarity=($hit2.similarity)\) → ($hit2.response)"
} else {
    print "    cache MISS \(unexpected — vector index may need more entries to train\)"
}

# 6. Turn 3 — different question
print "\n[6] Turn 3: 'What language does Alice speak?'"
let q2   = "What language does Alice speak?"
let emb2 = (embed $q2)
let hit3 = (memory cache lookup $DB_NAME $emb2)

if ($hit3 | is-not-empty) {
    print $"    cache HIT  → ($hit3.response)"
} else {
    print "    cache MISS → calling LLM..."
    let ctx2     = (memory fact as-context $DB_NAME $USER --query "language")
    let history2 = (memory turn as-prompt $DB_NAME $sid)
    let prompt2  = ([$ctx2 $history2 $"USER: ($q2)"] | str join "\n")
    let resp2    = (llm $prompt2)
    print $"    LLM → ($resp2)"
    memory turn add          $DB_NAME $sid $q2   --role "user" | ignore
    memory turn add-response $DB_NAME $sid $resp2              | ignore
    memory cache store       $DB_NAME $q2 $resp2 $emb2         | ignore
    memory cache index       $DB_NAME | ignore
}

# 7. Conversation window
print "\n[7] Conversation window:"
memory turn window $DB_NAME $sid | table

# 8. Fact recall
print "\n[8] Long-term facts (FTS: 'tech work'):"
memory fact recall $DB_NAME $USER --query "tech work" | table

# 9. Summary
print "\n[9] Memory summary:"
memory summary $DB_NAME $USER | table

# 10. Cache stats
print "\n[10] Cache stats:"
memory cache stats $DB_NAME | select total_entries total_hits | table

# 11. Export
let export_path = "/tmp/alice_memory.json"
print $"\n[11] Exporting to ($export_path)..."
memory export $DB_NAME $USER $export_path | ignore
print "    done"

print "\n=== Demo complete ==="
