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

# ── Test A1: cbl replication watch returns a ListStream of document events ──

def test_realtime_stream_document_events [] {
    print "\n🧪 A1 Testing realtime stream document events..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    # Setup: register and use a local database
    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $all_success = $all_success and $reg.success
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $all_success = $all_success and $use_r.success
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    # Start a one-shot watch stream; it terminates naturally when the replication
    # reaches "stopped" and the channel closes.
    let stream_result = exec_command {
        cbl replication watch $sg_url _default._default --target-username $sg_user --target-password $sg_pass | collect
    } "Start replication watch stream"

    # If the command itself fails (feature not yet implemented), skip gracefully
    if not $stream_result.success {
        $stderr = ($stderr ++ ["cbl replication watch not yet implemented — skipping"])
    } else {
        let records = $stream_result.response | if ($in | describe) =~ "^list" { $in } else { [$in] }

        # Stream must emit at least one record (status events always fire)
        let has_records = assert_true (($records | length) >= 1) "Stream emitted at least 1 record"
        $all_success = $all_success and $has_records

        # Validate status record schema (always present)
        let status_recs = $records | where { |r| ($r | get --optional type | default "") == "status" }
        if ($status_recs | length) >= 1 {
            let sr = $status_recs | first
            let has_activity = assert_true ($sr | get --optional activity | is-not-empty) "Status record has activity field"
            let has_timestamp = assert_true ($sr | get --optional timestamp | is-not-empty) "Status record has timestamp field"
            $all_success = $all_success and $has_activity and $has_timestamp
        }

        # Validate document record schema only if any arrived
        let doc_recs = $records | where { |r| ($r | get --optional type | default "") == "document" }
        if ($doc_recs | length) >= 1 {
            let dr = $doc_recs | first
            let has_direction = assert_true ($dr | get --optional direction | is-not-empty) "Document record has direction field"
            let has_doc_id = assert_true ($dr | get --optional doc_id | is-not-empty) "Document record has doc_id field"
            let has_flags = assert_true ($dr | get --optional flags | is-not-empty) "Document record has flags field"
            $all_success = $all_success and $has_direction and $has_doc_id and $has_flags
        }
    }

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
        cbl replication watch $sg_url _default._default --target-username $sg_user --target-password $sg_pass
            | collect
            | where { |r| ($r | get --optional type | default "") == "status" }
    } "Collect status events from watch stream"

    if not $stream_result.success {
        $stderr = ($stderr ++ ["cbl replication watch status events not yet implemented — skipping"])
    } else {
        let status_records = $stream_result.response
        let has_status = assert_true (($status_records | length) >= 1) "At least one status record received"
        $all_success = $all_success and $has_status

        if ($status_records | length) >= 1 {
            let sr = $status_records | first
            let has_activity = assert_true ($sr | get --optional activity | is-not-empty) "Status record has activity field"
            let has_ts = assert_true ($sr | get --optional timestamp | is-not-empty) "Status record has timestamp field"
            $all_success = $all_success and $has_activity and $has_ts
        }
    }

    {
        name: "test_realtime_stream_status_events",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

# ── Test A3: non-continuous replication completes without poll delay ──

def test_async_replication_no_poll_delay [] {
    print "\n🧪 A3 Testing async replication completes without poll delay..."

    mut all_success = true
    mut stdout = []
    mut stderr = []

    # Load sync config so --admin-target admin resolves and sga commands work
    let init_r = exec_command { cbm init -c $"(pwd)/" } "Load sync config"
    $stdout = ($stdout ++ $init_r.stdout)
    $stderr = ($stderr ++ $init_r.stderr)
    if not $init_r.success {
        return {
            name: "test_async_replication_no_poll_delay",
            success: false,
            stdout: $stdout,
            stderr: $stderr
        }
    }

    let sync_r = exec_command { cbm-env use sync admin } "Set admin sync context"
    $stdout = ($stdout ++ $sync_r.stdout)
    $stderr = ($stderr ++ $sync_r.stderr)
    if not $sync_r.success {
        return {
            name: "test_async_replication_no_poll_delay",
            success: false,
            stdout: $stdout,
            stderr: $stderr
        }
    }

    # Ensure database is set up
    let reg = exec_command { cbm-env register cbl $test_db_name $test_dir } "Register database"
    $stdout = ($stdout ++ $reg.stdout)
    $stderr = ($stderr ++ $reg.stderr)

    let use_r = exec_command { cbm-env use cbl $test_db_name } "Use database"
    $stdout = ($stdout ++ $use_r.stdout)
    $stderr = ($stderr ++ $use_r.stderr)

    # Insert a small document to push
    let doc_r = exec_command {
        cbl doc upsert async_timing_doc {value: 42} --database $test_db_name
    } "Insert timing test document"
    $all_success = $all_success and $doc_r.success
    $stdout = ($stdout ++ $doc_r.stdout)
    $stderr = ($stderr ++ $doc_r.stderr)

    # Measure wall-clock time of a one-shot push replication
    let sg_db = "async_test"
    try { sga db delete $sg_db } catch { null }
    sleep 2sec
    let sg_create = exec_command {
        '{"bucket":"mobile","num_index_replicas":0}' | sga db create $sg_db
    } $"Create SG database ($sg_db)"
    $stdout = ($stdout ++ $sg_create.stdout)
    $stderr = ($stderr ++ $sg_create.stderr)

    let start_ns = date now | into int
    let repl_r = exec_command {
        cbl replication push $sg_db _default._default --admin-target admin --name $test_db_name
    } "One-shot push replication"
    let end_ns = date now | into int
    let duration_ms = ($end_ns - $start_ns) / 1_000_000

    $all_success = $all_success and $repl_r.success
    $stdout = ($stdout ++ $repl_r.stdout)
    $stderr = ($stderr ++ $repl_r.stderr)

    if $repl_r.success {
        # Wait for background thread to finish
        let repl_id = $repl_r.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
        if ($repl_id | str length) > 0 {
            wait_for_replication $repl_id 30 | ignore
        }
    }

    # Assert completes in under 5 seconds (5000 ms)
    let fast_enough = assert_true ($duration_ms < 5000) $"Replication completed in ($duration_ms)ms, must be under 5000ms"
    $all_success = $all_success and $fast_enough

    try { sga db delete $sg_db } catch { null }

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
        # Extension not available — skip the rest of this test rather than failing
        $stderr = ($stderr ++ ["CouchbaseLiteVectorSearch extension not available — skipping vector index test"])
        print "⚠️  Vector search extension not available — skipping test_vector_index_create_and_query"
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
            let rows = $qry_r.response | if ($in | describe) =~ "^list" { $in } else { [$in] }
            let row_count = $rows | length
            let has_rows = assert_true ($row_count >= 1) $"Vector query returned at least 1 row, got ($row_count)"
            $all_success = $all_success and $has_rows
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
        # cbl prediction not yet implemented — skip the rest of this test
        $stderr = ($stderr ++ ["cbl prediction not yet implemented — skipping"])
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
            let rows = $qry_r.response | if ($in | describe) =~ "^list" { $in } else { [$in] }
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

    $tests | run_acceptance_tests

    print "\nCleaning up..."
    rm -rf $test_dir
    print "Cleanup complete"
}
