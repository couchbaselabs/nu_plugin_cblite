#!/usr/bin/env nu

# Import setup helpers
source ./setup.nu
source ./ctrf_reporter.nu
source ./test_utils.nu

# Test configuration
let test_db_name = "memory"
let test_db2_name = "memory2"
let test_dir = "./test_data"
let db1_schema_export = $"($test_dir)/db1_schema_export.json"

# Test 1: Initialize plugin and verify status
def test_plugin_initialization [] {
    print "\n🧪 1 Testing plugin initialization..."

    let init_success = exec_command { cbm init } "Plugin initialization"

    let status_result = exec_command { cbm status } "Plugin status check"
    let status_value = if $status_result.success {
        $status_result.response | into string | str trim | str contains "true"
    } else {
        false
    }
    let status_success = assert_true $status_value "Plugin status check"

    # Return test result with collected output
    {
        name: "test_plugin_initialization",
        success: ($init_success.success and $status_success),
        stdout: ($init_success.stdout ++ $status_result.stdout),
        stderr: ($init_success.stderr ++ $status_result.stderr)
    }
}

# Test 2: Create memory database
def test_create_memory_database [] {
    print "\n🧪 2 Testing memory database creation..."

    # Wipe any database left from a previous run so tests start from a clean state.
    mkdir $test_dir
    rm -rf $"($test_dir)/($test_db_name).cblite2"

    # Register and open a fresh handle to the newly created database.
    let register_success = exec_command { cbm-env register cbl $test_db_name $test_dir } $"Register ($test_db_name) database"
    # Use must come after register so the active handle points at the new file.
    let use_success = exec_command { cbm-env use cbl $test_db_name } $"Use ($test_db_name) database"

    # Verify database exists
    let exists_result = exec_command { cbl db exists $test_db_name $test_dir } $"Check if database ($test_db_name) exists"
    let exists_value = if $exists_result.success {
        $exists_result.response | into string | str trim | str contains "true"
    } else {
        false
    }

    let exists_success = assert_true $exists_value $"Database ($test_db_name) exists"

    # Return test result with collected output
    {
        name: "test_create_memory_database",
        success: ($register_success.success and $use_success.success and $exists_success),
        stdout: ($register_success.stdout ++ $use_success.stdout ++ $exists_result.stdout),
        stderr: ($register_success.stderr ++ $use_success.stderr ++ $exists_result.stderr)
    }
}

# Test 3: Add scopes and collections
def test_scopes_and_collections [] {
    print "\n🧪 3 Testing scopes and collections creation..."


    # Add query collection in semcache scope
    let query_success = exec_command { cbl collection create semcache query } "Create query collection in semcache"

    # Add conversation collection in rag scope
    let conversation_success = exec_command { cbl collection create rag conversation } "Create conversation collection in rag"

    # Add documentation collection in rag scope
    let docs_success = exec_command { cbl collection create rag documentation } "Create documentation collection in rag"

    let scope_exist = exec_command {cbl scope | where name in ["rag", "semcache"] | length | $in == 2 } "Scopes exists"
    let verify_scope_exist = assert_true $scope_exist.response "Scope exists"

    let collection_exist = exec_command { cbm-env use cbl $test_db_name; cbm-env scope rag; cbl collection | where name in ["documentation", "conversation"] | length | $in == 2 } "Verify collections exist in rag scope"
    let verify_collection_exist = assert_true $collection_exist.response "Collections exists"

    # Return test result with collected output
    {
        name: "test_scopes_and_collections",
        success: ($query_success.success and $conversation_success.success and $docs_success.success and $scope_exist.success and $verify_scope_exist and $verify_collection_exist),
        stdout: ($query_success.stdout ++ $conversation_success.stdout ++ $docs_success.stdout ++ $scope_exist.stdout ++ $collection_exist.stdout),
        stderr: ($query_success.stderr ++ $conversation_success.stderr ++ $docs_success.stderr ++ $scope_exist.stderr ++ $collection_exist.stderr)
    }
}

# Test 4: Export memory database structure
def test_export_structure [] {
    print "\n🧪 4 Testing database structure export..."

    let export_success = exec_command { cbl schema export -o $db1_schema_export} "Export database structure"

    # Return test result with collected output
    {
        name: "test_export_structure",
        success: $export_success.success,
        stdout: $export_success.stdout,
        stderr: $export_success.stderr
    }
}

# Test 5: Create memory2 database and import structure
def test_create_and_import_memory2 [] {
    print "\n🧪 5 Testing memory2 database creation and import..."

    # Create memory2 database
    # Create memory database (assuming this creates a new database)
    let register_success = exec_command { cbm-env register cbl $test_db2_name $test_dir } $"Register ($test_db2_name) database"
    let use_success = exec_command { cbm-env use cbl $test_db2_name  } $"Use ($test_db2_name) database"

    # Import structure into memory2
    let import_success = exec_command { cbl schema import $db1_schema_export --database $test_db2_name } "Import structure into memory2"
    # Export memory2 and compare (basic check)
    let export2_success = exec_command { cbl schema export --database $test_db2_name } "Export memory2 structure"
    let schema_compared = exec_command { (cbl schema export --database $test_db2_name  | from json | reject database ) == ( open  $db1_schema_export | reject database )} "Verify schemas are identical"
    let verify_identical_schemas = assert_true $schema_compared.response "Schemas are identicals?"

    # Return test result with collected output
    {
        name: "test_create_and_import_memory2",
        success: ($register_success.success and $use_success.success and $import_success.success and $export2_success.success and $schema_compared.success and $verify_identical_schemas),
        stdout: ($register_success.stdout ++ $use_success.stdout ++ $import_success.stdout ++ $export2_success.stdout ++ $schema_compared.stdout),
        stderr: ($register_success.stderr ++ $use_success.stderr ++ $import_success.stderr ++ $export2_success.stderr ++ $schema_compared.stderr)
    }
}

# Test 6: Delete collections from memory2
def test_delete_collections [] {
    print "\n🧪 6 Testing collection deletion..."
    cbm-env use cbl $test_db2_name
    # Delete rag collections from memory2
    let delete_docs_success = exec_command { cbl collection delete rag documentation } "Delete rag.documentation from memory2"
    let delete_conv_success = exec_command { cbl collection delete rag conversation  } "Delete rag.conversation from memory2"
    let delete_verification = exec_command { cbl scope | where name == 'rag' | is-empty  } "Verify rag scope has been deleted in memory2"

    let verif_del_verif = assert_true $delete_verification.response "Collections deleted?"

    # Return test result with collected output
    {
        name: "test_delete_collections",
        success: ($delete_docs_success.success and $delete_conv_success.success and $verif_del_verif),
        stdout: ($delete_docs_success.stdout ++ $delete_conv_success.stdout ++ $delete_verification.stdout),
        stderr: ($delete_docs_success.stderr ++ $delete_conv_success.stderr ++ $delete_verification.stderr)
    }
}

# Test 7: Import sample data
def test_import_sample_data [] {
    print "\n🧪 7 Testing sample data import..."

    # Import sample conversation data in rag.conversation
    let conversation_data = '[
        {"id": "conv_1", "type": "conversation", "content": "Hello, how are you?", "timestamp": "2024-01-01T00:00:00Z"},
        {"id": "conv_2", "type": "conversation", "content": "I am doing well, thank you!", "timestamp": "2024-01-01T00:01:00Z"}
    ]' | from json

    let import_conv_success = exec_command { $conversation_data | cbl doc import -s rag -c conversation -d $test_db_name } "Import conversation data"

    # Import sample documentation data in rag.documentation
    let docs_data = '[
        {"id": "doc_1", "type": "documentation", "title": "Getting Started", "content": "This is a getting started guide"},
        {"id": "doc_2", "type": "documentation", "title": "API Reference", "content": "Complete API documentation"}
    ]'| from json

    let import_docs_success = exec_command { $docs_data | cbl doc import -s rag -c documentation -d $test_db_name } "Import documentation data"

    # Return test result with collected output
    {
        name: "test_import_sample_data",
        success: ($import_conv_success.success and $import_docs_success.success),
        stdout: ($import_conv_success.stdout ++ $import_docs_success.stdout),
        stderr: ($import_conv_success.stderr ++ $import_docs_success.stderr)
    }
}

# Test 8: Test document operations
def test_document_operations [] {
    print "\n🧪 8 Testing document operations..."

    # Clean up any leftover docs from a previous run, using explicit parameters
    # on every call so context drift between tests can't cause false positives.
    try { cbl doc remove new_doc    -d $test_db_name -s rag -c conversation } catch { null }
    try { cbl doc remove upsert_doc -d $test_db_name -s rag -c conversation } catch { null }

    let commands = [
        {command: { cbl doc get    doc_1   -d $test_db_name -s rag -c documentation }, message: "Get document doc_1"},
        {command: { cbl doc exist  doc_1   -d $test_db_name -s rag -c documentation }, message: "Check if document doc_1 exists"},
        {command: { cbl doc list           -d $test_db_name -s rag -c documentation | length | $in == 2 }, message: "List documents in rag.documentation"},
        {command: { cbl doc insert new_doc ('{"id": "new_doc", "type": "test", "content": "This is a test document"}' | from json) -d $test_db_name -s rag -c conversation }, message: "Insert new document"},
        {command: { try { cbl doc insert new_doc ('{"id": "new_doc", "type": "test", "content": "This is a test document"}' | from json) -d $test_db_name -s rag -c conversation ; false } catch { true } }, message: "Try to insert duplicate document (should fail)"},
        {command: { cbl doc upsert upsert_doc ('{"id": "upsert_doc", "type": "test", "content": "This is an upsert test"}' | from json)         -d $test_db_name -s rag -c conversation }, message: "Upsert document"},
        {command: { cbl doc upsert upsert_doc ('{"id": "upsert_doc", "type": "test", "content": "This is an updated upsert test"}' | from json)  -d $test_db_name -s rag -c conversation }, message: "Upsert document again"},
        {command: { cbl doc remove new_doc    -d $test_db_name -s rag -c conversation }, message: "Remove inserted document"},
        {command: { cbl doc remove upsert_doc -d $test_db_name -s rag -c conversation }, message: "Remove upserted document"},
        {command: { cbl doc exist  new_doc    -d $test_db_name -s rag -c conversation }, message: "Check if inserted document no longer exists"},
        {command: { cbl doc exist  upsert_doc -d $test_db_name -s rag -c conversation }, message: "Check if upserted document no longer exists"},
    ]

    exec_commands "test_document_operations" $commands
}

