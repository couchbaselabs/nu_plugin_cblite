# Example 13: a live terminal UI on live queries (nushell's `tui` commands + `cbl watch`).
#
# A plant floor of four machines. A background "plant" job writes readings every second, scores them
# with an ONNX model inside a N1QL query, and upserts one score document per machine.
# The UI never polls the database. Two live queries push to it:
#
#   cbl watch (scores)  --job send-->  a refresh hook  -->  the machines table (current state)
#   cbl watch (scores)  --generate-->  a stream        -->  the event log (what changed)
#
# Buttons write to the database (a fault flag the plant reads), so you can see the round trip:
# click -> document -> plant job -> new score -> live query -> screen.
#
# Run (nushell 0.117 with the tui commands, enterprise plugin built with the model feature):
#
#   nu examples/13-tui/plant.nu              # interactive: Tab moves focus, Enter/Space presses a button, q quits
#   nu examples/13-tui/plant.nu --snapshot   # no terminal needed: injects a fault, prints the painted screen
#
# Data goes to ./example-data/tui and is deleted at start.

const HERE = (path self | path dirname)
const MACHINES = [press-01 press-02 press-03 press-04]
const ALERT = 0.5

# nushell stops an idle plugin (and the models it holds): register again before each use
def ensure-model [] { try { cbl prediction register machine_risk --onnx ($HERE | path join "model.onnx") | ignore } }

# A query gives a list of records, but one row comes back as a record, and no row as the text "No results".
def rows [] {
    let r = $in
    match ($r | describe | str replace --regex '<.*' '') {
        "record" => [$r]
        "string" => []
        _ => $r
    }
}

# One tick of the plant: three readings per machine, scored over the last 6 seconds.
def plant-tick [machines: list<string>] {
    ensure-model
    let now = (date now | format date "%s" | into int)
    let broken = (try { cbl doc get fault -s plant -c control | get machine } catch { "" })
    $machines | each { |m|
        let bad = ($m == $broken)
        0..2 | each { |i|
            let wobble = (random float)
            {
                id: $"($m)-($now)-($i)"
                machine: $m
                ts: $now
                temp: (if $bad { 83.0 + $wobble * 4.0 } else { 64.0 + $wobble * 3.0 } | math round --precision 1)
                vib: (if $bad { 2.4 + $wobble * 0.5 } else { 1.1 + $wobble * 0.4 } | math round --precision 2)
            }
        }
    } | flatten | cbl doc import -s plant -c readings | ignore
    cbl query -s plant -c readings $"SELECT machine, AVG\(temp\) AS temp_avg, AVG\(vib\) AS vib_avg, PREDICTION\(machine_risk, {'input': [AVG\(temp\), AVG\(vib\), MAX\(vib\)]}\).score AS risk FROM plant.readings WHERE ts > ($now - 6) GROUP BY machine"
        | rows
        | each { |r|
            cbl doc upsert $r.machine {machine: $r.machine, risk: ($r.risk | math round --precision 2), temp_avg: ($r.temp_avg | math round --precision 1), vib_avg: ($r.vib_avg | math round --precision 2), at: $now} -s plant -c scores | ignore
        } | ignore
}

# Live query -> job mailbox. Every pushed result set is sent whole to the main job.
def forward-scores [] {
    cbl watch -s plant -c scores --heartbeat 5sec --query "SELECT machine, risk, temp_avg, vib_avg FROM plant.scores ORDER BY machine"
        | each { |e| if $e.type == "results" { $e.rows | job send 0 } }
        | ignore
}

# Live query -> a stream of log lines: only what changed (a machine crossing the alert level).
def event-lines [] {
    cbl watch -s plant -c scores --heartbeat 5sec --query "SELECT machine, risk FROM plant.scores"
        | where type == "results"
        | generate { |ev, seen = {}|
            mut seen = $seen
            mut lines = []
            for r in ($ev.rows | sort-by machine) {
                let hot = ($r.risk > $ALERT)
                let was = ($seen | get -o $r.machine)
                if $hot != $was and not ($was == null and not $hot) {
                    let at = (date now | format date "%H:%M:%S")
                    $lines = ($lines | append (if $hot { $"($at)  ALERT   ($r.machine) risk ($r.risk)" } else { $"($at)  cleared ($r.machine) risk ($r.risk)" }))
                }
                $seen = ($seen | upsert $r.machine $hot)
            }
            {out: $lines, next: $seen}
        }
        | flatten
}

# What the machines table shows for one pushed result set.
def to-table [] {
    each { |r|
        let width = ($r.risk * 20 | math round | into int)
        {
            machine: $r.machine
            risk: ($r.risk | into string --decimals 2)
            level: ("" | fill --character "█" --width $width | fill --width 20 --character "·")
            temp: $r.temp_avg
            vib: $r.vib_avg
            state: (if $r.risk > $ALERT { "ALERT" } else { "ok" })
        }
    }
}

# Newest pushed result set from the mailbox, or null when nothing new arrived (the hook then changes nothing).
def latest-scores [] {
    mut latest: any = null
    loop {
        let msg = (try { job recv --timeout 0sec } catch { null })
        if $msg == null { break }
        $latest = $msg
    }
    if $latest == null { null } else { $latest | to-table }
}

# The whole screen. A function, because the streams inside are read once per UI.
def build-ui [] {
    let machines = ($MACHINES | each { |m| {machine: $m, risk: "", level: "", temp: "", vib: "", state: "waiting"} })
    (
        $machines
        | tui label --titlebar "Plant floor: live queries, no polling"
        | tui split --vertical --sizes [9 1fr 3] [
            (tui table --id machines --focus --title "machines (live query: current state)" --columns [machine risk level temp vib state])
            (event-lines | tui log --id events --title "events (live query: what changed)")
            (tui split [
                (tui button "Overheat press-03" {|s| set-fault press-03 })
                (tui button "Overheat press-01" {|s| set-fault press-01 })
                (tui button "Repair all" {|s| set-fault "" })
            ])
        ]
        | tui label --status "Tab: focus   Enter: press a button   q: quit"
        | tui bind o {|s| set-fault press-03 }
        | tui bind r {|s| set-fault "" }
    )
}

# The fault flag the plant job reads; an empty machine name repairs everything.
def set-fault [machine: string] { cbl doc upsert fault {machine: $machine} -s plant -c control | ignore }

def main [--snapshot] {
    let root = "./example-data/tui"
    rm -rf $root
    mkdir $root
    cbm init | ignore
    cbm-env register cbl plant ($root | path join "db") | ignore
    cbm-env use cbl plant | ignore
    for c in [readings scores control] { cbl collection create plant $c | ignore }
    ensure-model

    # the plant: ticks once a second, forever (stopped with the script)
    let plant = (job spawn { loop { plant-tick $MACHINES; sleep 1sec } })
    # the live query that feeds the machines table
    let feed = (job spawn { forward-scores })
    sleep 2500ms

    if $snapshot {
        # no terminal: press the "Overheat press-03" button (Tab, Tab, Enter), wait for the live queries to push, paint once
        let pressed = (build-ui | tui debug --keys [tab tab enter])
        print $"button pressed, fault flag now: (cbl doc get fault -s plant -c control | get machine)"
        sleep 6sec
        let out = (build-ui | tui debug --size [100 26] {|s| latest-scores })
        print $out.screen
    } else {
        build-ui | tui run --refresh 200ms {|s| latest-scores } | ignore
    }

    job kill $plant
    job kill $feed
    cbm close | ignore
}
