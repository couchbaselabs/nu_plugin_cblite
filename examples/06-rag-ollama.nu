# Example 6: a RAG test with a small model served by Ollama.
#
# Does retrieval make a small LLM answer better? This stores a knowledge base in Couchbase Lite (each
# document with its embedding), then asks the same 8 questions two ways:
#
#   with RAG     the best documents of the knowledge base go into the prompt, as the model's only source
#   without RAG  the bare question
#
# The facts are about a made-up product ("Heron Sync"), so no model can know them: a right answer without
# RAG is luck, a right answer with RAG means retrieval found the document *and* the model used it. For
# every question the script checks whether the right document was retrieved, and whether the answer
# contains the expected value. It prints a table and a summary, and exits with an error if the accuracy
# with RAG is below RAG_MIN_ACCURACY (default 0.6), so it can run as a test.
#
# Needs the enterprise edition of the plugin and a running Ollama (https://ollama.com):
#
#   ollama pull llama3.2:1b
#   nu examples/06-rag-ollama.nu
#
# Options (environment variables):
#   OLLAMA_URL         default http://127.0.0.1:11434
#   OLLAMA_MODEL       default llama3.2:1b. Other small ones: qwen2.5:0.5b, gemma3:1b, smollm2:1.7b
#   RAG_MIN_ACCURACY   default 0.6
#   RAG_PASSAGES       how many documents go into the prompt (default 2)
#
# and, for the embeddings (see embeddings.nu: the offline stand-in finds shared words, not meaning):
#   EMBED_MODEL_FILE / EMBED_TOKENIZER   a local model run by the plugin, e.g. all-MiniLM-L6-v2 (ONNX)
#   EMBED_URL = http://127.0.0.1:11434/api/embeddings, EMBED_MODEL = all-minilm, EMBED_DIM = 384
#                                         an embedding model served by the same Ollama (ollama pull all-minilm)
#
#   nu examples/06-rag-ollama.nu --pull    downloads the model with Ollama first, if it isn't there
#
# The model answers with temperature 0 and a fixed seed, so a run can be repeated. Small models on a CPU
# are slow: expect some seconds per answer. The data goes to ./example-data/rag-ollama.

use ./embeddings.nu [embed-document embed-query setup]

def facts [] : nothing -> table {
    [
        {id: "sync", text: "Heron Sync pushes local changes to the cloud every 17 minutes by default."}
        {id: "mascot", text: "The Heron Sync mascot is a grey heron named Pierrot."}
        {id: "conflicts", text: "Heron Sync keeps conflicting revisions in a collection named quarantine for 9 days."}
        {id: "port", text: "The Heron Sync desktop client listens on port 7413 for connections from peers."}
        {id: "crypto", text: "Heron Sync encrypts a database with a key derived from the passphrase, using 210000 rounds."}
        {id: "support", text: "Support for Heron Sync is open on weekdays from 08:00 to 18:00 Paris time."}
        {id: "release", text: "The first public release of Heron Sync was version 0.9, in March 2021."}
        {id: "attachments", text: "Heron Sync compresses attachments larger than 64 kilobytes before sending them."}
    ]
}

# The question, the document that has the answer, and what a right answer contains (any of these).
def questions [] : nothing -> table {
    [
        {question: "How often does Heron Sync send my local changes to the cloud?", doc: "sync", expect: ["17"]}
        {question: "What is the name of the Heron Sync mascot?", doc: "mascot", expect: ["pierrot"]}
        {question: "Where do conflicting revisions go in Heron Sync, and for how long are they kept?", doc: "conflicts", expect: ["9 days", "nine days"]}
        {question: "Which port does the Heron Sync desktop client listen on?", doc: "port", expect: ["7413"]}
        {question: "How many rounds does the Heron Sync key derivation use?", doc: "crypto", expect: ["210000", "210,000", "210 000"]}
        {question: "When can I reach Heron Sync support?", doc: "support", expect: ["08:00", "8:00", "8 am", "8am", "8 a.m"]}
        {question: "Which version was the first public release of Heron Sync?", doc: "release", expect: ["0.9"]}
        {question: "From what size does Heron Sync compress attachments?", doc: "attachments", expect: ["64"]}
    ]
}

def dot [a: list<float>, b: list<float>] : nothing -> float {
    $a | zip $b | each { |p| $p.0 * $p.1 } | math sum
}

