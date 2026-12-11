# Example 12: an edge agent template: sense -> remember -> decide -> act, on one site.
# It is the starting point the edge-agent skill (a separate repository) hands to a coding agent.
# For several sites that coordinate, start from examples/11-edge-agents.
#
# It runs as it is, with a simulated sensor and the model of example 7, from the repository root:
#
#   nu examples/12-agent-template/agent.nu
#
# Replace the parts marked CHANGE: what is sensed, what is asked of the model, what is done about it.
# Data goes to ./example-data/edge-agent (AGENT_DATA) and is deleted at start.

let root = ($env.AGENT_DATA? | default "./example-data/edge-agent")
let model = ($env.AGENT_MODEL? | default "examples/07-machine-telemetry/model.onnx")   # CHANGE: your ONNX/.tflite
let threshold = 0.5      # CHANGE: the risk above which the agent acts
let window = 30          # seconds of readings the decision looks at

rm -rf $root
mkdir $root
let spool = ($root | path join "spool.jsonl")     # CHANGE: where readings arrive (mosquitto_sub -c -q 1 -F '%j' >> spool.jsonl, a gateway, ...)
let offset_file = ($root | path join "spool.offset")
"" | save $spool
"0" | save $offset_file

cbm init | ignore
cbm-env register cbl agent ($root | path join "db") | ignore
cbm-env use cbl agent | ignore
cbl collection create site readings | ignore      # facts: one document per reading
cbl collection create site tasks | ignore         # decisions: what the agent decided to do

# nushell stops an idle plugin (and what it held: registered models): register again before use
def ensure-model [] { try { cbl prediction register risk --onnx $env.AGENT_MODEL_PATH | ignore } }
$env.AGENT_MODEL_PATH = $model

# A query gives a list of records, but one row comes back as a record, and no row as the text "No results".
def rows [] {
    let r = $in
    match ($r | describe | str replace --regex '<.*' '') {
        "record" => [$r]
        "string" => []
        _ => $r
    }
}

# --- CHANGE: the sensor (simulated). Appends `seconds` seconds of readings, one per machine per second.
def sense [spool: string, end: int, seconds: int, degrading: bool] {
    let lines = (0..<$seconds | each { |i|
        let ts = $end - $seconds + 1 + $i
        ["m1" "m2"] | enumerate | each { |m|
            let wobble = ((($ts * 7919) + ($m.index * 104729)) mod 100) / 100.0
            let drift = if $degrading and $m.item == "m2" { $i * 0.4 } else { 0.0 }
            {machine: $m.item, ts: $ts, temp: (64.0 + $wobble * 3.0 + $drift * 3.0 | math round --precision 1), vib: (1.1 + $wobble * 0.4 + $drift * 0.2 | math round --precision 2)}
        }
    } | flatten)
    $lines | each { to json --raw } | str join "\n" | $in + "\n" | save --append $spool
}

# --- remember: whatever is new in the spool becomes ONE batch, and the offset is kept so a restart loses nothing
def ingest [spool: string, offset_file: string] {
    let from = (open $offset_file | into int)
    let new = (open --raw $spool | lines | skip $from | where { $in | is-not-empty })
    if ($new | is-empty) { return 0 }
    $new | each { from json } | each { |r| $r | insert id $"($r.machine)-($r.ts)" } | cbl doc import -s site -c readings | ignore
    ($from + ($new | length)) | into string | save --force $offset_file
    $new | length
}

# --- decide: one aggregate query, with the model called inside it. CHANGE: the features and the model's inputs.
def decide [now: int, window: int] {
    ensure-model
    let cut = $now - $window
    cbl query $"SELECT machine, AVG\(temp\) AS temp_avg, AVG\(vib\) AS vib_avg, PREDICTION\(risk, {'input': [AVG\(temp\), AVG\(vib\), MAX\(vib\)]}\).score AS risk FROM site.readings WHERE ts > ($cut) GROUP BY machine ORDER BY machine" | rows
        | update risk { $in | math round --precision 2 }
}

# --- act: a task document with a deterministic id, so asking twice is a no-op. CHANGE: what is done about it.
def act [d: record, now: int] {
    let id = $"inspect-($d.machine)"
    if not (try { cbl doc get $id -s site -c tasks | ignore; true } catch { false }) {
        cbl doc upsert $id {type: "task", machine: $d.machine, risk: $d.risk, status: "open", at: $now} -s site -c tasks | ignore
    }
}

# --- react: a live query on the tasks wakes whatever should follow (a notification, another CLI, a dashboard).
# --heartbeat makes an abandoned watcher notice that nobody reads it.
job spawn {
    cbl watch -s site -c tasks --heartbeat 15sec --max-events 3 --timeout 60sec --query "SELECT machine, risk, status FROM site.tasks WHERE status = 'open'"
        | each { |e| if $e.type == "results" { for r in $e.rows { print $"(ansi red_bold)TASK(ansi reset) inspect ($r.machine), risk ($r.risk)" } } }
        | ignore
} | ignore

let now = (date now | format date "%s" | into int)
for cycle in 1..3 {
    let end = $now - (3 - $cycle) * $window
    sense $spool $end $window ($cycle == 3)
    let stored = (ingest $spool $offset_file)
    let decisions = (decide $end $window)
    print $"(ansi green)cycle ($cycle):(ansi reset) stored ($stored) readings in one batch"
    print ($decisions | table --width 100)
    for d in ($decisions | where risk > $threshold) { act $d $end }
    sleep 800ms
}

cbm close | ignore
