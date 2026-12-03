# Example 5, the other side: an A2A client that talks to agent.nu (or to any A2A 1.0 agent with the
# JSON-RPC binding). Start the agent first (see agent.nu), then:
#
#   nu examples/05-a2a/client.nu
#   A2A_AGENT=http://127.0.0.1:3002 nu examples/05-a2a/client.nu
#
# It doesn't need the plugin: A2A is plain HTTP and JSON.

let base = ($env.A2A_AGENT? | default "http://127.0.0.1:3002")

# One JSON-RPC call to the agent's endpoint: the response, with `result` or `error`.
def call [endpoint: string, method: string, params: record] : nothing -> record {
    http post --content-type application/json $endpoint {jsonrpc: "2.0", id: (random uuid), method: $method, params: $params}
}

def user-message [text: string, extra: record = {}] : nothing -> record {
    {message: ({messageId: (random uuid), role: "ROLE_USER", parts: [{text: $text}]} | merge $extra)}
}

# What a task says: its answer (artifacts), or what the agent asks (status message).
def say [task: record] : nothing -> string {
    let from_artifacts = ($task.artifacts? | default [] | each { |a| $a.parts | get text } | flatten)
    if ($from_artifacts | is-not-empty) { return ($from_artifacts | str join "\n") }
    $task.status.message?.parts? | default [] | get text | str join "\n"
}

def show [task: record] {
    print $"  task ($task.id | str substring 0..7)  context ($task.contextId | str substring 0..7)  ($task.status.state)"
    print $"  (say $task)"
}

# 1. Discovery: the Agent Card says who the agent is and where its JSON-RPC endpoint is.
let card = (http get $"($base)/.well-known/agent-card.json")
let endpoint = ($card.supportedInterfaces | where protocolBinding == "JSONRPC" | first | get url)
print $"1. Agent: ($card.name) \(v($card.version)\), skills: ($card.skills | get name | str join ', ')"
print $"   endpoint: ($endpoint)"

# 2. A question: the agent answers with a completed task.
print "\n2. SendMessage: a question"
let first = (call $endpoint SendMessage (user-message "How do I keep two databases in sync?")).result.task
show $first

# 2b. The same conversation (the contextId of the first task): the agent remembers it.
print "\n   Same conversation: another question, then a question about the conversation itself"
let context = {contextId: $first.contextId}
show (call $endpoint SendMessage (user-message "Can the data be encrypted?" $context)).result.task
let recalled = (call $endpoint SendMessage (user-message "What did I ask earlier about replication?" $context)).result.task
show $recalled
print $"  skill chosen by the agent: ($recalled.metadata.skill? | default 'conversation-recall')"

# 3. A question too short to answer: the task waits for input, and the follow-up carries its taskId.
print "\n3. SendMessage: too little to go on, then the follow-up on the same task"
let vague = (call $endpoint SendMessage (user-message "Conflicts?")).result.task
show $vague
let followed = (call $endpoint SendMessage (user-message "Which revision wins when two peers edit the same document?" {taskId: $vague.id})).result.task
show $followed

# 4. GetTask and ListTasks: the agent kept the tasks.
print "\n4. GetTask, ListTasks"
let again = (call $endpoint GetTask {id: $first.id}).result.task
print $"  GetTask: ($again.status.state), ($again.history | length) messages in its history"
let listed = (call $endpoint ListTasks {contextId: $vague.contextId}).result
print $"  ListTasks in the context of the second conversation: ($listed.totalSize) task"

# 5. Errors are JSON-RPC errors with the codes of the specification.
print "\n5. Errors"
for attempt in [
    {label: "GetTask on an unknown task", method: GetTask, params: {id: "nope"}}
    {label: "CancelTask on a completed task", method: CancelTask, params: {id: $first.id}}
    {label: "SendStreamingMessage", method: SendStreamingMessage, params: (user-message "hello there friend")}
    {label: "an unknown method", method: Nope, params: {}}
] {
    let error = (call $endpoint $attempt.method $attempt.params).error
    print $"  ($attempt.label): ($error.code) ($error.message)"
}
