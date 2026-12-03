# Example 5: an A2A agent (Agent2Agent protocol), served with http-nu.
#
# A2A lets agents built by anyone talk to each other over HTTP: a client agent reads the *Agent Card*
# that a server agent publishes, then sends it messages with JSON-RPC and follows the resulting *task*.
# This is a small server agent, with Couchbase Lite as its memory:
#
#   agent.knowledge  what the agent knows (documents with an embedding, and a vector index)
#   agent.tasks      every A2A task, so GetTask / ListTasks / CancelTask still work after a restart,
#                    and a conversation (a contextId) survives restarts
#   agent.memory     every exchange with its embedding (and a vector index): the memory of the
#                    conversation
#
# It implements the JSON-RPC binding of A2A 1.0:
#
#   GET  /.well-known/agent-card.json    the Agent Card
#   POST /a2a                            JSON-RPC: SendMessage, GetTask, ListTasks, CancelTask
#
# Models at work (all of them optional, the example runs offline with stand-ins):
#   - an embedding model, run by the plugin (EMBED_MODEL_FILE, see ../embeddings.nu), does three jobs:
#     it *routes* a message to one of the agent's two skills by meaning (the skills' examples are
#     embedded once, at startup), it finds the passages of the knowledge base that answer a question
#     (`cbl vector search`, on a vector index), and it searches the memory of the conversation the same
#     way;
#   - an LLM (LLM_URL, Ollama-style or OpenAI-compatible) writes the answers from those passages and
#     from the earlier messages of the same conversation (the contextId).
#
# Two skills: answering questions about Couchbase Lite (retrieval, then the LLM), and recalling what
# was said earlier in the conversation ("What did I ask about replication?", from the memory, by
# meaning). A question of fewer than three words ("Which one?") puts the task in the input-required
# state: the client answers by sending another message with the task's id, which is the A2A way of a
# multi-turn exchange. Streaming and push
# notifications are not supported (the card says so, and those methods answer with the A2A
# "unsupported operation" error). There is no authentication: a real agent declares security schemes
# in its card.
#
# Run it (the enterprise edition of the plugin, the Couchbase Lite Vector Search extension, and http-nu
# 0.19 or later, which embeds the same nushell version as the plugin, 0.117), then talk to it with
# client.nu (or any A2A client):
#
#   $env.CBLITE_VECTOR_SEARCH_PATH = "C:/path/to/couchbase-lite-vector-search/bin"
#   http-nu --plugin path/to/nu_plugin_cbl.exe 127.0.0.1:3002 examples/05-a2a/agent.nu
#   nu examples/05-a2a/client.nu
#
# Embeddings and the "LLM" are the stand-ins of ../embeddings.nu (offline by default; EMBED_MODEL_FILE
# loads a real model, LLM_URL a real LLM). The data goes to ./example-data/a2a (A2A_DATA), kept between
# runs (delete it when you change the embedding model: the stored vectors and the indexes have its
# size). The URL in the card is A2A_URL (default http://127.0.0.1:3002).

use ../embeddings.nu [embed-document embed-query dim llm setup]
use ../knowledge.nu [documents]

let ext = ($env.CBLITE_VECTOR_SEARCH_PATH? | default "")
if ($ext | is-empty) {
    error make {msg: "Set CBLITE_VECTOR_SEARCH_PATH to the directory that holds the Couchbase Lite Vector Search extension"}
}
let dir = ($env.A2A_DATA? | default "./example-data/a2a")
let public_url = ($env.A2A_URL? | default "http://127.0.0.1:3002")

# --- Setup (runs once, when the script loads) ---------------------------------------------------

setup   # loads the local embedder (ONNX or LiteRT) when EMBED_MODEL_FILE is set