# One chat turn with Ollama: the answer and how long it took.
def chat [ollama: string, model: string, system: string, question: string] : nothing -> record {
    let start = (date now)
    let reply = (http post --content-type application/json --max-time 600sec $"($ollama)/api/chat" {
        model: $model
        stream: false
        options: {temperature: 0, seed: 7}
        messages: [{role: "system", content: $system}, {role: "user", content: $question}]
    })
    {text: ($reply.message.content | str trim), seconds: (((date now) - $start) / 1sec)}
}

def correct [answer: string, expect: list<string>] : nothing -> bool {
    let low = ($answer | str lowercase)
    $expect | any { |e| $low | str contains $e }
}

def main [
    --pull   # download the model with Ollama if it isn't there (a download of some hundred megabytes)
] {
    let ollama = ($env.OLLAMA_URL? | default "http://127.0.0.1:11434")
    let model = ($env.OLLAMA_MODEL? | default "llama3.2:1b")
    let min_accuracy = ($env.RAG_MIN_ACCURACY? | default "0.6" | into float)
    let passages = ($env.RAG_PASSAGES? | default "2" | into int)

    # 1. Ollama is there, with the model.
    let tags = try { http get --max-time 10sec $"($ollama)/api/tags" } catch {
        error make {msg: $"Can't reach Ollama at ($ollama): start it with `ollama serve`, or set OLLAMA_URL"}
    }
    let have = ($tags.models | get name)
    if not (($model in $have) or ($"($model):latest" in $have)) {
        if not $pull {
            error make {msg: $"Ollama doesn't have ($model): run `ollama pull ($model)`, or run this script with --pull. It has: ($have | str join ', ')"}
        }
        print $"Pulling ($model)..."
        http post --content-type application/json --max-time 3600sec $"($ollama)/api/pull" {model: $model, stream: false} | ignore
    }
    print $"Model: ($model) at ($ollama)"

    # 2. The knowledge base, in Couchbase Lite, with an embedding per document.
    setup
    let dir = "./example-data/rag-ollama"
    rm -rf $dir
    mkdir $dir
    cbm-env register cbl rag $dir | ignore
    cbm-env use cbl rag | ignore
    cbl collection create kb docs | ignore
    for f in (facts) {
        cbl doc upsert $f.id ($f | insert embedding (embed-document $f.text)) -s kb -c docs | ignore
    }
    print $"Knowledge base: (facts | length) documents\n"
    let docs = (cbl doc list -s kb -c docs | get docs)

    # 3. The questions, with and without retrieval.
    let rows = (questions | each { |q|
        let vector = (embed-query $q.question)
        let found = ($docs
            | each { |d| {id: $d.id, text: $d.text, score: (dot $vector $d.embedding)} }
            | sort-by --reverse score
            | first $passages)
        let context = ($found | each { |d| $"- ($d.text)" } | str join "\n")

        let with_rag = (chat $ollama $model $"Answer the question using only these documents. Be brief. If they don't say, answer \"I don't know\".\n\nDocuments:\n($context)" $q.question)
        let without = (chat $ollama $model "Answer the question. Be brief. If you don't know, answer \"I don't know\"." $q.question)
        print $"• ($q.question)"
        print $"    with RAG \(($with_rag.seconds | math round --precision 1)s\): ($with_rag.text | str substring 0..140)"
        print $"    without:  ($without.text | str substring 0..140)"
        {
            question: $q.question
            retrieved: ($found | get id | first)
            hit: (($found | get id) | any { |id| $id == $q.doc })
            "rag ok": (correct $with_rag.text $q.expect)
            "plain ok": (correct $without.text $q.expect)
            seconds: $with_rag.seconds
        }
    })
    cbm close | ignore
    rm -rf $dir

    # 4. The summary.
    let n = ($rows | length)
    let count = { |column| $rows | where { |r| ($r | get $column) } | length }
    let accuracy = ((do $count "rag ok") / $n)
    print ""
    print ($rows | select question hit 'rag ok' 'plain ok' | update question { |r| $r.question | str substring 0..48 })
    print $"\nRetrieval found the right document: (do $count 'hit')/($n)"
    print $"Right answers with RAG:    (do $count 'rag ok')/($n)"
    print $"Right answers without RAG: (do $count 'plain ok')/($n)"
    print $"Mean time per answer with RAG: ($rows | get seconds | math avg | math round --precision 1)s"
    if $accuracy < $min_accuracy {
        error make {msg: $"RAG accuracy ($accuracy | math round --precision 2) is below RAG_MIN_ACCURACY ($min_accuracy)"}
    }
    print $"\n(ansi green)OK(ansi reset): RAG accuracy ($accuracy | math round --precision 2) >= ($min_accuracy)"
}
