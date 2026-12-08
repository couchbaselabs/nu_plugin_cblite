# Example 11: edge agents in three warehouses, on a local network with no internet.
#
#   north  <--- wss, password, pinned certificate --->  south  <---> east
#
# Each warehouse has a box with its own Couchbase Lite database, a P2P listener, and a small agent.
# The agent senses (stock movements are documents), decides (an ONNX model gives a stock-out risk from
# the days of cover and the resupply time), remembers (everything is in the local database), acts (it
# writes a request or a claim on a shared board), and coordinates by syncing with the other
# warehouses directly: no hub, no cloud, no Sync Gateway.
#
# The story, in order:
#   1. south runs low on SKU-100: its agent puts a request on the board.
#   2. the request reaches north and east. They both have a surplus, and both claim it while they
#      can't see each other: a real conflict on one document.
#   3. when the sites sync again, a closure decides: the claim from the site with the larger surplus
#      wins. All three boards agree.
#   4. east ships (stock movements are separate documents, so they never conflict), south receives,
#      and the risk at south drops.
#
# The agents' "reasoning" is a model and a few rules, so that the example runs offline and fast. An
# LLM could replace the rules (see examples 3 and 5); the board, the sync and the conflict rule
# would stay the same.
#
#   nu examples/11-edge-agents/agents.nu        (enterprise edition of the plugin)
#
# The three sites run on localhost, on three ports; on a real network they would be three machines
# and the URLs would point to their addresses. It works in ./example-data/edge-agents and deletes it.

const SITES = [
    {name: "north", port: 4991}
    {name: "south", port: 4992}
    {name: "east", port: 4993}
]
# What each site sells per day and how many days a resupply takes (the opening stock is in `opening`)
const PROFILE = {
    north: {"SKU-100": {use: 20, resupply: 3, opening: 400}, "SKU-200": {use: 12, resupply: 3, opening: 60}}
    south: {"SKU-100": {use: 15, resupply: 3, opening: 30}, "SKU-200": {use: 5, resupply: 3, opening: 60}}
    east: {"SKU-100": {use: 10, resupply: 3, opening: 350}, "SKU-200": {use: 8, resupply: 3, opening: 80}}
}
const KEEP_DAYS = 10     # a site keeps this many days of cover for itself and offers the rest
const PASSWORD = "edge-demo"

let here = $env.FILE_PWD
let root = ("./example-data/edge-agents" | path expand)
rm -rf $root
mkdir $root
$env.EDGE_ROOT = $root
$env.EDGE_MODEL = ($here | path join "model.onnx")

# A query gives a list of records, but one row comes back as a record, and no row as the text "No results".
def rows [] {
    let r = $in
    match ($r | describe | str replace --regex '<.*' '') {
        "record" => [$r]
        "string" => []
        _ => $r
    }
}

def use-site [site: string] { cbm-env use cbl $site | ignore }

# A registered model lives in the plugin process, and nushell unloads an idle plugin: register again.
def ensure-model [] { try { cbl prediction register stock_risk --onnx $env.EDGE_MODEL | ignore } }

def say [site: string, text: string] { print $"  (ansi cyan)($site | fill -w 5)(ansi reset) ($text)" }

# --- Sense: stock per SKU at a site ---------------------------------------------------------------

def stock-of [site: string] {
    use-site $site
    cbl query $"SELECT sku, SUM\(qty\) AS on_hand FROM ops.moves WHERE site = '($site)' GROUP BY sku ORDER BY sku" | rows
}

# --- Decide: days of cover and the model's stock-out risk -----------------------------------------

def risks [site: string] {
    ensure-model
    stock-of $site | each { |s|
        let p = ($PROFILE | get $site | get $s.sku)
        let cover = ($s.on_hand / $p.use)
        let verdict = (cbl prediction run stock_risk [$cover $p.resupply])
        {sku: $s.sku, on_hand: $s.on_hand, days_of_cover: ($cover | math round --precision 1), risk: ($verdict.score | math round --precision 2)}
    }
}

# --- The agent: one pass of sense, decide, act ----------------------------------------------------

def agent-tick [site: string] {
    use-site $site
    let mine = (risks $site)

    # act 1: stock shipped to me has arrived: record the receipt
    for t in (cbl query $"SELECT META\(\).id AS id, sku, qty FROM ops.board WHERE type = 'request' AND status = 'shipped' AND requester = '($site)'" | rows) {
        cbl doc upsert $"recv-($t.id)" {site: $site, sku: $t.sku, qty: $t.qty, kind: "receipt"} -s ops -c moves | ignore
        cbl doc upsert $t.id (cbl doc get $t.id -s ops -c board | merge {status: "done"}) -s ops -c board | ignore
        say $site $"received ($t.qty) of ($t.sku), request ($t.id) done"
    }

    # act 2: a SKU the model finds risky and nobody has asked for yet: put a request on the board
    for r in ($mine | where risk > 0.5) {
        let id = $"req-($r.sku)-($site)"
        if not (try { cbl doc get $id -s ops -c board | ignore; true } catch { false }) {
            let want = ($PROFILE | get $site | get $r.sku | get use) * ($KEEP_DAYS + 0) - $r.on_hand
            cbl doc upsert $id {type: "request", sku: $r.sku, requester: $site, qty: $want, status: "open", claimed_by: "", surplus: 0} -s ops -c board | ignore
            say $site $"($r.sku): ($r.days_of_cover) days of cover, risk ($r.risk): requests ($want)"
        }
    }

    mut fresh = []   # claimed in this pass: shipped in a later one, once the sync has said who won
    # act 3: someone else's open request that I can cover without going under my own reserve: claim it
    for t in (cbl query "SELECT META().id AS id, sku, qty, requester FROM ops.board WHERE type = 'request' AND status = 'open'" | rows | where requester != $site) {
        let have = ($mine | where sku == $t.sku)
        if ($have | is-empty) { continue }
        let p = ($PROFILE | get $site | get $t.sku)
        let spare_days = ($have.0.on_hand / $p.use) - $KEEP_DAYS
        if ($spare_days * $p.use) >= $t.qty {
            cbl doc upsert $t.id (cbl doc get $t.id -s ops -c board | merge {status: "claimed", claimed_by: $site, surplus: ($spare_days | math round --precision 1)}) -s ops -c board | ignore
            $fresh = ($fresh | append $t.id)
            say $site $"can cover ($t.sku) for ($t.requester) with ($spare_days | math round --precision 1) spare days: claims ($t.id)"
        }
    }

    # act 4: a request I won (still mine after the sync): ship it
    for t in (cbl query $"SELECT META\(\).id AS id, sku, qty, requester FROM ops.board WHERE type = 'request' AND status = 'claimed' AND claimed_by = '($site)'" | rows | where { |t| $t.id not-in $fresh }) {
        cbl doc upsert $"ship-($t.id)" {site: $site, sku: $t.sku, qty: (0 - $t.qty), kind: "shipment"} -s ops -c moves | ignore
        cbl doc upsert $t.id (cbl doc get $t.id -s ops -c board | merge {status: "shipped"}) -s ops -c board | ignore
        say $site $"ships ($t.qty) of ($t.sku) to ($t.requester)"
    }
}

