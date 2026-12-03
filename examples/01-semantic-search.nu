# Example 1: semantic search with a lazy vector index (the retrieval half of RAG).
#
# A lazy vector index asks *you* for the vectors: the plugin lists the documents whose vector is
# missing (`cbl vector index pending`, with the indexed text), you compute embeddings with any model,
# and feed them back (`cbl vector index update`). Here the model is the offline embedder of
# embeddings.nu; point EMBED_URL at a real embedding model to use one (see that file).
#
# Needs the enterprise edition of the plugin and the Couchbase Lite Vector Search extension:
#
#   $env.CBLITE_VECTOR_SEARCH_PATH = "C:/path/to/couchbase-lite-vector-search/bin"
#   nu examples/01-semantic-search.nu
#
# It works in ./example-data/semantic-search (relative to where you run it) and starts by deleting it.

use ./embeddings.nu [embed-document embed-query dim setup]
use ./knowledge.nu [documents]

let ext = ($env.CBLITE_VECTOR_SEARCH_PATH? | default "")
if ($ext | is-empty) {
    error make {msg: "Set CBLITE_VECTOR_SEARCH_PATH to the directory that holds the Couchbase Lite Vector Search extension"}
}

setup   # loads the local embedder (ONNX or LiteRT) when EMBED_MODEL_FILE is set
let dir = "./example-data/semantic-search"
rm -rf $dir
mkdir $dir
cbm-env register cbl docs $dir | ignore

# 1. Some documents. Only the text is stored: the vectors live in the index.
let docs = (documents)
for d in $docs { cbl doc upsert $d.id $d -d docs --path $dir -s _default -c _default | ignore }
print $"(ansi green)1.(ansi reset) stored ($docs | length) documents"

# 2. A lazy vector index on the text. Cosine distance suits text embeddings.
cbl vector index create docs_idx text (dim) --lazy --distance cosine --centroids 2 --extension-path $ext -d docs --path $dir | ignore

# 3. Fill it: ask what is pending, compute the vectors, hand them back.
def fill-index [] {
    let pending = (cbl vector index pending docs_idx -d docs --path $dir)
    if ($pending | is-empty) { return 0 }
    $pending | each { |p| {id: $p.index, vector: (embed-document $p.value)} } | cbl vector index update docs_idx -d docs --path $dir | ignore
    $pending | length
}
print $"(ansi green)2.(ansi reset) computed (fill-index) embeddings"

# 4. Search: embed the question, ask for the nearest documents.
def search [question: string, --limit: int = 3] {
    cbl vector search (embed-query $question | to json -r) text $limit --distance cosine -d docs --path $dir
    | each { |hit|
        {
            id: $hit.id
            distance: ($hit.distance | math round --precision 3)
            text: (cbl doc get $hit.id -d docs --path $dir | get text)
        }
    }
}

for question in ["How do I make two databases stay in sync?", "Which revision wins when two peers edit the same document?"] {
    print $"\n(ansi green)Q:(ansi reset) ($question)"
    print (search $question)
}

# 5. The index stays up to date: a new document is pending until you embed it.
cbl doc upsert "attachments" {id: "attachments", text: "Attach images and files to documents as blobs, stored once even when several documents refer to them."} -d docs --path $dir -s _default -c _default | ignore
print $"\n(ansi green)3.(ansi reset) added a document: (cbl vector index pending docs_idx -d docs --path $dir | length) pending, embedding it..."
fill-index | ignore
print (search "attach a file to a document" --limit 1)

# 6. What a RAG application does next: put the best passages in the prompt of an LLM.
let question = "How can peers replicate directly?"
let passages = (search $question --limit 2 | get text)
print $"\n(ansi green)Prompt for an LLM:(ansi reset)"
print $"Answer using only these documents:\n($passages | each { |p| $'- ($p)' } | str join "\n")\n\nQuestion: ($question)"

cbm close | ignore
