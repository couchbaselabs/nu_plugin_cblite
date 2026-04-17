#!/usr/bin/env nu

# Sync Gateway integration tests.
# These tests require a running Docker environment (Couchbase + Sync Gateway).
# Run with: nu097 cblite_sg_test.nu
# Skip these in CI environments where Docker is unavailable.

source ./setup.nu
source ./ctrf_reporter.nu
source ./test_utils.nu

# ── Suite setup / teardown ────────────────────────────────────────────────────

# Start the sandbox if not already running, load plugin config, set sync
# context, and verify SG is fully ready to accept database operations.
# Returns a record {success, stdout, stderr}.
def sg_suite_setup [] {
    mut stdout = []
    mut stderr = []

    # Start sandbox if needed
    if not (couchbase_sbx_is_running) {
        print "  Starting Couchbase sandbox..."
        let r = exec_command { couchbase_sbx_start } "Start Couchbase environment"
        $stdout = ($stdout ++ $r.stdout)
        $stderr = ($stderr ++ $r.stderr)
        if not $r.success {
            return { success: false, stdout: $stdout, stderr: $stderr }
        }
    } else {
        print "  Couchbase sandbox already running"
    }

    # Load plugin config
    let cfg = exec_command { cbm init -c $"(pwd)/" } "Load plugin configuration"
    $stdout = ($stdout ++ $cfg.stdout)
    $stderr = ($stderr ++ $cfg.stderr)
    if not $cfg.success {
        return { success: false, stdout: $stdout, stderr: $stderr }
    }

    # Set admin sync context
    let sync = exec_command { cbm-env use sync admin } "Set admin sync context"
    $stdout = ($stdout ++ $sync.stdout)
    $stderr = ($stderr ++ $sync.stderr)
    if not $sync.success {
        return { success: false, stdout: $stdout, stderr: $stderr }
    }

    # Verify SG is fully ready: probe that the admin API can create a database.
    # couchbase_sbx_run already does this via curl, but the plugin's own HTTP
    # client may need a moment longer. Retry for up to 60 s.
    # Verify both SG ports are fully ready:
    #   4985 (admin)  — can create a database via the plugin
    #   4984 (public) — accepts HTTP connections (required for WebSocket replication)
    # Verify both SG ports are fully ready:
    #   4985 (admin)  — the pre-existing 'mobile' database must be accessible
    #   4984 (public) — HTTP connection accepted (200 or 401)
    print "  Waiting for SG to be fully ready (admin 4985 + public 4984)..."
    let sg_ready = wait_for_condition 180 {
        # Check admin port: 'mobile' database must respond
        let admin_ok = try { sga db mobile; true } catch { false }
        if not $admin_ok { return false }
        # Check public port via curl
        let public_status = (curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4984/)
        ($public_status == "200" or $public_status == "401")
    }
    if not $sg_ready {
        return { success: false,
                 stdout: ["SG not ready after 180 s (admin or public port unresponsive)"],
                 stderr: [] }
    }
    print "  SG ready (admin 4985 + public 4984)"

    { success: true, stdout: $stdout, stderr: $stderr }
}

# Stop the sandbox if it is still running.
def sg_suite_teardown [] {
    print "\n  Stopping Couchbase sandbox..."
    if (couchbase_sbx_is_running) {
        couchbase_sbx_stop
        print "  Sandbox stopped"
    } else {
        print "  Sandbox already stopped"
    }
}

