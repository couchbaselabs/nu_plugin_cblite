# Example 3: a chat backend for an LLM application, served with http-nu.
#
# Couchbase Lite is the storage layer of the app, in one local database:
#   rag.documentation  the knowledge base, with an embedding per document (vector index)
#   semcache.queries   a semantic cache: answers already given, found again by the *meaning* of the
#                      question (vector index), so a rephrased question skips the LLM
#   rag.conversations  the history of every chat session
#
#   POST /chat             {"session": "s1", "message": "..."} -> {"answer", "source", ...}
#   GET  /history/<session>   {"session", "messages": [{"role", "text", "at"}]}
#   GET  /stats            how many documents, cached answers and messages there are
#   GET  /                 a minimal page to try it
#
# Run it (enterprise edition of the plugin, the Couchbase Lite Vector Search extension, and http-nu
# 0.19 or later, which embeds the same nushell version as the plugin, 0.117):
#
#   $env.CBLITE_VECTOR_SEARCH_PATH = "C:/path/to/couchbase-lite-vector-search/bin"
#   http-nu --plugin path/to/nu_plugin_cbl.exe 127.0.0.1:3001 examples/03-chat-app/app.nu
#
# The embeddings and the "LLM" are stand-ins that work offline (see ../embeddings.nu). To use real
# ones, set EMBED_URL / EMBED_DIM (an Ollama-style embeddings endpoint) and LLM_URL / LLM_MODEL (an
# Ollama-style chat endpoint). The data goes to ./example-data/chat (CHAT_DATA), kept between runs.
#
# A question with no document closer than DOC_DISTANCE (cosine, default 0.75) is answered with
# "I can't find anything about this" (source "none") without calling the LLM. With MiniLM, on-topic
# questions land at 0.35-0.5 and off-topic ones at 0.93+; other embedders may need another value.

use ../embeddings.nu [embed-document embed-query dim llm setup]
use ../knowledge.nu [documents]

let ext = ($env.CBLITE_VECTOR_SEARCH_PATH? | default "")
if ($ext | is-empty) {
    error make {msg: "Set CBLITE_VECTOR_SEARCH_PATH to the directory that holds the Couchbase Lite Vector Search extension"}
}
let dir = ($env.CHAT_DATA? | default "./example-data/chat")
let doc_distance = ($env.DOC_DISTANCE? | default "0.75" | into float)  # how close a document must be to be used as context
let cache_distance = ($env.CACHE_DISTANCE? | default "0.4" | into float)  # how close a question must be to reuse an answer

# --- Setup (runs once, when the script loads) ---------------------------------------------------

setup   # loads the local embedder (ONNX or LiteRT) when EMBED_MODEL_FILE is set

mkdir $dir
cbm-env register cbl chat $dir | ignore
cbm-env use cbl chat | ignore
for sc in [[rag documentation] [rag conversations] [semcache queries]] {
    try { cbl collection create $sc.0 $sc.1 | ignore }   # already there after the first run
}
# a vector index on the embeddings, for the knowledge base and for the cache
for target in [[documentation rag docs_idx] [queries semcache cache_idx]] {
    cbl vector index create $target.2 embedding (dim) --distance cosine --centroids 2 --extension-path $ext -d chat --path $dir -s $target.1 -c $target.0 | ignore
}
if (cbl doc list -d chat --path $dir -s rag -c documentation | length) == 0 {
    for d in (documents) {
        cbl doc upsert $d.id ($d | insert embedding (embed-document $d.text)) -d chat --path $dir -s rag -c documentation | ignore
    }
}

# --- Helpers ------------------------------------------------------------------------------------

# The nearest documents of a collection to a vector: [{id, distance}] (best first).
def nearest [vector: list<float>, scope: string, collection: string, limit: int] : nothing -> list<record> {
    let found = (cbl vector search ($vector | to json -r) embedding $limit --distance cosine -d chat --path $dir -s $scope -c $collection)
    match ($found | describe | str replace --regex '<.*' '') {
        "string" => []          # "No results"
        "record" => [$found]    # a single result comes back as a record
        _ => $found
    }
}

