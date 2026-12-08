# Example 9: finding abnormal power draw in a building, on a box in the plant room.
#
#   meters --Modbus / BACnet / MQTT--> gateway --> spool file --> cbl --> model --> alert
#
# Same shape as example 7 (a spool file buffers the readings, a reader writes them in batches), with
# a different question: not "is a machine about to fail" but "is this meter drawing more than it
# usually does right now". The model needs a comparison, so each meter is described by two windows over the
# same readings:
#
#   usual  = average kW before the last 30 seconds
#   recent = average kW over the last 30 seconds
#
# and gives the model [recent / usual, recent - usual, outside temperature]. A meter that always draws a
# lot is fine; a meter that doubles its draw is not, whatever its size, and there is no per-meter
# threshold to maintain. The queries also add up the energy used.
#
# The model is a tiny logistic regression made by make_model.py (no dependencies):
#   anomaly = sigmoid(ratio * 5.0 + extra_kw * 0.04 + outside_c * 0.02 - 8.0)
#
#   nu examples/09-building-energy/energy.nu        (enterprise edition of the plugin)
#
# It works in ./example-data/energy (relative to where you run it) and starts by deleting it.

let here = $env.FILE_PWD
let dir = "./example-data/energy"
rm -rf $dir
mkdir $dir
let spool = ($dir | path join "spool.jsonl")
let offset_file = ($dir | path join "spool.offset")
"" | save $spool
"0" | save $offset_file

cbm init | ignore
cbm-env register cbl building ($dir | path join "db") | ignore
cbm-env use cbl building | ignore
cbl collection create site readings | ignore
cbl collection create site anomalies | ignore
cbl prediction register power_anomaly --onnx ($here | path join "model.onnx") | ignore

# The publisher (simulated): the roof air handler, the chiller and the lighting of floor 2, one
# reading per second. In the last cycle the chiller's compressor sticks and its draw climbs.
def publish [spool: string, end: int, seconds: int, fault_from: int] {
    let meters = [{name: "air-handler", kw: 12.0} {name: "chiller", kw: 40.0} {name: "lighting-f2", kw: 6.0}]
    let lines = (0..<$seconds | each { |i|
        let ts = $end - $seconds + 1 + $i
        $meters | enumerate | each { |m|
            let wobble = ((($ts * 7919) + ($m.index * 104729)) mod 100) / 100.0 - 0.5
            let extra = if $m.item.name == "chiller" and $ts >= $fault_from { ($ts - $fault_from) * 4.0 } else { 0.0 }
            {
                meter: $m.item.name
                ts: $ts
                kw: ($m.item.kw * (1.0 + $wobble * 0.06) + $extra | math round --precision 1)
                outside_c: (4.0 + $wobble | math round --precision 1)
            }
        }
    } | flatten)
    $lines | each { to json --raw } | str join "\n" | $in + "\n" | save --append $spool
    $lines | length
}

# The reader: whatever is new in the spool becomes one batch.
def ingest [spool: string, offset_file: string] {
    let from = (open $offset_file | into int)
    let new = (open --raw $spool | lines | skip $from | where { $in | is-not-empty })
    if ($new | is-empty) { return 0 }
    $new | each { from json } | each { |r| $r | insert id $"($r.meter)-($r.ts)" } | cbl doc import -s site -c readings | ignore
    ($from + ($new | length)) | into string | save --force $offset_file
    $new | length
}

# Per meter: the usual draw (before the last 30 seconds), the recent draw, the energy used, and the
# model's verdict. Two aggregate queries, one per window, joined here: a PREDICTION() whose inputs
# are windowed aggregates (AVG over a CASE) hung the query in Couchbase Lite 4.1.3, so the model is
# called on the numbers with `cbl prediction run` instead.
def score [now: int] {
    let cut = $now - 30
    let usual = (cbl query $"SELECT meter, AVG\(kw\) AS avg_kw, SUM\(kw\) / 3600.0 AS kwh FROM site.readings WHERE ts <= ($cut) GROUP BY meter")
    let recent = (cbl query $"SELECT meter, AVG\(kw\) AS avg_kw, AVG\(outside_c\) AS temp_c, SUM\(kw\) / 3600.0 AS kwh FROM site.readings WHERE ts > ($cut) GROUP BY meter")
    $recent | each { |r|
        let u = ($usual | where meter == $r.meter | first)
        let verdict = (cbl prediction run power_anomaly [($r.avg_kw / $u.avg_kw) ($r.avg_kw - $u.avg_kw) $r.temp_c])
        {
            meter: $r.meter
            usual_kw: ($u.avg_kw | math round --precision 1)
            recent_kw: ($r.avg_kw | math round --precision 1)
            kwh: (($u.kwh + $r.kwh) | math round --precision 2)
            anomaly: ($verdict.score | math round --precision 2)
        }
    } | sort-by meter
}
# The alert agent: a live query over the anomaly scores, in the background.
job spawn {
    cbl watch -s site -c anomalies --max-events 6 --timeout 60sec --query 'SELECT meter, anomaly FROM site.anomalies WHERE anomaly > 0.5'
        | each { |e|
            if $e.type == "results" {
                for r in $e.rows { print $"(ansi red_bold)ALERT(ansi reset) energy agent: ($r.meter) draws far above its usual, anomaly ($r.anomaly), check the equipment" }
            }
        }
        | ignore
} | ignore

let now = (date now | format date "%s" | into int)
let cycle = 30
let fault_from = $now - 20

# Cycle 1 is only the usual draw. Cycles 2 and 3 compare each new 30 seconds to what came before.
for c in 1..3 {
    let end = $now - (3 - $c) * $cycle
    let sent = (publish $spool $end $cycle $fault_from)
    let stored = (ingest $spool $offset_file)
    print $"(ansi green)cycle ($c):(ansi reset) gateway sent ($sent) readings, reader stored ($stored) in one batch"
    if $c > 1 {
        let scores = (score $end)
        print ($scores | table --width 110)
        for s in $scores { cbl doc upsert $"anomaly-($s.meter)" {type: "anomaly", meter: $s.meter, anomaly: $s.anomaly, ts: $end} -s site -c anomalies | ignore }
    }
    sleep 800ms
}

cbl prediction unregister power_anomaly | ignore
cbm close | ignore