# Test 9: Test query operations and indexing
def test_query_and_indexing [] {
    print "\n🧪 9 Testing query operations and indexing..."

    let commands = [
        {command: { cbl query $"SELECT * FROM rag.conversation WHERE type = \"conversation\" LIMIT 5" -d $test_db_name }, message: "Query conversation"},
        {command: { cbl index create type_idx -s rag -c conversation '[".type"]' -d $test_db_name }, message: "Create index for conversation"},
        {command: { cbl query $"SELECT * FROM rag.conversation WHERE type = \"conversation\" LIMIT 5" -d $test_db_name }, message: "Query conversation with index"},
    ]

    exec_commands "test_query_and_indexing" $commands
}

# Test 10: Close plugin and verify status
def test_plugin_closure [] {
    print "\n🧪 10 Testing plugin closure..."

    let close_success = exec_command { cbm close } "Close plugin"
    let status_result = exec_command { cbm status } "Check plugin status after close"
    print $status_result
    let status_success = assert_true (not $status_result.response) "Plugin status is closed"

    # Return test result with collected output
    {
        name: "test_plugin_closure",
        success: ($close_success.success and $status_success),
        stdout: ($close_success.stdout ++ $status_result.stdout),
        stderr: ($close_success.stderr ++ $status_result.stderr)
    }
}

# Test 11: Database existence operations
def test_database_operations [] {
    print "\n🧪 11 Testing database operations..."

    let commands = [
        {command: { cbl db exists $test_db2_name $test_dir }, message: $"Check if database ($test_db2_name) exists"},
        {command: { cbl db delete $test_db2_name $test_dir }, message: $"Delete ($test_db2_name) database"},
        {command: { cbl db exists $test_db2_name $test_dir }, message: $"Check if database ($test_db2_name) no longer exists"}
    ]

    exec_commands "test_database_operations" $commands
}