# Answers a message: from the semantic cache when a similar question was asked before, otherwise
# from the LLM with the best documents of the knowledge base as context (and remembers the answer).
def answer [message: string] : nothing -> record {
    let vector = (embed-query $message)
    let cached = (nearest $vector semcache queries 1 | where distance < $cache_distance)
    if ($cached | is-not-empty) {
        let hit = ($cached | first)
        let entry = (cbl doc get $hit.id -d chat --path $dir -s semcache -c queries)
        return {answer: $entry.answer, source: "cache", matched_question: $entry.question, distance: ($hit.distance | math round --precision 3 | math abs)}
    }
    let passages = (nearest $vector rag documentation 2 | where distance < $doc_distance)
    if ($passages | is-empty) {
        # nothing close enough in the knowledge base: don't let the LLM make something up
        return {answer: "I can't find anything about this in my documentation.", source: "none", documents: []}
    }
    let texts = ($passages | each { |p| cbl doc get $p.id -d chat --path $dir -s rag -c documentation | get text })
    let reply = (llm $message $texts)
    let id = (random uuid)
    cbl doc upsert $id {id: $id, question: $message, answer: $reply, embedding: $vector} -d chat --path $dir -s semcache -c queries | ignore
    {answer: $reply, source: "llm", documents: ($passages | get id), distance: ($passages | first | get distance | math round --precision 3)}
}

def remember [session: string, role: string, text: string] {
    let id = (random uuid)
    cbl doc upsert $id {id: $id, session: $session, role: $role, text: $text, at: (date now | format date "%+")} -d chat --path $dir -s rag -c conversations | ignore
}

def json-error [status: int, message: string] {
    {error: $message} | metadata set { merge {'http.response': {status: $status}} }
}

let page = r#'<!doctype html>
<meta charset="utf-8"><title>Chat</title>
<style>body{font:16px system-ui;max-width:40rem;margin:2rem auto}#log div{margin:.5rem 0}small{color:#666}</style>
<h1>Chat</h1><div id="log"></div>
<form id="f"><input id="m" size="50" placeholder="Ask about Couchbase Lite" autofocus> <button>Send</button></form>
<script>
const session = "web-" + Math.random().toString(36).slice(2, 8), log = document.getElementById("log");
document.getElementById("f").onsubmit = async e => {
  e.preventDefault(); const m = document.getElementById("m"), text = m.value; m.value = "";
  log.insertAdjacentHTML("beforeend", "<div><b>You:</b> " + text.replace(/</g, "&lt;") + "</div>");
  const r = await (await fetch("/chat", {method: "POST", body: JSON.stringify({session, message: text})})).json();
  log.insertAdjacentHTML("beforeend", "<div><b>Bot:</b> " + (r.answer || r.error).replace(/</g, "&lt;") + " <small>(" + (r.source || "error") + ")</small></div>");
};
</script>'#

# --- The server ---------------------------------------------------------------------------------

{|req|
    match [$req.method $req.path] {
        ["GET" "/"] => $page
        ["GET" "/stats"] => {
            {
                documents: (cbl doc list -d chat --path $dir -s rag -c documentation | length)
                cached_answers: (cbl doc list -d chat --path $dir -s semcache -c queries | length)
                messages: (cbl doc list -d chat --path $dir -s rag -c conversations | length)
            }
        }
        ["POST" "/chat"] => {
            let body = ($in | from json)
            if ($body.session? | default "" | is-empty) or ($body.message? | default "" | is-empty) {
                json-error 400 "send {\"session\": \"...\", \"message\": \"...\"}"
            } else {
                let result = (answer $body.message)
                remember $body.session "user" $body.message
                remember $body.session "assistant" $result.answer
                $result
            }
        }
        ["GET" $path] if ($path | str starts-with "/history/") => {
            let session = ($path | str replace "/history/" "")
            let messages = (cbl doc list -d chat --path $dir -s rag -c conversations
                | get conversations
                | where session == $session
                | sort-by at
                | select role text at)
            {session: $session, messages: $messages}
        }
        _ => (json-error 404 "not found")
    }
}
