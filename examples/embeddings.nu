# Text -> vector helpers shared by the examples.
#
# Three ways to embed text, from the one that works anywhere to the real thing:
#
# 1. By default `embed` is a small offline embedder (a hashed bag of words): no model, no network. It
#    finds shared words, not meaning.
# 2. A local model, run by the plugin (`cbl embedder register`): set EMBED_MODEL_FILE to a
#    sentence-embedding model, and EMBED_TOKENIZER to its tokenizer.json. `setup` loads it.
#
#    - ONNX (every plugin build with the enterprise edition), for example all-MiniLM-L6-v2 (384 dimensions):
#
#        $env.EMBED_MODEL_FILE = "C:/models/all-MiniLM-L6-v2/model.onnx"
#        $env.EMBED_TOKENIZER = "C:/models/all-MiniLM-L6-v2/tokenizer.json"
#
#    - LiteRT (.tflite, a plugin built with --features litert), for example IBM's Granite embedding
#      (granite-embedding-311m-r2_wi8fc.tflite, 768 dimensions) or Google's EmbeddingGemma (gemma.tflite):
#
#        $env.EMBED_MODEL_FILE = "C:/models/granite/granite-embedding-311m-r2_wi8fc.tflite"
#        $env.EMBED_TOKENIZER = "C:/models/granite/tokenizer.json"
#
#      The MediaPipe BERT embedder carries its vocabulary: no EMBED_TOKENIZER for it.
#
#    Some models want a prefix on the text, one for questions and one for documents: EmbeddingGemma
#    uses "task: search result | query: " and "title: none | text: " (set EMBED_QUERY_PREFIX and
#    EMBED_DOCUMENT_PREFIX); e5 models use "query: " and "passage: ". `embed-query` and `embed-document`
#    add them; the examples use the first to embed a question and the second to embed what they store.
#
#    (EMBED_ONNX, the first name of EMBED_MODEL_FILE, still works.)
#
# 3. An embedding server: EMBED_URL, an Ollama-style endpoint (see `embed-remote`), with EMBED_DIM
#    the model's dimension and EMBED_MODEL its name.
#
# The vector indexes of the examples are created with `dim` dimensions, so it follows the model.
# The name the local embedder is loaded under (EMBEDDER, default "embedder").
def embedder-name [] : nothing -> string {
    $env.EMBEDDER? | default "embedder"
}

# The model file of the local embedder: EMBED_MODEL_FILE, or EMBED_ONNX.
def model-file [] : nothing -> string {
    $env.EMBED_MODEL_FILE? | default ($env.EMBED_ONNX? | default "")
}

# A local model is used when there is a model file, and a tokenizer unless the .tflite carries its own.
def uses-local-model [] : nothing -> bool {
    ((model-file) | is-not-empty) and (($env.EMBED_TOKENIZER? | default "" | is-not-empty) or ((model-file) | str ends-with ".tflite"))
}

# Loads the local embedder (ONNX or LiteRT) when EMBED_MODEL_FILE is set. Call it once, first.
#
# It also tells nushell not to stop the plugin when it is idle: nushell stops a plugin after 10 seconds
# without a call, and what a plugin holds in memory (the loaded embedder, the registered models) goes
# with it. An LLM that takes longer than that to answer, or a server waiting for requests, would find
# the embedder gone.
export def --env setup [] : nothing -> nothing {
    # (http-nu starts without a config: make one)
    $env.config = ($env.config? | default {} | upsert plugin_gc.plugins.cbl.enabled false)
    if (uses-local-model) {
        if ($env.EMBED_TOKENIZER? | default "" | is-empty) {
            cbl embedder register (embedder-name) --model (model-file) | ignore
        } else {
            cbl embedder register (embedder-name) --model (model-file) --tokenizer $env.EMBED_TOKENIZER | ignore
        }
    }
}

# A vector for a question, with the model's prefix for questions (EMBED_QUERY_PREFIX, none by default).
export def embed-query [text: string] : nothing -> list<float> {
    embed $"($env.EMBED_QUERY_PREFIX? | default '')($text)"
}

# A vector for a document to store, with the model's prefix for documents (EMBED_DOCUMENT_PREFIX).
export def embed-document [text: string] : nothing -> list<float> {
    embed $"($env.EMBED_DOCUMENT_PREFIX? | default '')($text)"
}

