#!/usr/bin/env nu

# Acceptance tests for newly implemented features:
#   - Realtime replication streaming (spec_realtime_replication.md Options A+B)
#   - Async replication without poll loop (spec_async.md)
#   - Vector search (vendor/couchbase-lite-rust/spec.md §1)
#   - Predictive queries (vendor/couchbase-lite-rust/spec.md §2)

source ./setup.nu
source ./ctrf_reporter.nu
source ./test_utils.nu

let test_db_name = "memory"
let test_dir = "./test_data_acceptance"
let sg_url = "ws://127.0.0.1:4984/mobile"
let sg_user = "testuser"
let sg_pass = "testpass"

# ── Helpers ──

# HTTP status of a document in the sandbox's 'mobile' database, read through the admin API
def sg_doc_http_code [id: string] {
    curl -s -o /dev/null -w '%{http_code}' -u Administrator:password $"http://127.0.0.1:4985/mobile/($id)" | into string
}

# Best-effort removal of a document from the 'mobile' database (purge needs no revision)
def sg_purge_doc [id: string] {
    let body = ({} | insert $id ["*"] | to json --raw)
    try { curl -s -X POST -u Administrator:password -H 'Content-Type: application/json' -d $body http://127.0.0.1:4985/mobile/_purge | ignore } catch { null }
}

# The rows of a command result as a list. `describe` calls a list of records a "table<...>", not a
# "list": testing for "list" wrapped tables in a second list and hid every record from the checks.
def as_rows [response] {
    if ($response | describe | str starts-with "record") { [$response] } else { $response | default [] }
}

# ── Test A1: cbl replication watch streams the events of a real push ──
#
# The stream must succeed, report status events up to "stopped", and report the pushed document
# without an error: and the document must really be in Sync Gateway afterwards.

def test_realtime_stream_document_events [] {
    print "\n🧪 A1 Testing realtime stream document events..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    sg_purge_doc "a1_doc"

    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $all_success = $all_success and $reg.success
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $all_success = $all_success and $use_r.success
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    # A document to push, so the stream has something to report
    let doc_r = exec_command { cbl doc upsert a1_doc {n: 1} -d $test_db_name } "Insert a document to replicate"
    $all_success = $all_success and $doc_r.success
    $stdout = ($stdout ++ $doc_r.stdout)
    $stderr = ($stderr ++ $doc_r.stderr)

    # One-shot push; the stream ends when the replication stops
    let stream_result = exec_command {
        cbl replication watch $sg_url _default._default --direction push --target-username $sg_user --target-password $sg_pass | collect
    } "Watch a one-shot push to Sync Gateway"
    $all_success = $all_success and $stream_result.success
    $stdout = ($stdout ++ $stream_result.stdout)
    $stderr = ($stderr ++ $stream_result.stderr)

    if $stream_result.success {
        let records = (as_rows $stream_result.response)

        let statuses = $records | where { |r| ($r | get --optional type | default "") == "status" }
        let has_status = assert_true (($statuses | length) >= 1) "The stream has status records"
        $all_success = $all_success and $has_status
        if ($statuses | length) >= 1 {
            let last = $statuses | last
            let has_activity = assert_true ($last | get --optional activity | is-not-empty) "A status record has an activity"
            let has_timestamp = assert_true ($last | get --optional timestamp | is-not-empty) "A status record has a timestamp"
            let stopped = assert_true (($last | get --optional activity | default "") == "stopped") "The last status is 'stopped': the replication finished"
            $all_success = $all_success and $has_activity and $has_timestamp and $stopped
        }

        let pushed = $records
            | where { |r| ($r | get --optional type | default "") == "document" }
            | where { |r| ($r | get --optional doc_id | default "") == "a1_doc" }
        let has_doc = assert_true (($pushed | length) >= 1) "The stream reports the pushed document a1_doc"
        $all_success = $all_success and $has_doc
        if ($pushed | length) >= 1 {
            let dr = $pushed | first
            let direction_ok = assert_true (($dr | get --optional direction | default "") == "pushed") "The document was pushed"
            let no_error = assert_true (($dr | get --optional error | default "" | into string | str length) == 0) "The document has no replication error"
            let has_flags = assert_true ($dr | get --optional flags | is-not-empty) "The document record has flags"
            $all_success = $all_success and $direction_ok and $no_error and $has_flags
        }

        let in_sg = assert_true ((sg_doc_http_code "a1_doc") == "200") "a1_doc is in Sync Gateway"
        $all_success = $all_success and $in_sg
    }

    sg_purge_doc "a1_doc"

    {
        name: "test_realtime_stream_document_events",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Test A2: status events are interleaved in the same stream ──

def test_realtime_stream_status_events [] {
    print "\n🧪 A2 Testing realtime stream status events..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    let stream_result = exec_command {
        cbl replication watch $sg_url _default._default --direction push --target-username $sg_user --target-password $sg_pass
            | collect
            | where { |r| ($r | get --optional type | default "") == "status" }
    } "Collect status events from watch stream"
    $all_success = $all_success and $stream_result.success
    $stdout = ($stdout ++ $stream_result.stdout)
    $stderr = ($stderr ++ $stream_result.stderr)

    if $stream_result.success {
        let status_records = (as_rows $stream_result.response)
        let has_status = assert_true (($status_records | length) >= 1) "At least one status record received"
        $all_success = $all_success and $has_status

        if ($status_records | length) >= 1 {
            let first_status = $status_records | first
            let last_status = $status_records | last
            let has_activity = assert_true ($first_status | get --optional activity | is-not-empty) "Status record has activity field"
            let has_ts = assert_true ($first_status | get --optional timestamp | is-not-empty) "Status record has timestamp field"
            let has_progress = assert_true ($first_status | get --optional progress_fraction | is-not-empty) "Status record has progress_fraction field"
            let stopped = assert_true (($last_status | get --optional activity | default "") == "stopped") "The last status is 'stopped'"
            $all_success = $all_success and $has_activity and $has_ts and $has_progress and $stopped
        }
    }

    {
        name: "test_realtime_stream_status_events",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Test A3: a one-shot replication reaches Sync Gateway promptly ──
#
# The sandbox has one bucket, hence one database ('mobile'): a second one can't be created on it.
# The document must arrive in Sync Gateway, and within 5 seconds of the push starting.

def test_async_replication_no_poll_delay [] {
    print "\n🧪 A3 Testing async replication completes without poll delay..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    sg_purge_doc "async_timing_doc"

    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $all_success = $all_success and $reg.success
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $all_success = $all_success and $use_r.success
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    let doc_r = exec_command {
        cbl doc upsert async_timing_doc {value: 42} --database $test_db_name
    } "Insert timing test document"
    $all_success = $all_success and $doc_r.success
    $stdout = ($stdout ++ $doc_r.stdout)
    $stderr = ($stderr ++ $doc_r.stderr)

    let before = assert_true ((sg_doc_http_code "async_timing_doc") != "200") "The document is not in Sync Gateway yet"
    $all_success = $all_success and $before

    let start_ns = date now | into int
    let repl_r = exec_command {
        cbl replication push "mobile" _default._default --target-url "ws://127.0.0.1:4984" --target-username $sg_user --target-password $sg_pass --name $test_db_name
    } "One-shot push replication"
    $all_success = $all_success and $repl_r.success
    $stdout = ($stdout ++ $repl_r.stdout)
    $stderr = ($stderr ++ $repl_r.stderr)

    # Poll Sync Gateway every 200 ms, up to 10 seconds, for the document
    mut arrived_ms = -1
    if $repl_r.success {
        loop {
            if (sg_doc_http_code "async_timing_doc") == "200" {
                $arrived_ms = (((date now | into int) - $start_ns) / 1_000_000 | into int)
                break
            }
            if (((date now | into int) - $start_ns) / 1_000_000) > 10000 { break }
            sleep 200ms
        }

        # Wait for the replication's background thread to finish
        let repl_id = $repl_r.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
        if ($repl_id | str length) > 0 {
            let finished = assert_true (wait_for_replication $repl_id 30) "The replication finished (it left the registry)"
            $all_success = $all_success and $finished
        }
    }

    let arrived = assert_true ($arrived_ms >= 0) "The document reached Sync Gateway"
    $all_success = $all_success and $arrived
    let fast_enough = assert_true ($arrived_ms >= 0 and $arrived_ms < 5000) $"The document arrived in ($arrived_ms) ms, must be under 5000 ms"
    $all_success = $all_success and $fast_enough

    sg_purge_doc "async_timing_doc"

    {
        name: "test_async_replication_no_poll_delay",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Test A4: vector index creation and similarity query ──

def test_vector_index_create_and_query [] {
    print "\n🧪 A4 Testing vector index creation and query..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    # Start from a clean database so stale vector indexes don't interfere
    rm -rf $"($test_dir)/($test_db_name).cblite2"
    mkdir $test_dir

    # Setup database and collection
    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    let coll_r = exec_command {
        cbl collection create rag embeddings
    } "Create rag.embeddings collection"
    $all_success = $all_success and $coll_r.success
    $stdout = ($stdout ++ $coll_r.stdout)
    $stderr = ($stderr ++ $coll_r.stderr)

    # Insert enough documents to train the vector index (minimum 50 required)
    let base_docs = [
        {id: "vec_doc_1", vector: [1.0, 0.0, 0.0, 0.0]},
        {id: "vec_doc_2", vector: [0.0, 1.0, 0.0, 0.0]},
        {id: "vec_doc_3", vector: [0.0, 0.0, 1.0, 0.0]},
    ]

    # Pad to 50 docs with random-ish vectors so the index can train
    let pad_docs = (seq 4 50 | each { |i|
        let v = ($i | into float)
        {id: $"vec_doc_($i)", vector: [$v, ($v * 0.5), ($v * 0.25), ($v * 0.1)]}
    })

    let docs = ($base_docs ++ $pad_docs)

    for doc in $docs {
        let ins = exec_command {
            cbl doc upsert $doc.id {vector: $doc.vector} -d $test_db_name -s rag -c embeddings
        } $"Insert ($doc.id)"
        $all_success = $all_success and $ins.success
        $stdout = ($stdout ++ $ins.stdout)
        $stderr = ($stderr ++ $ins.stderr)
    }

    # Create vector index
    let idx_r = exec_command {
        cbl vector index create embedding_idx vector 4 -d $test_db_name -s rag -c embeddings
    } "Create vector index embedding_idx"
    $stdout = ($stdout ++ $idx_r.stdout)
    $stderr = ($stderr ++ $idx_r.stderr)

    if not $idx_r.success {
        # A missing extension is a failure, unless this machine is known not to have it
        if ($env | get --optional CBLITE_SKIP_VECTOR | default "") == "1" {
            $stderr = ($stderr ++ ["vector search skipped: CBLITE_SKIP_VECTOR=1"])
            print "⚠️  Skipping test_vector_index_create_and_query (CBLITE_SKIP_VECTOR=1)"
        } else {
            $all_success = false
            $stderr = ($stderr ++ ["the vector index could not be created: is the Couchbase Lite Vector Search extension installed (CBLITE_VECTOR_SEARCH_PATH)? Set CBLITE_SKIP_VECTOR=1 to skip this test"])
        }
    } else {
        $all_success = $all_success and $idx_r.success

        # Run vector similarity query
        let qry_r = exec_command {
            cbl query "SELECT META().id FROM rag.embeddings ORDER BY APPROX_VECTOR_DISTANCE(vector, [1,0,0,0]) LIMIT 1" -d $test_db_name
        } "Vector similarity query"
        $all_success = $all_success and $qry_r.success
        $stdout = ($stdout ++ $qry_r.stdout)
        $stderr = ($stderr ++ $qry_r.stderr)

        if $qry_r.success {
            let rows = (as_rows $qry_r.response)
            let row_count = $rows | length
            let has_rows = assert_true ($row_count >= 1) $"Vector query returned at least 1 row, got ($row_count)"
            $all_success = $all_success and $has_rows
            if $row_count >= 1 {
                # [1,0,0,0] is vec_doc_1 itself: its distance is 0
                let nearest = $rows | first | get --optional id | default ""
                let is_nearest = assert_true ($nearest == "vec_doc_1") $"The nearest vector is vec_doc_1, got '($nearest)'"
                $all_success = $all_success and $is_nearest
            }
        }
    }

    {
        name: "test_vector_index_create_and_query",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Test A5: predictive model registration and N1QL PREDICTION() query ──

def test_predictive_query [] {
    print "\n🧪 A5 Testing predictive query..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    # Setup database
    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    # Register a predictive model named "sentiment"
    let reg_model = exec_command {
        cbl prediction register sentiment
    } "Register sentiment predictive model"
    $stdout = ($stdout ++ $reg_model.stdout)
    $stderr = ($stderr ++ $reg_model.stderr)

    if not $reg_model.success {
        # Registering the model must work: that is what this test is about
        $all_success = false
    } else {
        $all_success = $all_success and $reg_model.success

        # Insert a document with a text field
        let doc_r = exec_command {
            cbl doc upsert pred_doc_1 {text: "hello"} -d $test_db_name -s _default -c _default
        } "Insert prediction test document"
        $all_success = $all_success and $doc_r.success
        $stdout = ($stdout ++ $doc_r.stdout)
        $stderr = ($stderr ++ $doc_r.stderr)

        # Run PREDICTION() query
        let qry_r = exec_command {
            cbl query 'SELECT PREDICTION(sentiment, {"text": text}).score AS score FROM _default._default' -d $test_db_name
        } "PREDICTION() query"
        $all_success = $all_success and $qry_r.success
        $stdout = ($stdout ++ $qry_r.stdout)
        $stderr = ($stderr ++ $qry_r.stderr)

        if $qry_r.success {
            let rows = (as_rows $qry_r.response)
            let has_row = assert_true (($rows | length) >= 1) "PREDICTION() query returned at least 1 row"
            $all_success = $all_success and $has_row

            if ($rows | length) >= 1 {
                let score_field = $rows | first | get --optional score
                let has_score = assert_true ($score_field != null) "Result has score field"
                $all_success = $all_success and $has_score
            }
        }

        # Unregister the model
        let unreg = exec_command {
            cbl prediction unregister sentiment
        } "Unregister sentiment predictive model"
        $all_success = $all_success and $unreg.success
        $stdout = ($stdout ++ $unreg.stdout)
        $stderr = ($stderr ++ $unreg.stderr)
    }

    {
        name: "test_predictive_query",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Helpers ──

def run_acceptance_tests [] {
    let tests = $in
    mut all_tests_passed = true
    mut test_results = []

    let start_time = ((date now | into int) / 1_000_000 | into int)
    for t in $tests {
        let test_start = ((date now | into int) / 1_000_000 | into int)
        let result = (do $t | into ok)
        let test_end = ((date now | into int) / 1_000_000 | into int)
        let duration = ($test_end - $test_start)
        match $result {
            {ok: $test_result} => {
                let test_name = $test_result.name
                let test_passed = $test_result.success
                let stdout = if ($test_result | get --optional stdout | is-not-empty) { $test_result.stdout } else { [] }
                let stderr = if ($test_result | get --optional stderr | is-not-empty) { $test_result.stderr } else { [] }

                let status = if $test_passed { "passed" } else { "failed" }
                if not $test_passed {
                    $all_tests_passed = false
                    print $"❌ ($test_name)"
                } else {
                    print $"✅ ($test_name)"
                }

                let ctrf_test = if (not $test_passed) and ($stderr | length) > 0 {
                    create_enhanced_ctrf_test $test_name $status $duration $test_start $test_end "acceptance" --message ($stderr | str join "\n") --stdout $stdout --stderr $stderr
                } else {
                    create_enhanced_ctrf_test $test_name $status $duration $test_start $test_end "acceptance" --stdout $stdout --stderr $stderr
                }
                $test_results = ($test_results | append $ctrf_test)
            },
            {error: $err} => {
                print $"❌ Test execution failed: ($err)"
                $all_tests_passed = false
                let ctrf_test = (create_enhanced_ctrf_test "unknown_test" "failed" $duration $test_start $test_end "acceptance" --message $"Test execution error: ($err)" --stdout [] --stderr [])
                $test_results = ($test_results | append $ctrf_test)
            }
        }
    }

    let stop_time = ((date now | into int) / 1_000_000 | into int)

    print "\n================================================="
    if $all_tests_passed {
        print "All acceptance tests passed."
    } else {
        print "Some acceptance tests failed. Check output above."
    }

    print "\nGenerating CTRF report..."
    let ctrf_report = (generate_ctrf_report $test_results $start_time $stop_time)
    $ctrf_report | to json | save -f "ctrf-report-acceptance.json"
    print "CTRF report saved to ctrf-report-acceptance.json"

    $all_tests_passed
}

# ── Main ──

def main [] {
    print "Starting CouchbaseLite Plugin Acceptance Tests"
    print "================================================="

    mkdir $test_dir

    if not (couchbase_sbx_is_running) {
        print "Starting Couchbase sandbox..."
        couchbase_sbx_start
    }

    let tests = [
        { test_realtime_stream_document_events },
        { test_realtime_stream_status_events },
        { test_async_replication_no_poll_delay },
        { test_vector_index_create_and_query },
        { test_predictive_query },
    ]

    let all_passed = ($tests | run_acceptance_tests)

    print "\nCleaning up..."
    rm -rf $test_dir
    print "Cleanup complete"

    # A red job, not just a line in the log
    if not $all_passed { exit 1 }
}
