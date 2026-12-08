# Example 7: machine telemetry, buffered at the edge, scored by a model.
#
# The pipeline, as it runs on a small edge box next to the machines:
#
#   machines --MQTT / OPC UA--> broker or gateway --> spool file --> cbl (batches) --> risk model --> alerts
#
#   1. A publisher sends readings (temperature, vibration) a few times a second per machine.
#   2. Something buffers them. Here it is a spool file of JSON lines, which is what
#        mosquitto_sub -c -i edge-1 -q 1 -t 'factory/+/telemetry' -F '%j' >> spool.jsonl
#      writes (-c -q 1 asks the broker to keep what arrives while the reader is down). For OPC UA, a
#      gateway such as Telegraf, Node-RED or Benthos can write the same file. Nothing below depends
#      on how the lines get there, so the example simulates the publisher and needs no broker.
#   3. A reader takes whatever is new in the spool and writes it as ONE batch (`cbl doc import`):
#      a batch is a single transaction, much faster than one write per reading. It remembers how far
#      it has read, so a restart loses nothing and duplicates nothing.
#   4. Every cycle, one query computes each machine's recent average and peak and asks the model
#      for a failure risk, inside the query: PREDICTION(machine_risk, {...}).
#   5. The scores are stored in their own collection. `cbl watch` on a live query of risky machines
#      is the alert agent: it prints when a machine crosses the line, and nothing otherwise.
#   6. Readings are given a time to live, so the edge box never fills up.
#
# The model is a tiny logistic regression made by make_model.py (no dependencies):
#   risk = sigmoid(temp_avg * 0.08 + vib_avg * 0.90 + vib_max * 0.30 - 9.0)
#
#   nu examples/07-machine-telemetry/telemetry.nu        (enterprise edition of the plugin)
#
# It works in ./example-data/telemetry (relative to where you run it) and starts by deleting it.

let here = $env.FILE_PWD
let dir = "./example-data/telemetry"
rm -rf $dir
mkdir $dir
let spool = ($dir | path join "spool.jsonl")
let offset_file = ($dir | path join "spool.offset")
"" | save $spool
"0" | save $offset_file

cbm init | ignore
cbm-env register cbl plant ($dir | path join "db") | ignore
cbm-env use cbl plant | ignore
cbl collection create plant readings | ignore
cbl collection create plant scores | ignore
cbl prediction register machine_risk --onnx ($here | path join "model.onnx") | ignore

# --- 1. The publisher (simulated). Three presses; press-03 slowly overheats and shakes more. -------
# Appends `seconds` seconds of readings, one per machine per second, ending at `end` (epoch seconds).
def publish [spool: string, end: int, seconds: int, degrading_from: int] {
    let machines = ["press-01" "press-02" "press-03"]
    let lines = (0..<$seconds | each { |i|
        let ts = $end - $seconds + 1 + $i
        $machines | enumerate | each { |m|
            let wobble = ((($ts * 7919) + ($m.index * 104729)) mod 100) / 100.0
            let drift = if $m.item == "press-03" and $ts >= $degrading_from { ($ts - $degrading_from) * 0.2 } else { 0.0 }
            {
                machine: $m.item
                ts: $ts
                temp: (64.0 + $wobble * 3.0 + $drift * 3.0 | math round --precision 1)
                vib: (1.1 + $wobble * 0.4 + $drift * 0.2 | math round --precision 2)
            }
        }
    } | flatten)
    $lines | each { to json --raw } | str join "\n" | $in + "\n" | save --append $spool
    $lines | length
}

# --- 3. The reader: whatever is new in the spool becomes one batch. ----------------------------------
def ingest [spool: string, offset_file: string, ttl: duration] {
    let from = (open $offset_file | into int)
    let new = (open --raw $spool | lines | skip $from | where { $in | is-not-empty })
    if ($new | is-empty) { return 0 }
    $new | each { from json }
        | each { |r| $r | insert id $"($r.machine)-($r.ts)" | insert type reading }
        | cbl doc import -s plant -c readings | ignore
    ($from + ($new | length)) | into string | save --force $offset_file
    $new | length
}

# --- 4. One query: per machine, recent average and peak, and the model's verdict. --------------------
def score [now: int, window: int] {
    cbl query -s plant -c readings $"SELECT machine, AVG\(temp\) AS temp_avg, AVG\(vib\) AS vib_avg, MAX\(vib\) AS vib_max, PREDICTION\(machine_risk, {'input': [AVG\(temp\), AVG\(vib\), MAX\(vib\)]}\).score AS risk FROM plant.readings WHERE ts > ($now - $window) GROUP BY machine ORDER BY machine"
        | update risk { $in | math round --precision 2 }
        | update temp_avg { $in | math round --precision 1 }
        | update vib_avg { $in | math round --precision 2 }
}

# --- 5. The alert agent: a live query over the scores, running in the background. --------------------
let alerts = ($dir | path join "alerts.log")
"" | save $alerts
job spawn {
    cbl watch -s plant -c scores --max-events 4 --timeout 60sec --query 'SELECT machine, risk FROM plant.scores WHERE risk > 0.5'
        | each { |e| if $e.type == "results" { $"($e | to json --raw)\n" | save --append $alerts } }
        | ignore
} | ignore

let now = (date now | format date "%s" | into int)
let cycle = 30   # seconds of readings per cycle
let degrading_from = $now - 40

# Three cycles: each, the publisher sends 30 s of readings, the reader batches them, the model scores.
for c in 1..3 {
    let end = $now - (3 - $c) * $cycle   # the readings of cycles 1 and 2 are older; cycle 3 is "now"
    let sent = (publish $spool $end $cycle $degrading_from)
    let started = (date now)
    let stored = (ingest $spool $offset_file 1hr)
    let took = ((date now) - $started)
    print $"(ansi green)cycle ($c):(ansi reset) publisher sent ($sent) readings, reader stored ($stored) in one batch \(($took)\)"
    let scores = (score $end $cycle)
    print ($scores | table --width 100)
    for s in $scores { cbl doc upsert $"risk-($s.machine)" ($s | insert type risk | reject temp_avg vib_avg vib_max | insert ts $end) -s plant -c scores | ignore }
    sleep 800ms
}

# --- 6. Retention: give every reading a time to live. ------------------------------------------------
let ids = (cbl query -s plant -c readings 'SELECT META().id AS id FROM plant.readings' | get id)
for id in $ids { cbl doc set-expiration $id 1hr -s plant -c readings | ignore }
print $"\n(ansi green)retention:(ansi reset) ($ids | length) readings will expire in 1 hour, scores are kept"

# --- What the alert agent saw. -----------------------------------------------------------------------
print $"\n(ansi green)alerts:(ansi reset)"
print (open --raw $alerts | lines | where { $in | is-not-empty } | each { from json } | each { |e| $e.rows } | flatten)

cbl prediction unregister machine_risk | ignore
cbm close | ignore