# Number of dimensions of the vectors `embed` returns.
export def dim [] : nothing -> int {
    if (uses-local-model) {
        return (cbl embedder list | where name == (embedder-name) | get dimension | first)
    }
    $env.EMBED_DIM? | default "128" | into int
}

def stop-words [] : nothing -> list<string> {
    [the an and or of to in on at is are was be do does did how what which when who with for from as by it its
     this that these those can could would should will i you we they he she my your our their there then than
     so if not no yes make makes made two one
    ]
}

# A vector for `text`: a unit vector, so cosine and dot distances agree.
export def embed [text: string] : nothing -> list<float> {
    if (uses-local-model) {
        return (cbl embed $text --model (embedder-name))
    }
    if ($env.EMBED_URL? | default "" | is-not-empty) {
        return (embed-remote $text)
    }
    let size = (dim)
    # words without the filler ones, cut to 4 letters so "sync" matches "synchronizes"
    let words = ($text | str lowercase | split words
        | where { |w| ($w | str length) > 1 and $w not-in (stop-words) }
        | each { |w| $w | str substring 0..3 })
    # each word lands in one of `size` buckets, with a sign taken from another part of its hash\n    # (the leading 1 keeps hex digits like "0b.." from being read as a binary literal; it doesn't change the value mod a power of two)
    let hits = ($words | each { |w|
        let h = ($w | hash sha256)
        {
            bucket: ((("1" + ($h | str substring 0..7)) | into int --radix 16) mod $size)
            sign: (if ((("1" + ($h | str substring 8..8)) | into int --radix 16) mod 2) == 0 { 1.0 } else { -1.0 })
        }
    })
    mut counts = (0..<$size | each { 0.0 })
    for hit in $hits {
        $counts = ($counts | update $hit.bucket { |x| $x + $hit.sign })
    }
    let norm = ($counts | each { |x| $x * $x } | math sum | math sqrt)
    if $norm == 0 { $counts } else { $counts | each { |x| $x / $norm } }
}

# A vector from an Ollama-style endpoint: POST {model, prompt} -> {embedding: [...]}
export def embed-remote [text: string] : nothing -> list<float> {
    http post --content-type application/json $env.EMBED_URL {
        model: ($env.EMBED_MODEL? | default "nomic-embed-text")
        prompt: $text
    } | get embedding
}

# An answer to `question` given `context` passages (and, optionally, the `history` of the conversation:
# [{role: "user" | "assistant", text}]). Without LLM_URL this is a stub that quotes the best passage,
# so the examples run offline. With LLM_URL a real model answers:
#   - an Ollama-style chat endpoint: LLM_URL = http://localhost:11434/api/chat, LLM_MODEL = llama3.2
#   - an OpenAI-compatible one (OpenAI, LM Studio, llama.cpp's server, vLLM...):
#     LLM_URL = http://localhost:1234/v1/chat/completions, LLM_MODEL = the model's name, and
#     LLM_API_KEY if the server wants one.
export def llm [question: string, context: list<string>, history: list = []] : nothing -> string {
    if ($env.LLM_URL? | default "" | is-empty) {
        return (if ($context | is-empty) {
            "[stub LLM] I have no documents about that."
        } else {
            $"[stub LLM] From the documents: ($context | first)"
        })
    }
    let passages = ($context | each { |c| $"- ($c)" } | str join "\n")
    let messages = ([{role: "system", content: $"Answer using only these documents:\n($passages)"}]
        | append ($history | each { |h| {role: $h.role, content: $h.text} })
        | append {role: "user", content: $question})
    let body = if ($env.LLM_URL | str ends-with "/chat/completions") {
        {model: ($env.LLM_MODEL? | default "gpt-4o-mini"), messages: $messages}
    } else {
        {model: ($env.LLM_MODEL? | default "llama3.2"), stream: false, messages: $messages}
    }
    let reply = if ($env.LLM_API_KEY? | default "" | is-not-empty) {
        http post --content-type application/json --headers [Authorization $"Bearer ($env.LLM_API_KEY)"] $env.LLM_URL $body
    } else {
        http post --content-type application/json $env.LLM_URL $body
    }
    if ($env.LLM_URL | str ends-with "/chat/completions") {
        $reply | get choices.0.message.content
    } else {
        $reply | get message.content
    }
}