mkdir $dir
cbm-env register cbl a2a $dir | ignore
cbm-env use cbl a2a | ignore
for name in [knowledge tasks memory] {
    try { cbl collection create agent $name | ignore }   # already there after the first run
}
# a vector index on the embeddings, for the knowledge base and for the memory
for target in [[knowledge kb_idx] [memory memory_idx]] {
    cbl vector index create $target.1 embedding (dim) --distance cosine --centroids 2 --extension-path $ext -d a2a --path $dir -s agent -c $target.0 | ignore
}
if (cbl doc list -d a2a --path $dir -s agent -c knowledge | length) == 0 {
    for d in (documents) {
        cbl doc upsert $d.id ($d | insert embedding (embed-document $d.text)) -d a2a --path $dir -s agent -c knowledge | ignore
    }
}

# --- The agent ----------------------------------------------------------------------------------

# What the agent can do. The examples are what a message is compared with to choose the skill.
def skills [] : nothing -> list<record> {
    [
        {
            id: "couchbase-lite-questions"
            name: "Couchbase Lite questions"
            description: "Answers a question with the most relevant passages of its knowledge base, written up by an LLM when one is configured. A very short question gets a clarifying question back (input-required)."
            tags: ["couchbase-lite", "documentation", "rag"]
            examples: ["How do I keep two databases in sync?", "Which revision wins when two peers edit the same document?", "Can the data be encrypted?"]
        }
        {
            id: "conversation-recall"
            name: "Conversation recall"
            description: "Remembers the conversation (same contextId): finds, by meaning, what was asked and answered earlier."
            tags: ["memory", "conversation"]
            examples: ["What did I ask earlier?", "Remind me what you said about that before", "What was my previous question about?"]
        }
    ]
}

# The embeddings of the skills' examples, computed once, when the agent starts.
let skill_vectors = (skills | each { |s| {id: $s.id, vectors: ($s.examples | each { |e| embed-query $e })} })

def dot [a: list<float>, b: list<float>] : nothing -> float {
    $a | zip $b | each { |p| $p.0 * $p.1 } | math sum
}

# The nearest documents of a collection to a vector, by the vector index: [{id, distance}], best first.
def nearest [vector: list<float>, collection: string, limit: int] : nothing -> list<record> {
    let found = (cbl vector search ($vector | to json -r) embedding $limit --distance cosine -d a2a --path $dir -s agent -c $collection)
    match ($found | describe | str replace --regex '<.*' '') {
        "string" => []          # "No results"
        "record" => [$found]    # a single result comes back as a record
        _ => $found
    }
}

# The passages of the knowledge base closest to a question, best first.
def best-passages [question: string, limit: int] : nothing -> list<record> {
    nearest (embed-query $question) knowledge $limit
        | each { |hit|
            cbl doc get $hit.id -d a2a --path $dir -s agent -c knowledge | select id text | insert distance $hit.distance
        }
}

# The skill a message is for: the one whose examples are the closest to it, by meaning.
def route [text: string] : nothing -> string {
    let vector = (embed-query $text)
    $skill_vectors
        | each { |s| {id: $s.id, score: ($s.vectors | each { |v| dot $vector $v } | math max)} }
        | sort-by --reverse score
        | first
        | get id
}

# The exchanges of a conversation, oldest first.
def exchanges [context: string] : nothing -> list<record> {
    try { cbl doc list -d a2a --path $dir -s agent -c memory | get memory | where contextId == $context | sort-by at } catch { [] }
}

def now [] : nothing -> string {
    date now | date to-timezone UTC | format date "%Y-%m-%dT%H:%M:%SZ"
}

def text-of [message: record] : nothing -> string {
    $message.parts | each { |p| $p.text? | default "" } | str join " " | str trim
}

def agent-message [text: string, context: string, task: string] : nothing -> record {
    {messageId: (random uuid), role: "ROLE_AGENT", contextId: $context, taskId: $task, parts: [{text: $text}]}
}

def save-task [task: record] : nothing -> record {
    cbl doc upsert $task.id $task -d a2a --path $dir -s agent -c tasks | ignore
    $task
}

