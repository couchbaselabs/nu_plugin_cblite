# Example 8: reacting to changes with `cbl watch`.
#
# `cbl watch` is a stream: it prints an event each time something changes, so a script (an agent,
# an alert, a sync trigger) can sit on it instead of polling. It has two modes:
#
#   cbl watch                      one event per changed document in the collection
#   cbl watch --query '...'        a live query: the rows again, each time the result changes
#
# Every event is a record with a `type` (change, results, error, overflow or heartbeat), so you
# filter and route them with ordinary nushell. `--max-events` and `--timeout` end the stream,
# `--heartbeat` makes it say something when idle, which also lets it notice that nobody reads it.
#
#   nu examples/08-watch/watch.nu
#
# It works in ./example-data/watch (relative to where you run it) and starts by deleting it.

let dir = "./example-data/watch"
rm -rf $dir
mkdir $dir
cbm init | ignore
cbm-env register cbl shop ($dir | path join "db") | ignore
cbm-env use cbl shop | ignore
cbl collection create shop orders | ignore

# The watchers run in the background (jobs) and append what they see to a file each.
let changes = ($dir | path join "changes.log")
let big = ($dir | path join "big-orders.log")
let idle = ($dir | path join "idle.log")
for f in [$changes $big $idle] { "" | save $f }

# 1. Every change to the collection: which document, and what happened to it.
job spawn {
    cbl watch -s shop -c orders --max-events 4 --timeout 20sec
        | each { |e| $"($e | reject timestamp | to nuon)\n" | save --append $changes }
        | ignore
} | ignore

# 2. A live query: orders over 100. A new result set arrives when a change may have altered the answer (it can repeat one).
job spawn {
    cbl watch -s shop -c orders --max-events 4 --timeout 20sec --query 'SELECT META().id AS id, total FROM shop.orders WHERE total > 100 ORDER BY id'
        | each { |e| $"($e.type) ($e.rows | to nuon)\n" | save --append $big }
        | ignore
} | ignore

# 3. This one never matches: after its first (empty) result it says so every second with a heartbeat, which does not count as an event. A write elsewhere in the collection can still make it re-run.
job spawn {
    cbl watch -s shop -c orders --max-events 2 --timeout 3sec --heartbeat 1sec --query 'SELECT id FROM shop.orders WHERE total > 1000000'
        | each { |e| $"($e.type)\n" | save --append $idle }
        | ignore
} | ignore

sleep 1sec
print $"(ansi green)writing orders(ansi reset)"
cbl doc upsert o1 {item: "keyboard", total: 50} -s shop -c orders | ignore
sleep 500ms
cbl doc upsert o2 {item: "monitor", total: 219} -s shop -c orders | ignore
sleep 500ms
cbl doc upsert o1 {item: "keyboard", total: 150} -s shop -c orders | ignore   # now over 100
sleep 500ms
cbl doc remove o2 -s shop -c orders | ignore                                   # no longer there
sleep 2sec

print $"\n(ansi green)1. collection changes:(ansi reset)"
print (open --raw $changes)
print $"(ansi green)2. live query, orders over 100:(ansi reset)"
print (open --raw $big)
print $"(ansi green)3. idle watcher \(an empty result, then heartbeats\):(ansi reset)"
print (open --raw $idle)

cbm close | ignore