# ── Test 1: Replication integration (requires Sync Gateway) ──────────────────
def test_replication_integration [] {
    print "\n🧪 SG-1 Testing replication integration..."

    let test_db_local = "local_test_db"
    let test_db_remote = "remote_test_db"
    let test_dir = "./test_data"
    # Use the pre-existing 'mobile' SG database — the sandbox only has one
    # bucket so creating a second database on the same collection is not possible.
    let sg_db = "mobile"

    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    # Register local database
    let register_local = exec_command { cbm-env register cbl $test_db_local $test_dir } $"Register local database ($test_db_local)"
    $all_success = $all_success and $register_local.success
    $collected_stdout = ($collected_stdout ++ $register_local.stdout)
    $collected_stderr = ($collected_stderr ++ $register_local.stderr)

    # Use local database
    let use_local = exec_command { cbm-env use cbl $test_db_local } $"Use local database ($test_db_local)"
    $all_success = $all_success and $use_local.success
    $collected_stdout = ($collected_stdout ++ $use_local.stdout)
    $collected_stderr = ($collected_stderr ++ $use_local.stderr)

    cbm-env scope _default
    cbm-env collection _default
    # Create a local document
    let local_doc_data = '{"id": "local_doc_123", "type": "replication_test", "content": "Created locally", "timestamp": ' + (date now | into int | into string ) + '}' | from json
    let create_local_doc = exec_command { cbl doc upsert local_doc_1234 $local_doc_data -d $test_db_local -s _default -c _default } "Create local document"
    $all_success = $all_success and $create_local_doc.success
    $collected_stdout = ($collected_stdout ++ $create_local_doc.stdout)
    $collected_stderr = ($collected_stderr ++ $create_local_doc.stderr)

    # Verify the pre-existing SG database is accessible
    let sg_check = exec_command { sga db $sg_db } $"Verify SG database ($sg_db) is accessible"
    $collected_stdout = ($collected_stdout ++ $sg_check.stdout)
    $collected_stderr = ($collected_stderr ++ $sg_check.stderr)
    if not $sg_check.success {
        print $"❌ SG database ($sg_db) not accessible — skipping test"
        rm -rf $test_dir
        return { name: "test_replication_integration", success: false,
                 stdout: $collected_stdout, stderr: $collected_stderr }
    }

    # Create remote document in Sync Gateway via admin API
    let remote_doc_data = '{"type": "replication_test", "content": "Created in admin endpoint", "timestamp": ' + (date now  | into int | into string ) + '}'
    let create_remote_doc = exec_command { sga doc upsert $sg_db remote_doc_4567 --body $remote_doc_data } $"Create remote document via Sync Gateway admin API"
    $all_success = $all_success and $create_remote_doc.success
    $collected_stdout = ($collected_stdout ++ $create_remote_doc.stdout)
    $collected_stderr = ($collected_stderr ++ $create_remote_doc.stderr)

    # Start bidirectional replication
    let start_replication = exec_command { cbl replication both $sg_db "_default._default" --target-url "ws://127.0.0.1:4984" --target-username "testuser" --target-password "testpass"  } "Start bidirectional replication"
    $all_success = $all_success and $start_replication.success
    $collected_stdout = ($collected_stdout ++ $start_replication.stdout)
    $collected_stderr = ($collected_stderr ++ $start_replication.stderr)

    # Extract the replication ID so we can stop it if it times out
    let repl_id_14 = if $start_replication.success {
        $start_replication.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
    } else { "" }

    # Wait for the background replication thread to finish (max 30 s)
    let repl_finished = wait_for_replication $sg_db 180
    if not $repl_finished and ($repl_id_14 | str length) > 0 {
        try { cbl replication stop $repl_id_14 } catch { null }
        sleep 2sec
    }
    let v_finished = assert_true $repl_finished "Replication completed within timeout"
    $all_success = $all_success and $v_finished

    # Verify local document is now in remote database
    let local_doc_in_remote = exec_command { sga doc get $sg_db local_doc_1234 | get content | $in == "Created locally" } $"Verify local document exists in remote Sync Gateway"
    $all_success = $all_success and $local_doc_in_remote.success
    $collected_stdout = ($collected_stdout ++ $local_doc_in_remote.stdout)
    $collected_stderr = ($collected_stderr ++ $local_doc_in_remote.stderr)

    # Verify remote document is now in local database
    let remote_doc_in_local = exec_command { cbl doc get remote_doc_4567 -d $test_db_local -s _default -c _default | get content | $in == "Created in admin endpoint" } $"Verify remote document exists in local database"
    $all_success = $all_success and $remote_doc_in_local.success
    $collected_stdout = ($collected_stdout ++ $remote_doc_in_local.stdout)
    $collected_stderr = ($collected_stderr ++ $remote_doc_in_local.stderr)

    # No SG database cleanup needed — using the pre-existing 'mobile' database
    let cleanup_sg_db = {success: true, stdout: [], stderr: []}
    let _ = $cleanup_sg_db.success
    $collected_stdout = ($collected_stdout ++ $cleanup_sg_db.stdout)
    $collected_stderr = ($collected_stderr ++ $cleanup_sg_db.stderr)

    rm -rf $test_dir

    {
        name: "test_replication_integration",
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# ── Test 2: Unstable network replication (requires Sync Gateway) ─────────────
#
# Scenario: a field device writes sensor events locally while connectivity is
# intermittent.  The test drives three phases:
#
#   Phase 1 – online:  write a batch of local docs, push to SG, verify arrival.
#   Phase 2 – offline: stop the SG container, write more local docs.
#                      Replication must fail gracefully without data loss.
#   Phase 3 – recovery: restart SG, push accumulated offline docs, pull a doc
#                       written to SG during the outage, verify convergence.
#
# SG only supports _default._default out of the box (custom scopes require
# pre-existing CBS collections), so both sides use the default collection.
def test_unstable_network_replication [] {
    print "\n🧪 SG-2 Testing replication under unstable network conditions..."

    let db_name  = "field_device"
    # Use the pre-existing 'mobile' SG database (sandbox only has one bucket)
    let sg_db    = "mobile"
    let db_dir   = "./test_data_field"
    let coll_key = "_default._default"

    mut all_success = true
    mut stdout = []
    mut stderr = []

    # ── local database ────────────────────────────────────────────────────────

    for step in [
        { r: (exec_command { cbm-env register cbl $db_name $db_dir } $"Register local DB ($db_name)") },
        { r: (exec_command { cbm-env use cbl $db_name } $"Open ($db_name)") },
    ] {
        $all_success = $all_success and $step.r.success
        $stdout = ($stdout ++ $step.r.stdout)
        $stderr = ($stderr ++ $step.r.stderr)
    }

    # ── SG database ───────────────────────────────────────────────────────────

    # Verify the pre-existing SG database is accessible
    let sg_check = try { sga db $sg_db; true } catch { false }
    if not $sg_check {
        print $"❌ SG database ($sg_db) not accessible — skipping test"
        try { rm -rf $db_dir } catch { null }
        return { name: "test_unstable_network_replication", success: false,
                 stdout: ["SG database not accessible"], stderr: [] }
    }
    print $"✅ SG database ($sg_db) accessible"

    # ═══════════════════════════════════════════════════════════════════════════
    # PHASE 1 – online: write locally, push, verify remote arrival
    # ═══════════════════════════════════════════════════════════════════════════
    print "\n  Phase 1 – online: write locally and push"

    let phase1_docs = [
        { id: "evt_001", type: "sensor", sensor_id: "temp-01", value: 22.4, unit: "C",   status: "ok",      phase: 1 },
        { id: "evt_002", type: "sensor", sensor_id: "hum-01",  value: 58.1, unit: "%",   status: "ok",      phase: 1 },
        { id: "evt_003", type: "alert",  sensor_id: "temp-01", value: 41.0, unit: "C",   status: "warning", phase: 1 },
        { id: "evt_004", type: "sensor", sensor_id: "pres-01", value: 1013, unit: "hPa", status: "ok",      phase: 1 },
        { id: "evt_005", type: "sensor", sensor_id: "temp-01", value: 23.1, unit: "C",   status: "ok",      phase: 1 },
    ]

    for doc in $phase1_docs {
        let r = exec_command { cbl doc upsert $doc.id $doc -d $db_name -s _default -c _default } $"Write ($doc.id) locally"
        $all_success = $all_success and $r.success
        $stdout = ($stdout ++ $r.stdout); $stderr = ($stderr ++ $r.stderr)
    }

    let push1 = exec_command { cbl replication push $sg_db $coll_key --target-url "ws://127.0.0.1:4984" --target-username "testuser" --target-password "testpass" --name $db_name } "Push phase-1 docs to Sync Gateway"
    $all_success = $all_success and $push1.success
    $stdout = ($stdout ++ $push1.stdout); $stderr = ($stderr ++ $push1.stderr)
    wait_for_replication $sg_db 180 | ignore

    let phase1_count = ($phase1_docs | length)
    let remote_after_push1 = try { (sga doc list $sg_db).total_rows } catch { 0 }
    $all_success = $all_success and (assert_true ($remote_after_push1 >= $phase1_count) $"SG received all ($phase1_count) phase-1 docs [got ($remote_after_push1)]")

    # ═══════════════════════════════════════════════════════════════════════════
    # PHASE 2 – offline: stop SG, accumulate local writes, push must fail cleanly
    # ═══════════════════════════════════════════════════════════════════════════
    print "\n  Phase 2 – offline: network lost, accumulating local writes"

    couchbase_sbx_stop
    sleep 2sec

    let phase2_docs = [
        { id: "evt_006", type: "sensor", sensor_id: "temp-01", value: 24.0, unit: "C",   status: "ok",       phase: 2 },
        { id: "evt_007", type: "alert",  sensor_id: "hum-01",  value: 95.0, unit: "%",   status: "critical", phase: 2 },
        { id: "evt_008", type: "sensor", sensor_id: "pres-01", value: 998,  unit: "hPa", status: "ok",       phase: 2 },
    ]

    for doc in $phase2_docs {
        let r = exec_command { cbl doc upsert $doc.id $doc -d $db_name -s _default -c _default } $"Write ($doc.id) while offline"
        $all_success = $all_success and $r.success
        $stdout = ($stdout ++ $r.stdout); $stderr = ($stderr ++ $r.stderr)
    }

    # Attempt a push while offline — the replicator connects, fails, and returns
    # without throwing.  We verify the outcome by checking that all local docs
    # are still intact (offline writes were not lost).
    try { cbl replication push $sg_db $coll_key --target-url "ws://127.0.0.1:4984" --target-username "testuser" --target-password "testpass" --name $db_name } catch { null }
    wait_for_replication $sg_db 180 | ignore

    let phase2_count  = ($phase2_docs | length)
    let total_written = $phase1_count + $phase2_count
    let local_after_offline = try { cbl doc list -d $db_name -s _default -c _default | length } catch { 0 }
    $all_success = $all_success and (assert_true ($local_after_offline >= $total_written) $"All ($local_after_offline) local docs intact after offline push [expected >= ($total_written)]")

    # ═══════════════════════════════════════════════════════════════════════════
    # PHASE 3 – recovery: SG back online, push accumulated writes, pull remote doc
    # ═══════════════════════════════════════════════════════════════════════════
    print "\n  Phase 3 – recovery: network restored, syncing"

    let restart = exec_command { couchbase_sbx_start } "Restart Couchbase environment"
    $all_success = $all_success and $restart.success
    $stdout = ($stdout ++ $restart.stdout); $stderr = ($stderr ++ $restart.stderr)

    # Re-establish sync context after sandbox restart
    let resync = exec_command { cbm-env use sync admin } "Re-set admin sync context after restart"
    $all_success = $all_success and $resync.success
    $stdout = ($stdout ++ $resync.stdout); $stderr = ($stderr ++ $resync.stderr)

    # After sandbox restart, 'mobile' database is recreated automatically by the sandbox.
    # Wait for it to be accessible again before resuming replication.
    let sg_back = wait_for_condition 180 {
        try { sga db $sg_db; true } catch { false }
    }
    let sg_recreate = {success: $sg_back, stdout: [], stderr: []}
    if $sg_back { print $"✅ SG database ($sg_db) accessible after restart" } else { print $"❌ SG database ($sg_db) not accessible after restart" }
    $all_success = $all_success and $sg_back

    # Simulate a command doc written directly to SG during the outage
    # (e.g. an operator queuing a recalibration for the device to pick up)
    let remote_doc = exec_command {
        sga doc upsert $sg_db evt_remote_999 --body '{"type":"command","action":"recalibrate","sensor_id":"temp-01","phase":3}'
    } "Write remote command doc to SG (simulates update during outage)"
    $all_success = $all_success and $remote_doc.success
    $stdout = ($stdout ++ $remote_doc.stdout); $stderr = ($stderr ++ $remote_doc.stderr)

    # Push all accumulated offline docs to SG
    let push_recovery = exec_command { cbl replication push $sg_db $coll_key --target-url "ws://127.0.0.1:4984" --target-username "testuser" --target-password "testpass" --name $db_name } "Push accumulated offline docs to Sync Gateway"
    $all_success = $all_success and $push_recovery.success
    $stdout = ($stdout ++ $push_recovery.stdout); $stderr = ($stderr ++ $push_recovery.stderr)
    wait_for_replication $sg_db 180 | ignore

    # Pull the remote command doc down to the local DB
    let pull_recovery = exec_command { cbl replication pull $sg_db $coll_key --target-url "ws://127.0.0.1:4984" --target-username "testuser" --target-password "testpass" --name $db_name } "Pull remote command doc from Sync Gateway"
    $all_success = $all_success and $pull_recovery.success
    $stdout = ($stdout ++ $pull_recovery.stdout); $stderr = ($stderr ++ $pull_recovery.stderr)
    wait_for_replication $sg_db 180 | ignore

    # SG must now have all phase-1 + phase-2 docs (re-pushed after restart)
    let remote_after_recovery = try { (sga doc list $sg_db).total_rows } catch { 0 }
    $all_success = $all_success and (assert_true ($remote_after_recovery >= $total_written) $"SG has all ($total_written) device docs after recovery push [got ($remote_after_recovery)]")

    # The remote command doc must now exist in the local DB
    let pulled_doc_exists = try { cbl doc exist evt_remote_999 -d $db_name -s _default -c _default } catch { false }
    $all_success = $all_success and (assert_true $pulled_doc_exists "Remote command doc pulled to local DB after recovery")

    # Local and remote doc counts must match (full convergence)
    let local_final  = try { cbl doc list -d $db_name -s _default -c _default | length } catch { 0 }
    let remote_final = try { (sga doc list $sg_db).total_rows } catch { 0 }
    $all_success = $all_success and (assert_true ($local_final == $remote_final) $"Converged: local=($local_final) remote=($remote_final)")

    # ── cleanup ───────────────────────────────────────────────────────────────
    # No SG database cleanup — using the pre-existing 'mobile' database
    try { rm -rf $db_dir } catch { null }

    {
        name: "test_unstable_network_replication",
        success: $all_success,
        stdout: $stdout,
        stderr: $stderr
    }
}

let sg_tests = [
    { test_replication_integration },
    { test_unstable_network_replication },
]

def main [
    --only: string = ""  # Run only the named test function
] {
    print "🚀 Starting CouchbaseLite Sync Gateway Integration Tests"
    print "========================================================="

    # ── Suite setup ───────────────────────────────────────────────────────────
    print "\n⚙️  Suite setup..."
    let setup = sg_suite_setup
    if not $setup.success {
        print "❌ Suite setup failed — aborting SG tests"
        print ($setup.stdout | str join "\n")
        exit 1
    }
    print "✅ Suite ready\n"

    # ── Run tests ─────────────────────────────────────────────────────────────
    if ($only | str length) > 0 {
        let results = $sg_tests | each { |t| do $t }
        let matched = $results | where { |r| ($r | get name? | default "") == $only }
        if ($matched | is-empty) {
            let names = $results | each { |r| $r | get name? | default "?" } | str join ", "
            print $"❌ No test named '($only)'. Available: ($names)"
            sg_suite_teardown
            exit 1
        }
        let target = $sg_tests | enumerate | each { |entry|
            let r = do $entry.item
            if ($r | get name? | default "") == $only { $entry.item } else { null }
        } | where { |x| $x != null } | first
        [$target] | run_tests --report "ctrf-report-sg.json"
    } else {
        $sg_tests | run_tests --report "ctrf-report-sg.json"
    }

    # ── Suite teardown ────────────────────────────────────────────────────────
    sg_suite_teardown
}

# Test 16: Replication registry (list / stop / data arrival) — no network required
#
# Uses database-to-database replication between two local CBL databases so the
# test runs without Sync Gateway.  Two phases:
#