def load-task [id: string] : nothing -> any {
    try { cbl doc get $id -d a2a --path $dir -s agent -c tasks } catch { null }
}

def all-tasks [] : nothing -> list<record> {
    try { cbl doc list -d a2a --path $dir -s agent -c tasks | get tasks } catch { [] }
}

# A JSON-RPC error, with the codes of the A2A specification.
def fail [code: int, message: string] : nothing -> record {
    {error: {code: $code, message: $message}}
}

def terminal [state: string] : nothing -> bool {
    $state in [TASK_STATE_COMPLETED TASK_STATE_FAILED TASK_STATE_CANCELED TASK_STATE_REJECTED]
}

# SendMessage: a new task, or the answer to a task that asked for input.
def send-message [params: record] : nothing -> record {
    let message = ($params.message? | default null)
    if $message == null or ($message.messageId? | default "" | is-empty) or ($message.parts? | default [] | is-empty) {
        return (fail -32602 "Invalid params: a message needs a messageId and parts")
    }
    let text = (text-of $message)
    if ($text | is-empty) {
        return (fail -32005 "Content type not supported: this agent reads text parts")
    }

    let asked = ($message.taskId? | default "")
    let prior = if ($asked | is-empty) { null } else { load-task $asked }
    if ($asked | is-not-empty) {
        if $prior == null { return (fail -32001 "Task not found") }
        if $prior.status.state != "TASK_STATE_INPUT_REQUIRED" {
            return (fail -32602 $"Task ($asked) is ($prior.status.state): it doesn't take more messages")
        }
    }

    let task_id = if $prior == null { random uuid } else { $prior.id }
    let context = if $prior != null { $prior.contextId } else { $message.contextId? | default (random uuid) }
    let user = ($message | upsert contextId $context | upsert taskId $task_id)
    let history = (($prior.history? | default []) | append $user)
    # the question so far: what was asked before, and what the client added
    let question = if $prior == null { $text } else { $"($prior.metadata.question) ($text)" }

    # too little to go on: ask for more (the task stays open, waiting for input)
    if $prior == null and ($text | split words | length) < 3 {
        let ask = (agent-message "Could you give me more detail? Which Couchbase Lite topic do you mean?" $context $task_id)
        return {result: {task: (save-task {
            id: $task_id, contextId: $context
            status: {state: "TASK_STATE_INPUT_REQUIRED", timestamp: (now), message: $ask}
            history: ($history | append $ask)
            metadata: {question: $question}
        })}}
    }

    # which skill? (a follow-up to a question that was too short goes to the questions skill)
    let skill = if $prior == null { route $text } else { "couchbase-lite-questions" }
    let past = (exchanges $context)

    if $skill == "conversation-recall" {
        # the exchanges of this conversation closest to what is asked, by meaning
        # the index holds every conversation: take more neighbours than needed, keep this conversation's
        let found = if ($past | is-empty) { [] } else {
            nearest (embed-query $text) memory 20
                | each { |hit| cbl doc get $hit.id -d a2a --path $dir -s agent -c memory }
                | where contextId == $context
                | first 2
        }
        let reply = if ($found | is-empty) {
            "I don't remember anything in this conversation yet."
        } else {
            $found | each { |x| $"You asked: \"($x.question)\". I answered: ($x.answer)" } | str join "\n"
        }
        let answer = (agent-message $reply $context $task_id)
        return {result: {task: (save-task {
            id: $task_id, contextId: $context
            status: {state: "TASK_STATE_COMPLETED", timestamp: (now)}
            artifacts: [{artifactId: (random uuid), name: "recall", parts: [{text: $reply}]}]
            history: ($history | append $answer)
            metadata: {question: $question, skill: $skill}
        })}}
    }

    # retrieval, then the LLM, with the earlier exchanges of the conversation as its history
    let passages = (best-passages $question 2)
    let earlier = ($past | each { |x| [{role: "user", text: $x.question}, {role: "assistant", text: $x.answer}] } | flatten)
    let reply = (llm $question ($passages | get text) $earlier)
    let answer = (agent-message $reply $context $task_id)
    cbl doc upsert $task_id {
        id: $task_id, contextId: $context, question: $question, answer: $reply
        embedding: (embed-document $question), at: (now)
    } -d a2a --path $dir -s agent -c memory | ignore
    {result: {task: (save-task {
        id: $task_id, contextId: $context
        status: {state: "TASK_STATE_COMPLETED", timestamp: (now)}
        artifacts: [{artifactId: (random uuid), name: "answer", parts: [{text: $reply}]}]
        history: ($history | append $answer)
        metadata: {question: $question, skill: $skill, sources: ($passages | get id)}
    })}}
}

