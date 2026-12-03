# Example 4: a benchmark for embedding models.
#
# Which model should a retrieval app use? This loads each model of a list into the plugin
# (`cbl embedder register`: ONNX, or LiteRT .tflite with a plugin built with --features litert), embeds
# a small labelled set (12 documents, 18 questions that paraphrase them, so shared words don't help)
# and prints, for every model:
#
#   recall@1   questions whose right document comes first
#   recall@3   ... among the first three
#   mrr        mean reciprocal rank of the right document (1.0 is perfect)
#   ms/text    time to embed one text, on this machine
#   load s     time to load the model
#   dim        the vectors' size (what a vector index needs)
#   spread     mean score of the right document minus the mean score of the others: how sharply the model
#              separates (some models score everything high, like the MediaPipe BERT embedder)
#
# The models come from a file, by default models.nuon next to this script (see models.example.nuon):
#
#   [{name: "minilm", model: "C:/models/minilm/model.onnx", tokenizer: "C:/models/minilm/tokenizer.json"},
#    {name: "gemma", model: "C:/models/gemma/gemma.tflite", tokenizer: "C:/models/gemma/tokenizer.json",
#     query_prefix: "task: search result | query: ", document_prefix: "title: none | text: "}]
#
# A model whose files are missing, or that this build of the plugin can't run, is skipped with a note.
# The offline hashed bag of words of embeddings.nu is always in the table as the baseline.
#
#   nu examples/04-embedding-benchmark.nu
#   nu examples/04-embedding-benchmark.nu --models ./my-models.nuon
#
# Needs the enterprise edition of the plugin. It doesn't need a database or the Vector Search extension:
# with this few documents the scores are plain dot products (the vectors are unit vectors).

use ./embeddings.nu [embed]

const here = (path self .)

def documents [] : nothing -> table {
    [
        {id: "sync", text: "Replication synchronizes a database with another peer or with Sync Gateway, pushing and pulling changes."}
        {id: "encryption", text: "A database can be encrypted with a key, and sensitive properties can be encrypted during replication."}
        {id: "conflicts", text: "A conflict happens when a document changed on both sides; a resolver decides which revision to keep."}
        {id: "p2p", text: "A listener lets peers replicate directly with each other over a WebSocket, secured with TLS."}
        {id: "query", text: "Queries use SQL++ syntax with indexes to find documents quickly, and can join collections."}
        {id: "vector", text: "A vector index finds the documents whose embeddings are closest to the embedding of a question."}
        {id: "blobs", text: "Large binary content such as images is stored as a blob attached to a document, outside its JSON."}
        {id: "expiry", text: "A document can be given a time after which it is purged automatically, without being deleted by hand."}
        {id: "collections", text: "Documents are organized in collections, which belong to scopes, inside one database file."}
        {id: "fts", text: "Full text search ranks documents by the words they contain, with stemming and language support."}
        {id: "prediction", text: "A machine learning model can be called from a query to compute a value for every row."}
        {id: "backup", text: "A database can be copied to a single file to back it up or to ship a prepared dataset with an app."}
    ]
}

# [question, id of the right document]
def questions [] : nothing -> table {
    [
        ["How do I keep two databases in sync?", "sync"]
        ["Can my changes reach the cloud backend?", "sync"]
        ["How do I protect data on a lost phone?", "encryption"]
        ["Can some fields be hidden even from the server?", "encryption"]
        ["Which version wins when two people edit the same record?", "conflicts"]
        ["What happens if the same item is changed on two devices?", "conflicts"]
        ["How can two phones exchange data without a server?", "p2p"]
        ["Can a device accept connections from others nearby?", "p2p"]
        ["How do I look up records fast with a SQL-like language?", "query"]
        ["Is there a way to search by meaning instead of keywords?", "vector"]
        ["Where do pictures go?", "blobs"]
        ["How can I attach a PDF to a record?", "blobs"]
        ["How do I make old records disappear on their own?", "expiry"]
        ["How are tables grouped in the database?", "collections"]
        ["How do I search for words inside text fields?", "fts"]
        ["Can I score each row with a trained model?", "prediction"]
        ["How do I ship a pre-filled database inside my app?", "backup"]
        ["How do I make a snapshot of my data?", "backup"]
    ] | each { |q| {question: $q.0, id: $q.1} }
}