# Test 12: Document expiration operations
def test_expiration_operations [] {
    print "\n🧪 12 Testing document expiration operations..."

    let test_data = '{"id": "exp_test_doc", "type": "expiration_test", "content": "Document for expiration testing"}' | from json
    let short_exp_doc_data = '{"id": "short_exp_doc", "type": "short_expiration_test", "content": "Document that will expire soon"}' | from json
    let future_datetime = ((date now | into int) + 100000000000) | into datetime | format date '%Y-%m-%dT%H:%M:%SZ'

    let commands = [
        {command: { cbl doc upsert exp_test_doc $test_data -d $test_db_name -s rag -c documentation }, message: "Insert test document for expiration operations"},
        {command: { cbl doc set-expiration exp_test_doc 30d -d $test_db_name -s rag -c documentation }, message: "Set expiration for 30 days"},
        {command: { cbl doc get-expiration exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Get expiration time"},
        {command: { cbl doc remove-expiration exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Remove expiration"},
        {command: { cbl doc get-expiration exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Get expiration time after removal"},
        {command: { cbl doc set-expiration exp_test_doc $future_datetime -d $test_db_name -s rag -c documentation }, message: $"Set expiration to specific datetime ($future_datetime)"},
        {command: { cbl doc get-expiration exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Get expiration time after datetime set"},
        {command: { cbl doc upsert short_exp_doc $short_exp_doc_data -d $test_db_name -s rag -c documentation }, message: "Create document for short expiration test"},
        {command: { cbl doc set-expiration short_exp_doc 2s -d $test_db_name -s rag -c documentation }, message: "Set expiration for 2 seconds"},
        {command: { cbl doc exist short_exp_doc -d $test_db_name -s rag -c documentation }, message: "Check if document exists before expiration"},
        {command: { sleep 5sec }, message: "Wait for expiration"},
        {command: { cbl doc exist short_exp_doc -d $test_db_name -s rag -c documentation }, message: "Check if document has been deleted after expiration"},
        {command: { cbl doc remove-expiration exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Remove expiration"},
        {command: { cbl doc remove exp_test_doc -d $test_db_name -s rag -c documentation }, message: "Remove test document"},
    ]

    exec_commands "test_expiration_operations" $commands
}

# Test: change watching (collection changes and live query)
#
# `cbl watch` streams until it has seen --max-events events or --timeout passed, so it runs in a
# background job that saves what it saw, while the foreground writes documents.
def test_watch [] {
    print "\n🧪 Testing change watching..."

    let changes_file = $"($test_dir)/watch_changes.nuon"
    let live_file = $"($test_dir)/watch_live.nuon"
    rm -f $changes_file $live_file
    let doc1 = '{"id": "watch_doc1", "type": "watch_test"}' | from json
    let doc2 = '{"id": "watch_doc2", "type": "watch_test"}' | from json

    let commands = [
        {command: { job spawn { cbl watch -d $test_db_name -s rag -c documentation --max-events 1 --timeout 20sec | to nuon | save -f $changes_file } | ignore }, message: "Start watching the collection"},
        {command: { job spawn { cbl watch -d $test_db_name --query 'SELECT META().id AS id FROM rag.documentation WHERE type = "watch_test"' --max-events 3 --timeout 20sec | to nuon | save -f $live_file } | ignore }, message: "Start a live query"},
        {command: { sleep 1500ms }, message: "Let the listeners register"},
        {command: { cbl doc upsert watch_doc1 $doc1 -d $test_db_name -s rag -c documentation }, message: "Insert a document"},
        {command: { sleep 1sec }, message: "Let the first change settle"},
        {command: { cbl doc upsert watch_doc2 $doc2 -d $test_db_name -s rag -c documentation }, message: "Insert a second document"},
        {command: {
            if not (wait_for_condition 25 { ($changes_file | path exists) and ($live_file | path exists) }) {
                error make {msg: "the watchers did not finish"}
            }
            let changes = open $changes_file
            let ids = $changes | where type == "change" | get doc_ids | flatten
            if not ("watch_doc1" in $ids) { error make {msg: $"change event without watch_doc1: ($changes | to nuon)"} }
            let live = open $live_file | where type == "results"
            if ($live | length) < 3 { error make {msg: $"expected 3 result sets (initial, then one per insert), got ($live | to nuon)"} }
            let last_ids = $live | last | get rows | get id
            if not (("watch_doc1" in $last_ids) and ("watch_doc2" in $last_ids)) { error make {msg: $"live query missed documents: ($last_ids | to nuon)"} }
            "watch events received"
        }, message: "Collection changes and live query results arrive"},
        {command: {
            let types = cbl watch -d $test_db_name -s rag -c documentation --heartbeat 300ms --timeout 1500ms | get type | uniq
            if $types != ["heartbeat"] { error make {msg: $"expected only heartbeats while idle, got ($types | to nuon)"} }
            "heartbeats while idle"
        }, message: "An idle watch with --heartbeat emits heartbeat events"},
        {command: { cbl watch -d $test_db_name -s rag -c missing_collection --max-events 1 --timeout 2sec }, message: "Watching a missing collection is an error", expect_error: true},
        {command: { cbl doc remove watch_doc1 -d $test_db_name -s rag -c documentation }, message: "Remove first test document"},
        {command: { cbl doc remove watch_doc2 -d $test_db_name -s rag -c documentation }, message: "Remove second test document"},
    ]

    # The missing-collection check must fail: turn its error into success
    let commands = $commands | each { |c|
        if ($c | get -o expect_error | default false) {
            {command: { try { do $c.command; error make {msg: "expected an error"} } catch { |e| if $e.msg == "expected an error" { error make {msg: "no error for a missing collection"} } else { "failed as expected" } } }, message: $c.message}
        } else { $c }
    }

    exec_commands "test_watch" $commands
}

# Test: full-text search (index, search on words, context and flags)
def test_fts [] {
    print "\n🧪 Testing full-text search..."

    let doc1 = {title: "Intro to Rust", body: "Rust is a systems programming language"}
    let doc2 = {title: "Nushell tips", body: "Pipelines of structured data in your shell"}
    let doc3 = {title: "Databases", body: "Rust engines that run in process"}

    let commands = [
        {command: { cbl doc upsert fts_doc1 $doc1 -d $test_db_name -s rag -c documentation }, message: "Insert the first article"},
        {command: { cbl doc upsert fts_doc2 $doc2 -d $test_db_name -s rag -c documentation }, message: "Insert the second article"},
        {command: { cbl doc upsert fts_doc3 $doc3 -d $test_db_name -s rag -c documentation }, message: "Insert a third article that mentions rust once"},
        {command: { cbl fts index create fts_test_idx ["title", "body"] -d $test_db_name -s rag -c documentation }, message: "Create a full-text index"},
        {command: { cbl fts index list -d $test_db_name -s rag -c documentation }, message: "List full-text indexes"},
        {command: {
            let ids = cbl fts search fts_test_idx "rust" -d $test_db_name -s rag -c documentation | get id
            if $ids != ["fts_doc1", "fts_doc3"] { error make {msg: $"expected [fts_doc1, fts_doc3] (best match first), got ($ids | to nuon)"} }
            $ids
        }, message: "A word is found in the matching documents, best match first"},
        {command: {
            let ids = cbl fts search fts_test_idx "structured shell" -d $test_db_name -s rag -c documentation | get id
            if $ids != ["fts_doc2"] { error make {msg: $"expected [fts_doc2], got ($ids | to nuon)"} }
            $ids
        }, message: "Several words are all required"},
        {command: {
            let hits = cbl fts search fts_test_idx "nothing like this" -d $test_db_name -s rag -c documentation
            if ($hits | length) != 0 { error make {msg: "expected no hits"} }
            "no hits"
        }, message: "A search without a match is empty"},
        {command: { cbl fts index create fts_accent_idx ["title"] -d $test_db_name -s rag -c documentation --language en --ignore-accents true }, message: "Create an index with a language and accents ignored"},
        {command: { cbl fts index delete fts_accent_idx -d $test_db_name -s rag -c documentation }, message: "Delete that index"},
        {command: { cbl fts index delete fts_test_idx -d $test_db_name -s rag -c documentation }, message: "Delete the full-text index"},
        {command: { cbl doc remove fts_doc1 -d $test_db_name -s rag -c documentation }, message: "Remove the first article"},
        {command: { cbl doc remove fts_doc2 -d $test_db_name -s rag -c documentation }, message: "Remove the second article"},
        {command: { cbl doc remove fts_doc3 -d $test_db_name -s rag -c documentation }, message: "Remove the third article"},
    ]

    exec_commands "test_fts" $commands
}
# Test 27: the pipeline of examples/07-machine-telemetry: a batch of readings written with one
# `cbl doc import`, an aggregate query that calls a model inside the query, and a time to live.
def test_telemetry [] {
    print "\n🧪 27 Testing the telemetry pipeline (batch import, aggregate PREDICTION())..."

    let model = "../examples/07-machine-telemetry/model.onnx"
    # 60 readings: press-a stays cool, press-b is hot and shakes. risk = sigmoid(temp*0.08 + vib_avg*0.9 + vib_max*0.3 - 9)
    let rows = (0..<60 | each { |i|
        let hot = ($i mod 2) == 1
        {id: $"tele-($i)", machine: (if $hot { "press-b" } else { "press-a" }), ts: $i, temp: (if $hot { 85.0 } else { 65.0 }), vib: (if $hot { 3.5 } else { 1.0 })}
    })
    let q = 'SELECT machine, PREDICTION(tele_risk, {"input": [AVG(temp), AVG(vib), MAX(vib)]}).score AS risk FROM rag.documentation WHERE META().id LIKE "tele-%" GROUP BY machine ORDER BY machine'

    let commands = [
        {command: { cbl prediction register tele_risk --onnx $model | ignore }, message: "Register the risk model"},
        {command: {
            let before = (cbl query 'SELECT COUNT(*) AS n FROM rag.documentation' -d $test_db_name | get n)
            $rows | cbl doc import -d $test_db_name -s rag -c documentation | ignore
            let after = (cbl query 'SELECT COUNT(*) AS n FROM rag.documentation' -d $test_db_name | get n)
            expect_eq ($after - $before) 60 "the readings stored by one batch"
            "imported"
        }, message: "Store 60 readings with one batch"},
        {command: {
            let r = (cbl query $q -d $test_db_name)
            expect_eq ($r | length) 2 "one row per machine"
            expect_eq ($r.0.risk | math round --precision 2) 0.07 "the risk of the cool machine"
            expect_eq ($r.1.risk | math round --precision 2) 0.88 "the risk of the hot machine"
            $r
        }, message: "One query: averages per machine and the model's risk"},
        {command: { cbl doc set-expiration tele-1 1h -d $test_db_name -s rag -c documentation }, message: "Give a reading a time to live"},
        {command: {
            let e = (cbl doc get-expiration tele-1 -d $test_db_name -s rag -c documentation)
            if ($e | is-empty) { error make {msg: "expected an expiration time"} }
            $e
        }, message: "The time to live is stored"},
        {command: {
            for i in 0..<60 { cbl doc remove $"tele-($i)" -d $test_db_name -s rag -c documentation | ignore }
            cbl prediction unregister tele_risk | ignore
        }, message: "Clean up"},
    ]

    exec_commands "test_telemetry" $commands
}
# Test 13: Blob operations
def test_blob_operations [] {
    print "\n🧪 13 Testing blob operations..."

    let test_data = '{"id": "blob_test_doc", "name": "Test Document", "content": "Initial content"}' | from json
    let test_blob_path = $"($test_dir)/test_image.png"

    let commands = [
        {command: { cbl doc upsert blob_test_doc $test_data -d $test_db_name -s rag -c documentation }, message: "Insert test document for blob operations"},
        {command: { echo "fake png content" | save -f $test_blob_path }, message: "Create a test file for the blob"},
        {command: { cbl blob create blob_test_doc attachment $test_blob_path "image/png" -d $test_db_name -s rag -c documentation }, message: "Create blob from file"},
        {command: { sleep 5sec }, message: "Wait for blob operations"},
        {command: { cbl blob info blob_test_doc attachment -d $test_db_name -s rag -c documentation }, message: "Get blob info"},
        {command: { cbl blob delete blob_test_doc attachment -d $test_db_name -s rag -c documentation }, message: "Delete blob"},
        {command: { sleep 2sec }, message: "Wait for blob deletion"},
        {command: { cbl doc exist blob_test_doc -d $test_db_name -s rag -c documentation }, message: "Check if document still exists"},
        {command: { cbl doc remove blob_test_doc -d $test_db_name -s rag -c documentation }, message: "Remove test document"},
    ]

    exec_commands "test_blob_operations" $commands
}

# Test 14: Replication registry (list / stop / data arrival) — no network required
#
# Uses database-to-database replication between two local CBL databases so the
# test runs without Sync Gateway.  Two phases:
#
#   Phase A – one-shot push: start without --continuous, wait for the background
#             thread to self-remove from the registry, then verify the seeded
#             document arrived in the destination database.
#
#   Phase B – continuous push: start with --continuous, assert the registry
#             shows one entry, stop it explicitly, assert the registry is empty.
def test_replication_registry [] {
    print "\n🧪 14 Testing replication registry (list / stop / data arrival)..."

    let src_db  = "reg_src"
    let dst_db  = "reg_dst"
    let reg_dir = "./test_data_registry"

    mkdir $reg_dir

    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    # ── setup: source database with one seeded document ───────────────────────

    let r_reg_src = exec_command { cbm-env register cbl $src_db $reg_dir } $"Register ($src_db)"
    let r_use_src = exec_command { cbm-env use cbl $src_db } $"Use ($src_db)"
    let r_seed    = exec_command {
        cbl doc upsert reg_doc_1 ({id: "reg_doc_1", value: 42} | into record) -d $src_db --path $reg_dir -s _default -c _default
    } "Seed document in source"

    for r in [$r_reg_src, $r_use_src, $r_seed] {
        $all_success = $all_success and $r.success
        $collected_stdout = ($collected_stdout ++ $r.stdout)
        $collected_stderr = ($collected_stderr ++ $r.stderr)
    }

    let r_reg_dst = exec_command { cbm-env register cbl $dst_db $reg_dir } $"Register ($dst_db)"
    $all_success = $all_success and $r_reg_dst.success
    $collected_stdout = ($collected_stdout ++ $r_reg_dst.stdout)
    $collected_stderr = ($collected_stderr ++ $r_reg_dst.stderr)

    # ── Phase A: one-shot push, verify data arrives in destination ─────────────

    print "  Phase A – one-shot push"

    # Use the active context database as source (avoids opening a second handle
    # to reg_src while the context connection is already open).
    let r_start_a = exec_command {
        cbl replication-db push "_default._default" --name $src_db --db-path $reg_dir --target-name $dst_db --target-path $reg_dir
    } "Start one-shot db-to-db push replication"
    $all_success = $all_success and $r_start_a.success
    $collected_stdout = ($collected_stdout ++ $r_start_a.stdout)
    $collected_stderr = ($collected_stderr ++ $r_start_a.stderr)

    # Extract the replication ID and wait for the thread to finish (max 15 s)
    let repl_id_a = if $r_start_a.success {
        $r_start_a.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
    } else {
        ""
    }
    if ($repl_id_a | str length) > 0 {
        wait_for_replication $repl_id_a 15 | ignore
    }

    # Wait an extra moment for the replicator to commit the document to the
    # destination database — the registry entry clears slightly before the
    # final SQLite write completes.
    sleep 2sec
    let r_doc_check = exec_command {
        cbl doc exist reg_doc_1 --database $dst_db --path $reg_dir --scope _default --collection _default
    } "reg_doc_1 exists in destination after one-shot replication"
    let v_doc = assert_true $r_doc_check.response "reg_doc_1 replicated to destination"
    $all_success = $all_success and $r_doc_check.success and $v_doc
    $collected_stdout = ($collected_stdout ++ $r_doc_check.stdout)
    $collected_stderr = ($collected_stderr ++ $r_doc_check.stderr)

    # Confirm the registry cleaned itself up
    let r_list_a = exec_command { cbl replication list } "Registry empty after one-shot completes"
    let list_empty_a = ($r_list_a.response | into string) | str contains "No active"
    let v_empty_a = assert_true $list_empty_a "Registry self-clears after one-shot replication"
    $all_success = $all_success and $v_empty_a
    $collected_stdout = ($collected_stdout ++ $r_list_a.stdout)
    $collected_stderr = ($collected_stderr ++ $r_list_a.stderr)

    # ── Phase B: continuous push, stop explicitly ──────────────────────────────

    print "  Phase B – continuous push / explicit stop"

    let r_start_b = exec_command {
        cbl replication-db push "_default._default" --continuous --name $src_db --db-path $reg_dir --target-name $dst_db --target-path $reg_dir
    } "Start continuous db-to-db push replication"
    $all_success = $all_success and $r_start_b.success
    $collected_stdout = ($collected_stdout ++ $r_start_b.stdout)
    $collected_stderr = ($collected_stderr ++ $r_start_b.stderr)

    # Extract the replication ID from the response list
    let repl_id = if $r_start_b.success {
        $r_start_b.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
    } else {
        ""
    }

    # Registry must show one entry
    let r_list_b = exec_command { cbl replication list } "List active replications"
    let list_has_entry = if $r_list_b.success {
        ($r_list_b.response | describe) =~ "table|record|list" and ($r_list_b.response | length) >= 1
    } else {
        false
    }
    let v_list = assert_true $list_has_entry "Registry has one entry after continuous start"
    $all_success = $all_success and $v_list
    $collected_stdout = ($collected_stdout ++ $r_list_b.stdout)
    $collected_stderr = ($collected_stderr ++ $r_list_b.stderr)

    # Stop the continuous replication
    let r_stop = if ($repl_id | str length) > 0 {
        exec_command { cbl replication stop $repl_id } $"Stop replication ($repl_id)"
    } else {
        {success: false, stdout: ["No replication ID captured"], stderr: [], response: null}
    }
    $all_success = $all_success and $r_stop.success
    $collected_stdout = ($collected_stdout ++ $r_stop.stdout)
    $collected_stderr = ($collected_stderr ++ $r_stop.stderr)

    # Give the background thread a moment to remove the registry entry
    sleep 2sec

    let r_list_c = exec_command { cbl replication list } "Registry empty after explicit stop"
    let list_empty_b = ($r_list_c.response | into string) | str contains "No active"
    let v_empty_b = assert_true $list_empty_b "Registry is empty after stop"
    $all_success = $all_success and $v_empty_b
    $collected_stdout = ($collected_stdout ++ $r_list_c.stdout)
    $collected_stderr = ($collected_stderr ++ $r_list_c.stderr)

    # Cleanup: release the active database first, Windows can't delete files that are open
    cbm close
    rm -rf $reg_dir

    {
        name: "test_replication_registry",
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# ── Test 17: P2P listener — background listener, two peers, cross-replication ──
def test_p2p_listener [] {
    print "\n🧪 15 Testing P2P listener (listen-bg / listen list / listen stop / cross-replication)..."

    let p2p_dir   = "./test_data_p2p"
    let hub_db    = "p2p_hub"
    let peer1_db  = "p2p_peer1"
    let peer2_db  = "p2p_peer2"
    let coll      = "_default._default"

    mkdir $p2p_dir

    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    # ── setup: create three databases ─────────────────────────────────────────

    for db in [$hub_db, $peer1_db, $peer2_db] {
        let r = exec_command {
            cbm-env register cbl $db $p2p_dir
        } $"Register ($db)"
        $all_success = $all_success and $r.success
        $collected_stdout = ($collected_stdout ++ $r.stdout)
        $collected_stderr = ($collected_stderr ++ $r.stderr)
    }

    # Seed a document in the hub so peers have something to pull on first connect.
    let r_use_hub = exec_command { cbm-env use cbl $hub_db } $"Use ($hub_db)"
    $all_success = $all_success and $r_use_hub.success
    $collected_stdout = ($collected_stdout ++ $r_use_hub.stdout)

    let r_seed = exec_command {
        cbl doc upsert hub_seed_doc ({id: "hub_seed_doc", source: "hub"} | into record) -d $hub_db --path $p2p_dir -s _default -c _default
    } "Seed hub_seed_doc in hub"
    $all_success = $all_success and $r_seed.success
    $collected_stdout = ($collected_stdout ++ $r_seed.stdout)

    # ── Phase A: start background listener on hub ──────────────────────────────

    print "  Phase A – start background listener"

    let r_listen = exec_command {
        cbl listener start-bg 0 $coll --name $hub_db --db-path $p2p_dir
    } "Start background P2P listener on hub (port 0 = OS-assigned)"
    $all_success = $all_success and $r_listen.success
    $collected_stdout = ($collected_stdout ++ $r_listen.stdout)
    $collected_stderr = ($collected_stderr ++ $r_listen.stderr)

    # Extract listener ID from the success message: "Listener '<id>' started on port <n>"
    # (the message goes on with how the listener is secured, and warns that this one is open)
    let listener_id = if $r_listen.success {
        $r_listen.response | into string | lines | first | parse "Listener '{id}' started on port {port}" | get id | first
    } else { "" }
    let v_open_warning = assert_true (($r_listen.response | into string) | str contains "WARNING: this listener is open") "An unsecured listener warns that it is open"
    $all_success = $all_success and $v_open_warning

    # Extract the bound port from listen list so we can build the peer URL.
    sleep 500ms
    let r_list_a = exec_command { cbl listener list } "List active listeners after start"
    $all_success = $all_success and $r_list_a.success
    $collected_stdout = ($collected_stdout ++ $r_list_a.stdout)

    let bound_port = if $r_list_a.success {
        $r_list_a.response | get port | first | into string
    } else { "0" }

    let v_port = assert_true ($bound_port != "0") $"Listener bound to a non-zero port ($bound_port)"
    $all_success = $all_success and $v_port

    # ── Phase B: connect two peers and verify hub doc arrives ─────────────────

    print "  Phase B – connect peers, verify hub doc propagates"

    let peer_url = $"ws://127.0.0.1:($bound_port)/($hub_db)"

    # Use an empty string for the database positional so the URL is not modified.
    let r_rep1 = exec_command {
        cbl replication both "" $coll --target-url $peer_url --continuous --name $peer1_db --db-path $p2p_dir
    } "Start peer1 continuous replication to hub"
    $all_success = $all_success and $r_rep1.success
    $collected_stdout = ($collected_stdout ++ $r_rep1.stdout)
    $collected_stderr = ($collected_stderr ++ $r_rep1.stderr)

    let r_rep2 = exec_command {
        cbl replication both "" $coll --target-url $peer_url --continuous --name $peer2_db --db-path $p2p_dir
    } "Start peer2 continuous replication to hub"
    $all_success = $all_success and $r_rep2.success
    $collected_stdout = ($collected_stdout ++ $r_rep2.stdout)
    $collected_stderr = ($collected_stderr ++ $r_rep2.stderr)

    # Wait for hub_seed_doc to arrive on both peers. A connection can be dropped and retried
    # (with a backoff of a few seconds), so poll for a while instead of sleeping a fixed time.
    wait_for_condition 30 {
        ((cbl doc exist hub_seed_doc --database $peer1_db --path $p2p_dir --scope _default --collection _default) == "true") and ((cbl doc exist hub_seed_doc --database $peer2_db --path $p2p_dir --scope _default --collection _default) == "true")
    } | ignore

    let r_peer1_seed = exec_command {
        cbl doc exist hub_seed_doc --database $peer1_db --path $p2p_dir --scope _default --collection _default
    } "hub_seed_doc arrived on peer1"
    let v_peer1_seed = assert_true $r_peer1_seed.response "hub_seed_doc replicated to peer1"
    $all_success = $all_success and $v_peer1_seed
    $collected_stdout = ($collected_stdout ++ $r_peer1_seed.stdout)

    let r_peer2_seed = exec_command {
        cbl doc exist hub_seed_doc --database $peer2_db --path $p2p_dir --scope _default --collection _default
    } "hub_seed_doc arrived on peer2"
    let v_peer2_seed = assert_true $r_peer2_seed.response "hub_seed_doc replicated to peer2"
    $all_success = $all_success and $v_peer2_seed
    $collected_stdout = ($collected_stdout ++ $r_peer2_seed.stdout)

    # ── Phase C: peer1 writes a doc, verify it reaches hub and peer2 ──────────

    print "  Phase C – peer1 writes doc, verify cross-replication to hub and peer2"

    let r_write = exec_command {
        cbl doc upsert peer1_doc ({id: "peer1_doc", source: "peer1"} | into record) -d $peer1_db --path $p2p_dir -s _default -c _default
    } "Write peer1_doc on peer1"
    $all_success = $all_success and $r_write.success
    $collected_stdout = ($collected_stdout ++ $r_write.stdout)

    wait_for_condition 30 {
        ((cbl doc exist peer1_doc --database $hub_db --path $p2p_dir --scope _default --collection _default) == "true") and ((cbl doc exist peer1_doc --database $peer2_db --path $p2p_dir --scope _default --collection _default) == "true")
    } | ignore

    let r_hub_peer1 = exec_command {
        cbl doc exist peer1_doc --database $hub_db --path $p2p_dir --scope _default --collection _default
    } "peer1_doc arrived on hub"
    let v_hub_peer1 = assert_true $r_hub_peer1.response "peer1_doc pushed to hub"
    $all_success = $all_success and $v_hub_peer1
    $collected_stdout = ($collected_stdout ++ $r_hub_peer1.stdout)

    let r_peer2_peer1 = exec_command {
        cbl doc exist peer1_doc --database $peer2_db --path $p2p_dir --scope _default --collection _default
    } "peer1_doc arrived on peer2 via hub"
    let v_peer2_peer1 = assert_true $r_peer2_peer1.response "peer1_doc cross-replicated to peer2"
    $all_success = $all_success and $v_peer2_peer1
    $collected_stdout = ($collected_stdout ++ $r_peer2_peer1.stdout)

    # ── Phase D: stop listener, verify registry clears ────────────────────────

    print "  Phase D – stop listener, verify registry clears"

    # Stop peer replicators first (guard against "No active replications" string response).
    let repl_list = (cbl replication list)
    let repl_ids = if ($repl_list | describe) =~ "table|list" { $repl_list | get id } else { [] }
    for rid in $repl_ids {
        exec_command { cbl replication stop $rid } $"Stop replication ($rid)" | ignore
    }
    sleep 1sec

    let r_stop = if ($listener_id | str length) > 0 {
        exec_command { cbl listener stop $listener_id } $"Stop listener ($listener_id)"
    } else {
        {success: false, stdout: ["No listener ID captured"], stderr: [], response: null}
    }
    $all_success = $all_success and $r_stop.success
    $collected_stdout = ($collected_stdout ++ $r_stop.stdout)

    sleep 1sec

    let r_list_final = exec_command { cbl listener list } "Listener registry empty after stop"
    let list_empty = ($r_list_final.response | into string) | str contains "No active"
    let v_empty = assert_true $list_empty "Listener registry cleared after stop"
    $all_success = $all_success and $v_empty
    $collected_stdout = ($collected_stdout ++ $r_list_final.stdout)

    # Cleanup: release the active database first, Windows can't delete files that are open
    cbm close
    rm -rf $p2p_dir

    {
        name: "test_p2p_listener",
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# Test 16: Standalone blob save / get / delete (without a document)
#
# Exercises the three standalone-blob operations:
#   cbl blob save-standalone  — save blob to db without a document, returns digest
#   cbl blob get-standalone   — retrieve blob metadata/content by digest
#   cbl blob delete-standalone — compact the database and verify the blob is gone
def test_standalone_blob [] {
    print "\n🧪 16 Testing standalone blob save / get / delete..."

    let blob_content = "standalone blob test content"
    # Use an absolute path so the plugin subprocess resolves the file correctly.
    let tmp_file = ($"($test_dir)/standalone_blob.txt" | path expand)

    mkdir $test_dir

    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    # Write test content to a temp file
    let r_write = exec_command { $blob_content | save -f $tmp_file } "Write temp blob file"
    $all_success = $all_success and $r_write.success
    $collected_stdout = ($collected_stdout ++ $r_write.stdout)
    $collected_stderr = ($collected_stderr ++ $r_write.stderr)

    # Save standalone (no document)
    let r_save = exec_command {
        cbl blob save-standalone $tmp_file -d $test_db_name
    } "Save standalone blob"
    $all_success = $all_success and $r_save.success
    $collected_stdout = ($collected_stdout ++ $r_save.stdout)
    $collected_stderr = ($collected_stderr ++ $r_save.stderr)

    let digest = if $r_save.success { $r_save.response | into string | str trim } else { "" }
    let v_digest = assert_true (($digest | str length) > 0) "Save returned a non-empty digest"
    $all_success = $all_success and $v_digest

    # Get by digest
    let r_get = exec_command {
        cbl blob get-standalone $digest -d $test_db_name
    } "Get standalone blob by digest"
    $all_success = $all_success and $r_get.success
    $collected_stdout = ($collected_stdout ++ $r_get.stdout)
    $collected_stderr = ($collected_stderr ++ $r_get.stderr)

    # Delete standalone (compact + verify removal)
    let r_delete = exec_command {
        cbl blob delete-standalone $digest -d $test_db_name
    } "Delete standalone blob"
    $all_success = $all_success and $r_delete.success
    $collected_stdout = ($collected_stdout ++ $r_delete.stdout)
    $collected_stderr = ($collected_stderr ++ $r_delete.stderr)

    # Verify the blob is gone
    let r_gone = exec_command {
        cbl blob get-standalone $digest -d $test_db_name
    } "Blob should be absent after delete"
    let blob_gone = not $r_gone.success or ($r_gone.response | is-empty)
    let v_gone = assert_true $blob_gone "Blob is gone after delete-standalone"
    $all_success = $all_success and $v_gone
    $collected_stdout = ($collected_stdout ++ $r_gone.stdout)
    $collected_stderr = ($collected_stderr ++ $r_gone.stderr)

    {
        name: "test_standalone_blob",
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# Test 17: Field encryption key smoke test (enterprise)
#
# Verifies that --field-encryption-key is accepted by cbl replication-db and that
# regular (non-encryptable) documents still replicate correctly when the flag is set.
# The actual AES-256-GCM encrypt/decrypt roundtrip is exercised by the Rust unit test
# `field_encryption_key_roundtrip` in couchbase-lite-rust/tests/replicator_tests.rs.
def test_field_encryption_key [] {
    print "\n🧪 17 Testing field encryption key flag (smoke test)..."

    let enc_dir = "./test_data_enc"
    let src_db  = "enc_src"
    let dst_db  = "enc_dst"
    # 32-byte key expressed as 64 hex characters
    let hex_key = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20"

    mkdir $enc_dir

    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    # Setup source and destination databases
    for db in [$src_db, $dst_db] {
        let r = exec_command { cbm-env register cbl $db $enc_dir } $"Register ($db)"
        $all_success = $all_success and $r.success
        $collected_stdout = ($collected_stdout ++ $r.stdout)
        $collected_stderr = ($collected_stderr ++ $r.stderr)
    }

    # Seed a plain document in the source database
    let r_seed = exec_command {
        cbl doc upsert enc_plain_doc ({id: "enc_plain_doc", value: "hello"} | into record) -d $src_db --path $enc_dir -s _default -c _default
    } "Seed plain document in source"
    $all_success = $all_success and $r_seed.success
    $collected_stdout = ($collected_stdout ++ $r_seed.stdout)
    $collected_stderr = ($collected_stderr ++ $r_seed.stderr)

    # One-shot push replication with --field-encryption-key
    let r_repl = exec_command {
        cbl replication-db push "_default._default" --name $src_db --db-path $enc_dir --target-name $dst_db --target-path $enc_dir --field-encryption-key $hex_key
    } "One-shot push with --field-encryption-key"
    $all_success = $all_success and $r_repl.success
    $collected_stdout = ($collected_stdout ++ $r_repl.stdout)
    $collected_stderr = ($collected_stderr ++ $r_repl.stderr)

    # Wait for the one-shot replicator to finish
    let repl_id = if $r_repl.success {
        $r_repl.response
            | where { |row| ($row | into string) | str contains "Replication ID:" }
            | first
            | str replace "Replication ID: " ""
    } else { "" }
    if ($repl_id | str length) > 0 {
        wait_for_replication $repl_id 15 | ignore
    }
    sleep 2sec

    # Verify the plain document arrived in destination
    let r_check = exec_command {
        cbl doc exist enc_plain_doc --database $dst_db --path $enc_dir --scope _default --collection _default
    } "Plain document arrived in destination"
    let v_check = assert_true $r_check.response "enc_plain_doc replicated with encryption key set"
    $all_success = $all_success and $r_check.success and $v_check
    $collected_stdout = ($collected_stdout ++ $r_check.stdout)
    $collected_stderr = ($collected_stderr ++ $r_check.stderr)

    rm -rf $enc_dir

    {
        name: "test_field_encryption_key",
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# Fails (so the surrounding exec_command reports the test as failed) unless the values are equal.
def expect_eq [actual: any, expected: any, label: string] {
    if $actual != $expected {
        error make {msg: $"($label): expected ($expected | to nuon) but got ($actual | to nuon)"}
    }
}

# Test 18: Values keep their types in documents
#
# Documents are converted Nushell <-> Fleece directly. Nested records and lists are stored as real
# dicts and arrays (they used to be stored as strings of JSON text), so they read back as the same
# Nushell values, can be queried by path, and binary data survives.
def test_value_types [] {
    print "\n🧪 18 Testing value types in documents..."

    let doc = {
        id: "typed_doc"
        name: "typed"
        age: 36
        score: 3.1
        active: true
        missing: null
        tags: ["a" "b" 3]
        address: {city: "London" geo: [51.5 -0.12] extra: {deep: [1 [2 3]]}}
        raw: 0x[00 ff fe 80 61 00]
    }

    # Clean up anything left by an aborted run
    try { cbl doc remove typed_doc    -d $test_db_name -s rag -c documentation } catch { null }
    try { cbl doc remove typed_import -d $test_db_name -s rag -c documentation } catch { null }

    let commands = [
        {command: { cbl doc insert typed_doc $doc -d $test_db_name -s rag -c documentation }, message: "Insert document with nested values"},
        {command: {
            let got = (cbl doc get typed_doc -d $test_db_name -s rag -c documentation)
            expect_eq $got.age 36 "int"
            expect_eq $got.score 3.1 "float"
            expect_eq $got.active true "bool"
            expect_eq $got.missing null "null"
            expect_eq $got.tags ["a" "b" 3] "list stays a list"
            expect_eq $got.address.city "London" "nested record"
            expect_eq $got.address.geo [51.5 -0.12] "nested list of floats"
            expect_eq $got.address.extra.deep [1 [2 3]] "deeply nested lists"
            expect_eq $got.raw 0x[00 ff fe 80 61 00] "binary data"
            "every value kept its type"
        }, message: "Nested values read back with their types"},
        {command: {
            let row = (cbl query $"SELECT address.city AS city, tags[2] AS third, address.geo[0] AS lat FROM rag.documentation WHERE meta\(\).id = \"typed_doc\"" -d $test_db_name)
            expect_eq $row.city "London" "query by nested path"
            expect_eq $row.third 3 "query an array element"
            expect_eq $row.lat 51.5 "query a nested array element"
            "nested paths are queryable"
        }, message: "Query nested paths"},
        {command: { cbl doc upsert typed_doc {id: "typed_doc", tags: ["x"], address: {city: "Paris"}} -d $test_db_name -s rag -c documentation }, message: "Upsert replaces the nested values"},
        {command: {
            let got = (cbl doc get typed_doc -d $test_db_name -s rag -c documentation)
            expect_eq $got.tags ["x"] "upserted list"
            expect_eq $got.address {city: "Paris"} "upserted record"
            expect_eq ($got | columns | sort) [address id tags] "upsert replaces all the properties"
            "upsert replaced the document"
        }, message: "Upserted document holds only the new values"},
        {command: { [{id: "typed_import", list: [1 2 3], rec: {k: "v"}, bin: 0x[01 02]}] | cbl doc import -s rag -c documentation -d $test_db_name }, message: "Import records with nested values"},
        {command: {
            let got = (cbl doc get typed_import -d $test_db_name -s rag -c documentation)
            expect_eq $got.list [1 2 3] "imported list"
            expect_eq $got.rec {k: "v"} "imported record"
            expect_eq $got.bin 0x[01 02] "imported binary"
            "imported values kept their types"
        }, message: "Imported nested values read back with their types"},
        {command: { cbl doc remove typed_doc    -d $test_db_name -s rag -c documentation }, message: "Remove typed_doc"},
        {command: { cbl doc remove typed_import -d $test_db_name -s rag -c documentation }, message: "Remove typed_import"},
    ]

    exec_commands "test_value_types" $commands
}

# Runs a one-shot db-to-db replication between the two conflict test databases and waits for it.
#
# `resolver` is null (the default resolution), a strategy name, or a closure (which needs --wait: the
# command then returns once the replication has finished). Returns the command's output lines.
def conflict_replicate [dir: string, direction: string, resolver: any = null] {
    let kind = ($resolver | describe)
    let out = if $kind == "nothing" {
        cbl replication-db $direction "_default._default" --name cr_a --db-path $dir --target-name cr_b --target-path $dir
    } else if $kind == "string" {
        cbl replication-db $direction "_default._default" --name cr_a --db-path $dir --target-name cr_b --target-path $dir --conflict-resolver $resolver
    } else {
        cbl replication-db $direction "_default._default" --name cr_a --db-path $dir --target-name cr_b --target-path $dir --wait --conflict-resolver $resolver
    }
    let id = ($out | where { |row| ($row | into string) | str contains "Replication ID:" } | first | str replace "Replication ID: " "")
    wait_for_replication $id 20 | ignore
    # the registry entry clears slightly before the last write is committed
    sleep 1sec
    $out
}

# Makes `label` conflict (value 1 in cr_a, saved first; value 2 in cr_b, saved last) and resolves the
# conflict by pulling into cr_a with `resolver` (see conflict_replicate). Returns the document cr_a
# ends up with (an empty record if it was deleted: a deleted document is still readable, without
# properties) and the pull's output.
def conflict_round [dir: string, label: string, resolver: any] {
    let id = $"cr_($label)"
    cbl doc upsert $id {id: $id, v: 0} -d cr_a --path $dir -s _default -c _default
    conflict_replicate $dir push | ignore
    cbl doc upsert $id {id: $id, v: 1} -d cr_a --path $dir -s _default -c _default
    cbl doc upsert $id {id: $id, v: 2} -d cr_b --path $dir -s _default -c _default
    let log = (conflict_replicate $dir pull $resolver)
    {doc: (cbl doc get $id -d cr_a --path $dir -s _default -c _default), log: $log}
}

# Test 19: Conflict resolver strategies
#
# Two local databases hold a document that changed on both sides (the version in cr_b was saved
# last); a pull into cr_a resolves the conflict with each built-in strategy.
def test_conflict_resolver [] {
    print "\n🧪 19 Testing replication conflict resolver strategies..."

    let dir = "./test_data_conflict"
    rm -rf $dir
    mkdir $dir

    let commands = [
        {command: { cbm-env register cbl cr_a $dir }, message: "Register cr_a"},
        {command: { cbm-env register cbl cr_b $dir }, message: "Register cr_b"},
        {command: {
            let got = (conflict_round $dir "remote" "remote").doc
            expect_eq $got.v 2 "remote keeps the remote revision"
            "remote won"
        }, message: "--conflict-resolver remote keeps the remote revision"},
        {command: {
            let got = (conflict_round $dir "local" "local").doc
            expect_eq $got.v 1 "local keeps the local revision"
            "local won"
        }, message: "--conflict-resolver local keeps the local revision"},
        {command: {
            let got = (conflict_round $dir "newest" "newest").doc
            expect_eq $got.v 2 "newest keeps the revision saved last"
            "newest won"
        }, message: "--conflict-resolver newest keeps the revision saved last"},
        {command: {
            let got = (conflict_round $dir "delete" "delete").doc
            expect_eq $got {} "delete removes the document"
            "document deleted"
        }, message: "--conflict-resolver delete removes the document"},
        {command: {
            let round = (conflict_round $dir "merge" {|c|
                {v: ($c.local.v + $c.remote.v), merged: true, from: $c.id}
            })
            expect_eq $round.doc.v 3 "the closure's record is the merged document"
            expect_eq $round.doc.merged true "the merged properties are stored"
            expect_eq $round.doc.from "cr_merge" "the closure gets the document id"
            expect_eq ($round.doc | columns | sort) [from merged v] "the record replaces the properties"
            "merged by the closure"
        }, message: "A closure can return the merged document"},
        {command: {
            let round = (conflict_round $dir "pick" {|c|
                if $c.remote_timestamp > $c.local_timestamp { "remote" } else { "local" }
            })
            expect_eq $round.doc.v 2 "the closure chose the later revision"
            "closure chose remote"
        }, message: "A closure can choose a revision from the timestamps"},
        {command: {
            let round = (conflict_round $dir "gone" {|c| "delete"})
            expect_eq $round.doc {} "the closure deleted the document"
            "closure deleted"
        }, message: "A closure can delete the document"},
        {command: {
            let round = (conflict_round $dir "bad" {|c| 42})
            expect_eq $round.doc.v 1 "a wrong answer keeps the local revision"
            let problems = ($round.log | where { |l| $l | str contains "Conflict resolver problem" })
            expect_eq ($problems | length) 1 "the problem is reported"
            "bad answer reported"
        }, message: "A closure that returns something else keeps local and reports it"},
        {command: {
            let failed = (try { cbl replication-db pull "_default._default" --name cr_a --db-path $dir --target-name cr_b --target-path $dir --conflict-resolver {|c| "local"}; false } catch { true })
            expect_eq $failed true "a closure without --wait is rejected"
            "rejected"
        }, message: "A closure needs --wait"},
        {command: {
            let failed = (try { cbl replication-db pull "_default._default" --name cr_a --db-path $dir --target-name cr_b --target-path $dir --conflict-resolver merge; false } catch { true })
            expect_eq $failed true "an unknown strategy is rejected"
            "rejected"
        }, message: "An unknown conflict resolver is rejected"},
    ]

    let result = exec_commands "test_conflict_resolver" $commands
    rm -rf $dir
    $result
}
# Reads {id, port, message} from the output of `cbl listener start-bg`.
def listener_info [output: any] {
    let message = ($output | into string)
    let first = ($message | lines | first | parse "Listener '{id}' started on port {port}" | first)
    {id: $first.id, port: $first.port, message: $message}
}

def peer_has_hub_doc [dir: string, peer: string] {
    (cbl doc exist hub_doc --database $peer --path $dir --scope _default --collection _default) == "true"
}

# Stops every running replication and listener, and releases the active database.
def secure_cleanup [dir: string] {
    let repls = (cbl replication list)
    if ($repls | describe) =~ "table|list" { for r in ($repls | get id) { try { cbl replication stop $r } catch { null } } }
    let listeners = (cbl listener list)
    if ($listeners | describe) =~ "table|list" { for l in ($listeners | get id) { try { cbl listener stop $l } catch { null } } }
    sleep 1sec
    cbm close
    rm -rf $dir
}

# Test 20: Secured P2P listener (TLS, passwords, client certificates)
#
# A hub listens with --tls and a password; a peer with the certificate pinned and the right
# credentials gets the hub's document, peers with a wrong password or without the certificate
# don't. With openssl around, a second listener asks for client certificates.
def test_secure_listener [] {
    print "\n🧪 20 Testing the secured P2P listener (TLS, password, client certificate)..."

    let dir = "./test_data_secure"
    rm -rf $dir
    mkdir $dir
    let hub_cert = $"($dir)/hub.pem"

    let commands = [
        {command: { cbm-env register cbl sec_hub $dir }, message: "Register the hub"},
        {command: { cbm-env register cbl sec_p1 $dir }, message: "Register peer 1"},
        {command: { cbm-env register cbl sec_p2 $dir }, message: "Register peer 2"},
        {command: { cbm-env register cbl sec_p3 $dir }, message: "Register peer 3"},
        {command: { cbm-env register cbl sec_p5 $dir }, message: "Register peer 5"},
        {command: { cbm-env register cbl sec_p6 $dir }, message: "Register peer 6"},
        {command: { cbm-env register cbl sec_w1 $dir }, message: "Register watch peer 1"},
        {command: { cbm-env register cbl sec_w2 $dir }, message: "Register watch peer 2"},
        {command: { cbl doc upsert hub_doc {id: "hub_doc", from: "hub"} -d sec_hub --path $dir -s _default -c _default }, message: "Seed the hub"},
        {command: {
            let bad = [
                {|| cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --tls --tls-cert x.pem --tls-key k.pem },
                {|| cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --tls-cert x.pem },
                {|| cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --username u },
                {|| cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --client-ca ca.pem },
                {|| cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --tls-cn name },
            ]
            for attempt in $bad {
                let failed = (try { do $attempt; false } catch { true })
                expect_eq $failed true "a nonsense combination is rejected"
            }
            "nonsense combinations are rejected"
        }, message: "Flag combinations that make no sense are rejected"},
        {command: {
            let hub = (listener_info (cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --tls --tls-cert-out $hub_cert --tls-cn 127.0.0.1 --username peer --password s3cret))
            expect_eq ($hub.message | str contains "wss (TLS), authentication: password") true "the message says how it is secured"
            expect_eq ($hub.message | str contains "WARNING") false "a secured listener has no warning"
            expect_eq (open --raw $hub_cert | str contains "BEGIN CERTIFICATE") true "the certificate is written for clients"
            let url = $"wss://127.0.0.1:($hub.port)/sec_hub"

            # a peer that pins the certificate and knows the password gets the document
            cbl replication both "" "_default._default" --target-url $url --continuous --name sec_p1 --db-path $dir --pinned-cert $hub_cert --target-username peer --target-password s3cret | ignore
            let arrived = (wait_for_condition 20 { peer_has_hub_doc $dir sec_p1 })
            expect_eq $arrived true "the peer with the certificate and password replicates"

            # a wrong password, and a certificate that isn't pinned, get nothing
            cbl replication both "" "_default._default" --target-url $url --continuous --name sec_p2 --db-path $dir --pinned-cert $hub_cert --target-username peer --target-password wrong | ignore
            cbl replication both "" "_default._default" --target-url $url --continuous --name sec_p3 --db-path $dir --target-username peer --target-password s3cret | ignore
            sleep 6sec
            expect_eq (peer_has_hub_doc $dir sec_p2) false "a wrong password is refused"
            expect_eq (peer_has_hub_doc $dir sec_p3) false "an unknown certificate is refused"
            # `cbl replication watch` takes the same flags: it used to ignore --pinned-cert and --trusted-certs
            cbl replication watch $url "_default._default" -d both --name sec_w1 --db-path $dir --pinned-cert $hub_cert --target-username peer --target-password s3cret | ignore
            expect_eq (peer_has_hub_doc $dir sec_w1) true "replication watch with the pinned certificate replicates"
            try { cbl replication watch $url "_default._default" -d both --name sec_w2 --db-path $dir --target-username peer --target-password s3cret | ignore }
            expect_eq (peer_has_hub_doc $dir sec_w2) false "replication watch without the certificate is refused"
            "the secured listener only serves the right peer"
        }, message: "A TLS listener with a password serves only the right peer"},
        {command: {
            # A client certificate needs a certificate to make: skipped without openssl
            if (which openssl | is-empty) { return "openssl not found: client certificate check skipped" }
            let client_cert = $"($dir)/client.pem"
            let client_key = $"($dir)/client.key"
            ^openssl req -x509 -newkey rsa:2048 -nodes -keyout $client_key -out $client_cert -days 2 -subj "/CN=client1" | complete | ignore

            let hub = (listener_info (cbl listener start-bg 0 "_default._default" --name sec_hub --db-path $dir --tls --tls-cert-out $hub_cert --tls-cn 127.0.0.1 --client-ca $client_cert))
            expect_eq ($hub.message | str contains "authentication: client certificate") true "the message says client certificates are required"
            let url = $"wss://127.0.0.1:($hub.port)/sec_hub"

            cbl replication both "" "_default._default" --target-url $url --continuous --name sec_p5 --db-path $dir --pinned-cert $hub_cert --client-cert $client_cert --client-key $client_key | ignore
            let arrived = (wait_for_condition 20 { peer_has_hub_doc $dir sec_p5 })
            expect_eq $arrived true "a peer with the client certificate replicates"

            cbl replication both "" "_default._default" --target-url $url --continuous --name sec_p6 --db-path $dir --pinned-cert $hub_cert | ignore
            sleep 6sec
            expect_eq (peer_has_hub_doc $dir sec_p6) false "a peer without a client certificate is refused"
            "client certificates are required"
        }, message: "A listener can require client certificates"},
    ]

    let result = exec_commands "test_secure_listener" $commands
    secure_cleanup $dir
    $result
}

# Test 22: Local text embedder (ONNX model + tokenizer), with a tiny model made for the tests
# (tests/fixtures/embedder): token i is the unit vector e_i, so the vector of a text is its bag of
# tokens and texts that share words are close.
def test_embedder [] {
    print "\n🧪 22 Testing the local text embedder (cbl embedder / cbl embed)..."

    let fixtures = "./fixtures/embedder"
    let dir = (mktemp -d -t cblite-embed.XXXXXX)
    let dot = {|a, b| $a | zip $b | each { |p| $p.0 * $p.1 } | math sum }

    let commands = [
        {command: {
            let info = (cbl embedder register tiny --model $"($fixtures)/model.onnx" --tokenizer $"($fixtures)/tokenizer.json" --max-length 16)
            expect_eq $info.dimension 16 "the dimension is the model's"
            expect_eq $info.pooling "mean" "mean pooling by default"
            expect_eq (cbl embedder list | get name) ["tiny"] "the embedder is listed"
            "registered"
        }, message: "Load an embedder"},
        {command: {
            let cats = (cbl embed "cat dog" --model tiny)
            expect_eq ($cats | length) 16 "a vector of the model's dimension"
            expect_eq (do $dot $cats $cats | math round --precision 4) 1.0 "unit length"
            # the model is the only one loaded, so --model is optional
            expect_eq (cbl embed "cat dog") $cats "the same text gives the same vector"
            let related = (do $dot $cats (cbl embed "dog cat cat"))
            let unrelated = (do $dot $cats (cbl embed "database sync peer"))
            expect_eq ($related > $unrelated + 0.3) true $"texts that share words are closer \(($related) vs ($unrelated)\)"
            "vectors"
        }, message: "Embed a text"},
        {command: {
            let vectors = (["cat dog", "database sync"] | cbl embed)
            expect_eq ($vectors | length) 2 "one vector per text"
            expect_eq ($vectors | each { |v| $v | length }) [16 16] "each of the model's dimension"
            "list"
        }, message: "Embed a list of texts"},
        {command: {
            let failures = [
                {|| cbl embed "text" --model missing },
                {|| cbl embedder register broken --model ./no-such.onnx --tokenizer ./no-such.json },
                {|| cbl embedder register broken --model $"($fixtures)/model.onnx" },
                {|| cbl embedder register broken --model $"($fixtures)/model.onnx" --tokenizer $"($fixtures)/tokenizer.json" --pooling max },
                {|| cbl embedder unregister missing },
            ]
            for attempt in $failures {
                let failed = (try { do $attempt; false } catch { true })
                expect_eq $failed true "a mistake is reported"
            }
            "errors"
        }, message: "Mistakes are reported"},
        {command: {
            # in a query: PREDICTION(<name>, {"text": ...}).embedding
            cbm-env register cbl embed_db $dir | ignore
            cbm-env use cbl embed_db | ignore
            cbl doc upsert d1 {id: "d1", text: "cat dog"} | ignore
            let row = (cbl query 'SELECT PREDICTION(tiny, {"text": text}).embedding AS e FROM _')
            expect_eq ($row.e | length) 16 "the query returns the embedding"
            expect_eq ($row.e | each { |x| $x | math round --precision 5 }) (cbl embed "cat dog" | each { |x| $x | math round --precision 5 }) "the same vector as cbl embed"
            "prediction"
        }, message: "An embedder can be called from a query with PREDICTION()"},
        {command: {
            cbl embedder unregister tiny | ignore
            expect_eq (cbl embedder list | length) 0 "nothing is loaded any more"
            "unregistered"
        }, message: "Unload the embedder"},
    ]

    let result = exec_commands "test_embedder" $commands
    cbm close
    try { rm -rf $dir } catch { null }
    $result
}

# Test 23: Real embedding models, when their files are there (each is skipped otherwise):
#   CBLITE_ONNX_MINILM     folder with all-MiniLM-L6-v2's model.onnx and tokenizer.json
#   CBLITE_TFLITE_EMBEDDER the MediaPipe bert_embedder.tflite       (needs a plugin built with --features litert)
#   CBLITE_TFLITE_GRANITE  folder with granite-embedding-311m-r2_wi8fc.tflite and tokenizer.json (litert)
#   CBLITE_TFLITE_GEMMA    folder with x/gemma.tflite (from the MediaPipe EmbeddingGemma bundle) and tokenizer.json (litert)
# The scores of Granite and EmbeddingGemma are the ones TensorFlow Lite gives.
def test_embedder_models [] {
    print "\n🧪 23 Testing real embedding models (ONNX and LiteRT)..."

    let dot = {|a, b| $a | zip $b | each { |p| $p.0 * $p.1 } | math sum }
    let q = "How do I keep two databases in sync?"
    let near = "Syncing data between two databases"
    let far = "Boil the pasta in salted water."

    # name, model, tokenizer (or null), runtime, dimension, max length, query/near/far texts, expected scores
    let cases = [
        {env: "CBLITE_ONNX_MINILM", name: "minilm", runtime: "onnx", dimension: 384, length: 128,
         model: {|d| $"($d)/model.onnx"}, tokenizer: {|d| $"($d)/tokenizer.json"},
         q: $q, near: $near, far: $far, expected: null},
        {env: "CBLITE_TFLITE_EMBEDDER", name: "mediapipe", runtime: "litert", dimension: 512, length: 128,
         model: {|d| $d}, tokenizer: null,
         q: $q, near: $near, far: "The cat sat on the mat.", expected: null},
        {env: "CBLITE_TFLITE_GRANITE", name: "granite", runtime: "litert", dimension: 768, length: 512,
         model: {|d| $"($d)/granite-embedding-311m-r2_wi8fc.tflite"}, tokenizer: {|d| $"($d)/tokenizer.json"},
         q: $q, near: $near, far: $far, expected: {near: 0.9698, far: 0.7261}},
        {env: "CBLITE_TFLITE_GEMMA", name: "gemma", runtime: "litert", dimension: 768, length: 512,
         model: {|d| $"($d)/x/gemma.tflite"}, tokenizer: {|d| $"($d)/tokenizer.json"},
         q: $"task: search result | query: ($q)", near: $"title: none | text: ($near)", far: $"title: none | text: ($far)",
         expected: {near: 0.7504, far: 0.0233}},
    ] | where { |c| ($env | get -o $c.env | default "" | is-not-empty) }

    if ($cases | is-empty) {
        print "⏭️  none of CBLITE_ONNX_MINILM, CBLITE_TFLITE_EMBEDDER, CBLITE_TFLITE_GRANITE, CBLITE_TFLITE_GEMMA is set: model test skipped"
        return {name: "test_embedder_models", success: true, stdout: ["skipped: no model"], stderr: []}
    }

    let commands = $cases | each { |c|
        let dir = ($env | get $c.env)
        {command: {
            let model = (do $c.model $dir)
            let registered = try {
                if $c.tokenizer == null {
                    cbl embedder register $c.name --model $model
                } else {
                    cbl embedder register $c.name --model $model --tokenizer (do $c.tokenizer $dir)
                }
            } catch { |e| $e }
            # a plugin built without the litert feature can't run .tflite models: not a failure
            if ($registered | describe | str starts-with "record") and ("msg" in ($registered | columns)) {
                if ($registered.debug | str contains "--features litert") {
                    return $"skipped: the plugin is built without the litert feature"
                }
                error make {msg: $"can't load ($c.name): ($registered.msg)"}
            }
            expect_eq $registered.runtime $c.runtime "the runtime"
            expect_eq $registered.dimension $c.dimension "the dimension"
            expect_eq $registered.max_length $c.length "the maximum length"

            let query = (cbl embed $c.q --model $c.name)
            expect_eq ($query | length) $c.dimension "a vector of the model's dimension"
            expect_eq (do $dot $query $query | math round --precision 3) 1.0 "unit length"
            let near = (do $dot $query (cbl embed $c.near --model $c.name))
            let far = (do $dot $query (cbl embed $c.far --model $c.name))
            expect_eq ($near > $far) true $"($c.name): the related text is closer \(($near) vs ($far)\)"
            if $c.expected != null {
                let near_ok = ((($near - $c.expected.near) | math abs) < 0.01)
                let far_ok = ((($far - $c.expected.far) | math abs) < 0.01)
                expect_eq $near_ok true $"($c.name): near ($near), TensorFlow Lite gives ($c.expected.near)"
                expect_eq $far_ok true $"($c.name): far ($far), TensorFlow Lite gives ($c.expected.far)"
            }
            # a .tflite model fixes its length
            if $c.runtime == "litert" {
                let refused = (try { cbl embedder register wrong --model $model --max-length 7; false } catch { true })
                expect_eq $refused true "another length is refused"
            }
            cbl embedder unregister $c.name | ignore
            "ok"
        }, message: $"Embed with ($c.name) \(($c.runtime)\)"}
    }

    exec_commands "test_embedder_models" $commands
}
# Test 24: Model commands: `cbl model info`, `cbl prediction register --onnx / --tflite`,
# `cbl prediction run` and PREDICTION() in a query, with the tiny triage model of
# examples/02-prediction: model.onnx, and its LiteRT twin model.tflite (skipped when the plugin is
# built without --features litert). Both give sigmoid(days * 0.05 + replies * 0.35 + vip * 1.2 - 3).
def test_prediction_models [] {
    print "\n🧪 24 Testing model commands (cbl model info, cbl prediction run, PREDICTION())..."

    let models = "../examples/02-prediction"
    let dir = (mktemp -d -t cblite-predict.XXXXXX)
    let expected = 0.63414   # sigmoid(5 * 0.05 + 6 * 0.35 + 1.2 - 3)
    let litert = (try { cbl model info $"($models)/model.tflite" | ignore; true } catch { false })
    if not $litert { print "⏭️  this plugin is built without the litert feature: the .tflite checks are skipped" }

    let always = [
        {command: {
            let info = (cbl model info $"($models)/model.onnx")
            expect_eq $info.format "onnx" "the format"
            expect_eq $info.signatures.0.inputs.0.shape [1 3] "the shape of the input"
            expect_eq $info.signatures.0.inputs.0.dtype "float32" "the type of the input"
            expect_eq $info.signatures.0.outputs.0.shape [1 1] "the shape of the output"
            "info"
        }, message: "Describe an ONNX model"},
        {command: {
            cbl prediction register t_onnx --onnx $"($models)/model.onnx" | ignore
            let result = (cbl prediction run t_onnx [5 6 1])
            expect_eq ($result.score | math round --precision 5) $expected "the score of the model"
            expect_eq $result.runtime "tract" "the runtime"
            expect_eq (([5 6 1] | cbl prediction run t_onnx).output) $result.output "the same from the pipeline"
            expect_eq (cbl prediction run t_onnx {input: [5 6 1]}).output $result.output "the same from a record"
            "run"
        }, message: "Run an ONNX model without a query"},
        {command: {
            cbm-env register cbl predict_db $dir | ignore
            cbm-env use cbl predict_db | ignore
            cbl doc upsert d1 {id: "d1", features: [5, 6, 1]} | ignore
            let row = (cbl query 'SELECT PREDICTION(t_onnx, {"input": features}).score AS s FROM _')
            expect_eq ($row.s | math round --precision 5) $expected "PREDICTION() gives the same score"
            "query"
        }, message: "Use an ONNX model in a query"},
        {command: {
            let failures = [
                {|| cbl prediction run t_onnx [1 2] },
                {|| cbl prediction run t_onnx ["a" "b" "c"] },
                {|| cbl prediction run missing [1 2 3] },
                {|| cbl prediction register bad --onnx $"($models)/model.tflite" },
                {|| cbl prediction register bad --onnx $"($models)/model.onnx" --tflite $"($models)/model.tflite" },
                {|| cbl prediction register bad --onnx ./no-such.onnx },
                {|| cbl model info ./README.md },
            ]
            for attempt in $failures {
                let failed = (try { do $attempt; false } catch { true })
                expect_eq $failed true "a mistake is reported"
            }
            "errors"
        }, message: "Mistakes are reported"},
    ]

    let with_litert = if $litert {
        [
            {command: {
                let info = (cbl model info $"($models)/model.tflite")
                expect_eq $info.format "tflite" "the format"
                expect_eq $info.runtime "litert" "the runtime"
                expect_eq $info.signatures.0.inputs.0.shape [1 3] "the shape of the input"
                expect_eq $info.signatures.0.inputs.0.name "x" "the name of the input"
                "info"
            }, message: "Describe a LiteRT model"},
            {command: {
                cbl prediction register t_tflite --tflite $"($models)/model.tflite" | ignore
                let result = (cbl prediction run t_tflite [5 6 1])
                expect_eq ($result.score | math round --precision 5) $expected "the score of the model"
                expect_eq $result.runtime "litert" "the runtime"
                # the same numbers as the ONNX model, on other inputs too
                for input in [[0 0 0] [30 1 0] [2 0 0]] {
                    let a = (cbl prediction run t_onnx $input).score
                    let b = (cbl prediction run t_tflite $input).score
                    expect_eq ((($a - $b) | math abs) < 0.00001) true $"LiteRT and ONNX agree on ($input)"
                }
                "run"
            }, message: "Run a LiteRT model without a query"},
            {command: {
                let row = (cbl query 'SELECT PREDICTION(t_tflite, {"input": features}).score AS s FROM _')
                expect_eq ($row.s | math round --precision 5) $expected "PREDICTION() gives the same score with LiteRT"
                "query"
            }, message: "Use a LiteRT model in a query"},
            {command: {
                let failures = [
                    {|| cbl prediction run t_tflite [1 2] },
                    {|| cbl prediction register bad --tflite $"($models)/model.onnx" },
                ]
                for attempt in $failures {
                    let failed = (try { do $attempt; false } catch { true })
                    expect_eq $failed true "a mistake is reported"
                }
                "errors"
            }, message: "Mistakes with a LiteRT model are reported"},
        ]
    } else {
        []
    }

    let unregister = [{command: {
        cbl prediction unregister t_onnx | ignore
        if $litert { cbl prediction unregister t_tflite | ignore }
        let failed = (try { cbl prediction run t_onnx [5 6 1]; false } catch { true })
        expect_eq $failed true "an unregistered model can't be run"
        "unregistered"
    }, message: "Unregister the models"}]

    let result = exec_commands "test_prediction_models" ($always | append $with_litert | append $unregister)
    cbm close
    try { rm -rf $dir } catch { null }
    $result
}
# A deterministic 8-dimensional vector for the document numbered `n` (distinct for 0..40).
def vector_of [n: int] {
    0..7 | each { |d| ((($n * ($d + 3)) + ($d * 11)) mod 41) / 41.0 }
}

# Test 21: Vector indexes: encodings, training options, search and lazy updates
#
# Needs the Couchbase Lite Vector Search extension: set CBLITE_VECTOR_SEARCH_PATH to the directory
# that holds it (the test is skipped otherwise).
def test_vector_index [] {
    print "\n🧪 21 Testing vector indexes (encodings, training options, lazy updates)..."

    let ext = ($env.CBLITE_VECTOR_SEARCH_PATH? | default "")
    if ($ext | is-empty) {
        print "⏭️  CBLITE_VECTOR_SEARCH_PATH is not set: vector index test skipped"
        return {name: "test_vector_index", success: true, stdout: ["skipped: no vector search extension"], stderr: []}
    }

    # In the system's temp directory: after a lazy index update the library keeps the database's
    # files open until the plugin exits, so on Windows they can't be deleted right away.
    let dir = (mktemp -d -t cblite-vector.XXXXXX)
    let db = "vec_db"

    let commands = [
        {command: { cbm-env register cbl vec_db $dir }, message: "Register the vector database"},
        {command: {
            # 40 documents with the same vector under one field per index, and the source value
            # of the lazy index
            for i in 0..39 {
                let v = (vector_of $i)
                cbl doc upsert $"d($i)" {id: $"d($i)", n: $i, v_none: $v, v_sq8: $v, v_sq6: $v, v_sq4: $v, v_pq: $v} -d $db --path $dir -s _default -c _default | ignore
            }
            "seeded"
        }, message: "Seed 40 documents with vectors"},
        {command: { cbl vector index create i_none v_none 8 --centroids 4 --extension-path $ext -d $db --path $dir }, message: "Create an index without encoding"},
        {command: { cbl vector index create i_sq8 v_sq8 8 --centroids 4 --encoding sq8 --extension-path $ext -d $db --path $dir }, message: "Create an index with a scalar quantizer (sq8)"},
        {command: { cbl vector index create i_sq6 v_sq6 8 --centroids 4 --encoding SQ6 --extension-path $ext -d $db --path $dir }, message: "Create an index with a scalar quantizer (sq6)"},
        {command: { cbl vector index create i_sq4 v_sq4 8 --centroids 4 --encoding sq4 --extension-path $ext -d $db --path $dir }, message: "Create an index with a scalar quantizer (sq4)"},
        {command: { cbl vector index create i_pq v_pq 8 --centroids 4 --encoding pq:2x4 --num-probes 2 --min-training-size 20 --max-training-size 40 --extension-path $ext -d $db --path $dir }, message: "Create an index with a product quantizer and training options"},
        {command: {
            let query = (vector_of 17 | to json -r)
            for field in [v_none v_sq8 v_sq6 v_sq4 v_pq] {
                let hits = (cbl vector search $query $field 3 -d $db --path $dir)
                expect_eq ($hits | length) 3 $"($field): three results"
                expect_eq ($hits | get id | any { |id| $id == "d17" }) true $"($field): the exact match is among the nearest"
            }
            "every encoding finds the nearest document"
        }, message: "Every encoding answers a similarity search"},
        {command: {
            let rejected = [
                {|| cbl vector index create i_bad1 v_none 8 --encoding pq:3x4 --extension-path $ext -d $db --path $dir },
                {|| cbl vector index create i_bad2 v_none 8 --encoding sq5 --extension-path $ext -d $db --path $dir },
                {|| cbl vector index create i_bad3 v_none 8 --min-training-size 50 --max-training-size 10 --extension-path $ext -d $db --path $dir },
                {|| cbl vector index create i_bad4 v_none 8 --num-probes -1 --extension-path $ext -d $db --path $dir },
            ]
            for attempt in $rejected {
                let failed = (try { do $attempt; false } catch { true })
                expect_eq $failed true "a bad option is rejected"
            }
            "bad options are rejected"
        }, message: "Bad encodings and sizes are rejected"},
        {command: {
            # Real embeddings have hundreds of dimensions (a query can't take 127+ arguments, so the
            # query vector is a parameter), and live in collections of their own.
            cbm-env use cbl $db | ignore
            cbl collection create rag wide | ignore
            for i in 0..9 {
                let v = (0..129 | each { |d| ((($i * ($d + 1)) mod 17) / 17.0) })
                cbl doc upsert $"w($i)" {id: $"w($i)", v: $v} -d $db --path $dir -s rag -c wide | ignore
            }
            cbl vector index create i_wide v 130 --centroids 2 --extension-path $ext -d $db --path $dir -s rag -c wide | ignore
            let query = (0..129 | each { |d| ((3 * ($d + 1)) mod 17) / 17.0 } | to json -r)
            let hits = (cbl vector search $query v 3 -d $db --path $dir -s rag -c wide)
            expect_eq ($hits | length) 3 "three results from the rag.wide collection"
            expect_eq ($hits | first | get id) "w3" "the document whose vector is the query comes first"
            # the default collection has no vector index on `v`: searching it isn't possible
            let failed = (try { cbl vector search $query v 3 -d $db --path $dir; false } catch { true })
            expect_eq $failed true "the default collection isn't searched by mistake"
            "wide vectors in another collection"
        }, message: "Vectors of 130 dimensions are searched in a non-default collection"},
        {command: {
            # a lazy index is built from a source value, and filled with vectors by the user
            cbl vector index create i_lazy n 8 --centroids 4 --lazy --min-training-size 20 --extension-path $ext -d $db --path $dir | ignore
            let pending = (cbl vector index pending i_lazy -d $db --path $dir)
            expect_eq ($pending | length) 40 "every document is pending"
            let fed = ($pending | each { |p| {id: $p.index, vector: (vector_of $p.value)} })
            $fed | cbl vector index update i_lazy -d $db --path $dir | ignore
            let after = (cbl vector index pending i_lazy -d $db --path $dir)
            expect_eq ($after | length) 0 "nothing is pending after the update"
            let hits = (cbl vector search (vector_of 29 | to json -r) n 3 --index i_lazy -d $db --path $dir)
            expect_eq ($hits | first | get id) "d29" "the lazy index finds the document whose vector was supplied"
            "lazy index filled"
        }, message: "A lazy index can be filled and searched"},
    ]

    let result = exec_commands "test_vector_index" $commands
    cbm close
    try { rm -rf $dir } catch { null }
    $result
}

let tests = [
    { test_plugin_initialization },
    { test_create_memory_database },
    { test_scopes_and_collections },
    { test_export_structure },
    { test_create_and_import_memory2 },
    { test_delete_collections },
    { test_import_sample_data },
    { test_document_operations },
    { test_query_and_indexing },
    { test_plugin_closure },
    { test_database_operations },
    { test_expiration_operations },
    { test_watch },
    { test_fts },
    { test_telemetry },
    { test_blob_operations },
    { test_replication_registry },
    { test_p2p_listener },
    { test_standalone_blob },
    { test_field_encryption_key },
    { test_value_types },
    { test_conflict_resolver },
    { test_secure_listener },
    { test_vector_index },
    { test_embedder },
    { test_embedder_models },
    { test_prediction_models },
]

# Main test execution function.
# Pass --only <test_name> to run a single test, e.g.:
#   nu cblite_integration_test.nu --only test_p2p_listener
def main [
    --only: string = ""  # Run only the named test function
] {
    print "🚀 Starting CouchbaseLite Plugin Integration Tests"
    print "================================================="

    if ($only | str length) > 0 {
        # Run every test closure; keep only the one whose result name matches.
        let results = $tests | each { |t| do $t }
        let matched = $results | where { |r| ($r | get name? | default "") == $only }
        if ($matched | is-empty) {
            let names = $results | each { |r| $r | get name? | default "?" } | str join ", "
            print $"❌ No test named '($only)'. Available: ($names)"
            exit 1
        }
        # Re-run just the matched test through run_tests for proper CTRF output.
        let target_closure = $tests | enumerate | each { |entry|
            let r = do $entry.item
            if ($r | get name? | default "") == $only { $entry.item } else { null }
        } | where { |x| $x != null } | first
        [$target_closure] | run_tests --report "ctrf-report.json"
    } else {
        $tests | run_tests --report "ctrf-report.json"
    }

    # Cleanup test files
    print "\n🧹 Cleaning up test files..."
    rm -rf $test_dir
    print "✅ Cleanup completed"
}

# Nu calls `main` automatically when a script defines it and is run as a file