def get-task [params: record] : nothing -> record {
    let task = (load-task ($params.id? | default ""))
    if $task == null { fail -32001 "Task not found" } else { {result: {task: $task}} }
}

def list-tasks [params: record] : nothing -> record {
    let context = ($params.contextId? | default "")
    let state = ($params.status? | default "")
    let tasks = (all-tasks
        | where { |t| ($context | is-empty) or $t.contextId == $context }
        | where { |t| ($state | is-empty) or $t.status.state == $state }
        | sort-by --reverse { |t| $t.status.timestamp })
    {result: {tasks: $tasks, nextPageToken: "", pageSize: ($tasks | length), totalSize: ($tasks | length)}}
}

def cancel-task [params: record] : nothing -> record {
    let task = (load-task ($params.id? | default ""))
    if $task == null { return (fail -32001 "Task not found") }
    if (terminal $task.status.state) {
        return (fail -32002 $"Task can't be canceled: it is ($task.status.state)")
    }
    {result: {task: (save-task ($task | upsert status {state: "TASK_STATE_CANCELED", timestamp: (now)}))}}
}

def rpc [request: record] : nothing -> record {
    let outcome = match ($request.method? | default "") {
        "SendMessage" => (send-message ($request.params? | default {}))
        "GetTask" => (get-task ($request.params? | default {}))
        "ListTasks" => (list-tasks ($request.params? | default {}))
        "CancelTask" => (cancel-task ($request.params? | default {}))
        "SendStreamingMessage" | "SubscribeToTask" | "CreateTaskPushNotificationConfig" | "GetTaskPushNotificationConfig" | "ListTaskPushNotificationConfigs" | "DeleteTaskPushNotificationConfig" | "GetExtendedAgentCard" => (fail -32004 "Unsupported operation")
        _ => (fail -32601 "Method not found")
    }
    {jsonrpc: "2.0", id: ($request.id? | default null)} | merge $outcome
}

# The Agent Card: who the agent is, how to reach it and what it can do.
def card [] : nothing -> record {
    {
        name: "Couchbase Lite docs agent"
        description: "Answers questions about Couchbase Lite (replication, conflicts, vector search, encryption...) from a small knowledge base kept in a Couchbase Lite database."
        supportedInterfaces: [{url: $"($public_url)/a2a", protocolBinding: "JSONRPC", protocolVersion: "1.0"}]
        version: "1.0.0"
        capabilities: {streaming: false, pushNotifications: false}
        defaultInputModes: ["text/plain"]
        defaultOutputModes: ["text/plain"]
        skills: (skills)
    }
}

def json-error [status: int, message: string] {
    {error: $message} | metadata set { merge {'http.response': {status: $status}} }
}

# --- The server ---------------------------------------------------------------------------------

{|req|
    match [$req.method $req.path] {
        ["GET" "/.well-known/agent-card.json"] => (card)
        ["POST" "/a2a"] => {
            let raw = $in
            let body = (try { $raw | from json } catch { null })
            if $body == null or ($body | describe | str replace --regex '<.*' '') != "record" {
                {jsonrpc: "2.0", id: null, error: {code: -32700, message: "Parse error"}}
            } else {
                rpc $body
            }
        }
        _ => (json-error 404 "not found")
    }
}