# Embeds the texts, with a prefix, and says how long it took.
def embed-all [texts: list<string>, prefix: string, one: closure] : nothing -> record {
    let start = (date now)
    let vectors = ($texts | each { |t| do $one $"($prefix)($t)" })
    {vectors: $vectors, ms: ((((date now) - $start) / 1sec) * 1000 / ($texts | length))}
}

def dot [a: list<float>, b: list<float>] : nothing -> float {
    $a | zip $b | each { |p| $p.0 * $p.1 } | math sum
}

# The scores of one model on the labelled set.
def evaluate [one: closure, query_prefix: string, document_prefix: string] : nothing -> record {
    let docs = (documents)
    let qs = (questions)
    let d = (embed-all ($docs | get text) $document_prefix $one)
    let q = (embed-all ($qs | get question) $query_prefix $one)

    let results = $qs | enumerate | each { |row|
        let scores = $d.vectors | each { |v| dot ($q.vectors | get $row.index) $v }
        # rank of the right document: how many documents score above it, plus one
        let right = ($docs | get id | enumerate | where item == $row.item.id | get index | first)
        let right_score = ($scores | get $right)
        {
            rank: (($scores | where { |s| $s > $right_score } | length) + 1)
            right: $right_score
            others: (($scores | enumerate | where index != $right | get item | math avg))
        }
    }
    let n = ($results | length)
    {
        recall1: (($results | where rank == 1 | length) / $n)
        recall3: (($results | where rank <= 3 | length) / $n)
        mrr: ($results | each { |r| 1.0 / $r.rank } | math avg)
        ms: (($d.ms + $q.ms) / 2)
        spread: (($results | get right | math avg) - ($results | get others | math avg))
        dim: ($d.vectors | first | length)
    }
}

def row [name: string, scores: record, load: duration] : nothing -> record {
    {
        model: $name
        recall1: ($scores.recall1 | math round --precision 2)
        recall3: ($scores.recall3 | math round --precision 2)
        mrr: ($scores.mrr | math round --precision 3)
        "ms/text": ($scores.ms | math round --precision 1)
        "load s": (($load / 1sec) | math round --precision 1)
        dim: $scores.dim
        spread: ($scores.spread | math round --precision 2)
    }
}

def main [
    --models: path   # a nuon file listing the models (default: models.nuon next to this script)
] {
    let file = ($models | default ($here | path join "models.nuon"))
    let list = if ($file | path exists) {
        open $file
    } else {
        print $"No models file \(($file)\): only the offline baseline. See models.example.nuon."
        []
    }

    # the baseline: the offline embedder, whatever the environment says
    let start = (date now)
    let baseline = (with-env {EMBED_MODEL_FILE: "", EMBED_ONNX: "", EMBED_TOKENIZER: "", EMBED_URL: ""} {
        evaluate {|text| embed $text} "" ""
    })
    mut rows = [(row "offline (hashed words)" $baseline 0sec)]

    for m in $list {
        let name = ($m.name? | default ($m.model | path basename))
        if not ($m.model | path exists) {
            print $"⏭️  ($name): ($m.model) not found"
            continue
        }
        let id = $"bench-($name)"
        let started = (date now)
        let loaded = try {
            if ($m.tokenizer? | default "" | is-empty) {
                cbl embedder register $id --model $m.model
            } else {
                cbl embedder register $id --model $m.model --tokenizer $m.tokenizer
            }
        } catch { |e| {failed: ($e.msg + " " + $e.debug)} }
        if "failed" in ($loaded | columns) {
            let why = if ($loaded.failed | str contains "--features litert") { "this plugin is built without the litert feature" } else { $loaded.failed }
            print $"⏭️  ($name): ($why)"
            continue
        }
        let load = ((date now) - $started)
        let scores = (evaluate {|text| cbl embed $text --model $id} ($m.query_prefix? | default "") ($m.document_prefix? | default ""))
        cbl embedder unregister $id | ignore
        $rows = ($rows | append (row $name $scores $load))
    }

    print ""
    print ($rows | sort-by --reverse mrr)
    print "\nrecall@1 and mrr: higher is better; ms/text and load s: lower is better; spread: how far apart the right and the other documents score."
}