# --- Coordinate: sync with the other two sites, over TLS, with a password and a pinned certificate -

# When two sites claimed the same request, the claim with the larger surplus wins (then the name).
let resolver = {|c|
    let l = $c.local
    let r = $c.remote
    if $l != null and $r != null and $l.status == "claimed" and $r.status == "claimed" and $l.claimed_by != $r.claimed_by {
        if ($l.surplus > $r.surplus) or ($l.surplus == $r.surplus and $l.claimed_by < $r.claimed_by) { "local" } else { "remote" }
    } else { "local" }
}

def sync-with [site: string, peer: record] {
    cbl replication watch $"wss://127.0.0.1:($peer.port)/($peer.name)" ops.moves,ops.board -d both --name $site --db-path ($env.EDGE_ROOT | path join $site) --pinned-cert ($env.EDGE_ROOT | path join $"($peer.name).pem") --target-username peer --target-password $PASSWORD --conflict-resolver $resolver | ignore
}

def sync-site [site: string] {
    for peer in ($SITES | where name != $site) { sync-with $site $peer }
}

def sync-all [] { for s in $SITES { sync-site $s.name } }

# --- Setup: three databases, a listener and a certificate for each --------------------------------

cbm init | ignore
for s in $SITES {
    let dir = ($root | path join $s.name)
    mkdir $dir
    cbm-env register cbl $s.name $dir | ignore
    use-site $s.name
    cbl collection create ops moves | ignore
    cbl collection create ops board | ignore
    for sku in ($PROFILE | get $s.name | transpose sku p) {
        cbl doc upsert $"open-($s.name)-($sku.sku)" {site: $s.name, sku: $sku.sku, qty: $sku.p.opening, kind: "opening"} -s ops -c moves | ignore
    }
    cbl listener start-bg $s.port ops.moves,ops.board --name $s.name --db-path $dir --tls --tls-cn 127.0.0.1 --tls-cert-out ($root | path join $"($s.name).pem") --username peer --password $PASSWORD | ignore
}
sleep 500ms

# a live query on south's board, in the background: what arrives by sync shows up here
job spawn {
    cbl watch -d south --path ($root | path join "south") -s ops -c board --heartbeat 20sec --max-events 12 --timeout 90sec --query "SELECT META().id AS id, status, claimed_by FROM ops.board ORDER BY id"
        | where { |e| $e.type == "results" and ($e.rows | is-not-empty) }
        | each { |e| print $"  (ansi dark_gray)south's board: ($e.rows | each { |r| $"($r.id) ($r.status) ($r.claimed_by)" } | str join ' | ')(ansi reset)" }
        | ignore
} | ignore

def heading [text: string] { print $"\n(ansi green)($text)(ansi reset)" }

heading "1. Opening stock, and what each agent thinks of it"
for s in $SITES { print $"  ($s.name): ((risks $s.name) | each { |r| $'($r.sku) ($r.days_of_cover)d risk ($r.risk)' } | str join ', ')" }
sync-all

heading "2. south's agent notices a shortage and asks the network"
agent-tick south
sync-site south
sleep 800ms

heading "3. north and east both see the request and answer it, without seeing each other"
agent-tick north
agent-tick east

heading "4. the sites sync again: two claims on one request, the closure picks the larger surplus"
sync-all
sync-all
sleep 800ms
for s in $SITES {
    use-site $s.name
    let t = (cbl doc get req-SKU-100-south -s ops -c board)
    print $"  ($s.name | fill -w 5) request is ($t.status) by ($t.claimed_by)"
}

heading "5. the winner ships, the requester receives"
agent-tick east
agent-tick north
sync-all
agent-tick south
sync-all
sync-all
sleep 800ms

heading "6. after the exchange"
for s in $SITES { print $"  ($s.name): ((risks $s.name) | each { |r| $'($r.sku) ($r.days_of_cover)d risk ($r.risk)' } | str join ', ')" }
use-site south
print $"  every site sees: (cbl query 'SELECT site, sku, SUM(qty) AS on_hand FROM ops.moves GROUP BY site, sku ORDER BY site, sku' | rows | each { |r| $'($r.site)/($r.sku)=($r.on_hand)' } | str join ', ')"

cbm close | ignore
