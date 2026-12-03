export def "into ok" [value?: any] {
    let v = if $value == null { $in } else { $value }
    {ok: $v}
}

export def "into error" [cause?: any] {
    let c = if $cause == null { $in } else { $cause }

    {error: $c}
}

# Helper function to execute commands with automatic result checking
export def exec_command [command: closure, message: string] {
    let now = date now | into int
    let result = try { ( do   $command ) | into ok }  catch {|e| $e | into error }
    let time =  (date now | into int) - $now
    match $result {
        {ok: $response} => {
            print $"✅ ($message)"
            print $response
            {success : true, response: $response, stdout: [$"($message): ($response)"], stderr: [], duration : $time}
        },
        {error: $error} => {
            print $"❌ ($message) - Command failed: ($error.msg)"
            print $error.debug
            {success : false, response: $error, stdout:[], stderr: [$"($message) failed: ($error.msg)"], duration : $time}
         }
    }
}

# Helper function to assert boolean result
export def assert_true [value, message: string] {
    mut v = $value;
    if ($value | describe) == "list" {
        $v = $value.0
    } else if ($value | describe) == "string" {
        $v = $value | into bool
    }
    if $v == true {
        print $"✅ ($message)"
        true
    } else {
        print $"❌ ($message)"
        false
    }
}

# Helper function to assert boolean result is false
export def assert_false [value, message: string] {
    mut v = $value;
    if ($value | describe) == "list" {
        $v = $value.0
    } else if ($value | describe) == "string" {
        $v = $value | into bool
    }
    if $v == false {
        print $"✅ ($message)"
        true
    } else {
        print $"❌ ($message)"
        false
    }
}

# Helper function to execute multiple commands and aggregate results
export def exec_commands [test_name: string, commands: list] {
    mut all_success = true
    mut collected_stdout = []
    mut collected_stderr = []

    for cmd in $commands {
        let result = exec_command $cmd.command $cmd.message
        $all_success = $all_success and $result.success
        $collected_stdout = ($collected_stdout ++ $result.stdout)
        $collected_stderr = ($collected_stderr ++ $result.stderr)
    }

    {
        name: $test_name,
        success: $all_success,
        stdout: $collected_stdout,
        stderr: $collected_stderr
    }
}

# Poll a condition closure every 500 ms until it returns true or timeout expires.
# Returns true if the condition was met, false if it timed out.
export def wait_for_condition [timeout_sec: int, condition: closure] {
    mut waited = 0
    loop {
        if (do $condition) { return true }
        sleep 500ms
        $waited = $waited + 1
        if ($waited >= ($timeout_sec * 2)) { return false }
    }
    false
}

# Ensure a Sync Gateway database does not exist before a test creates it.
# Deletes the DB if present, then retries creation until it succeeds or
# times out (max $timeout_sec seconds). Returns true on success.
#
# Using create-as-probe is the only reliable signal: a 409 means the previous
# delete hasn't propagated yet; anything else (including success) means we're
# clear to proceed.
export def sg_ensure_db [sg_db: string, config: string, timeout_sec: int = 180] {
    mut waited = 0
    loop {
        # Delete any existing database — ignore errors (e.g. 404 if it doesn't exist)
        try { sga db delete $sg_db } catch { null }
        sleep 3sec

        let result = try {
            $config | sga db create $sg_db
            true
        } catch { |e|
            let msg = ($e.msg | into string)
            if ($msg | str contains "409") {
                # Still exists — delete again next iteration
                print $"  sg_ensure_db: 409 on ($sg_db), retrying delete..."
                false
            } else {
                # Any other error (404 after delete, transient) — treat as retriable
                print $"  sg_ensure_db: error on ($sg_db): ($msg)"
                false
            }
        }
        if $result { return true }
        $waited = $waited + 4
        if $waited >= $timeout_sec {
            return false
        }
    }
    false
}

# Poll cbl replication list until no entry matches $id_fragment, or timeout.
# Returns true if the replication finished, false if it timed out.
# $timeout_sec defaults to 30.
export def wait_for_replication [id_fragment: string, timeout_sec: int = 180] {
    mut waited = 0
    loop {
        sleep 500ms
        $waited = $waited + 1
        let listing = cbl replication list
        let still_running = ($listing | to nuon) | str contains $id_fragment
        if (not $still_running) { return true }
        if ($waited >= ($timeout_sec * 2)) { return false }
    }
    false
}

export def run_tests [
    --report: string = "ctrf-report.json"  # Output CTRF report filename
] {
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
                # Handle both old format [name, success] and new format {name, success, stdout, stderr}
                let test_name = if ($test_result | describe) =~ "array" {
                    $test_result.0
                } else {
                    $test_result.name
                }
                let test_passed = if ($test_result | describe) =~ "array" {
                    $test_result.1
                } else {
                    $test_result.success
                }
                let stdout = if ($test_result | describe) =~ "record" and ($test_result | get --optional stdout | is-not-empty) {
                    $test_result.stdout
                } else {
                    []
                }
                let stderr = if ($test_result | describe) =~ "record" and ($test_result | get --optional stderr | is-not-empty) {
                    $test_result.stderr
                } else {
                    []
                }

                let status = if $test_passed { "passed" } else { "failed" }

                if not $test_passed {
                    $all_tests_passed = false
                    print $"❌ ($test_name)"
                } else {
                    print $"✅ ($test_name)"
                }

                # Create enhanced CTRF test result with collected output
                let ctrf_test = (create_enhanced_ctrf_test $test_name $status $duration $test_start $test_end "integration" --stdout $stdout --stderr $stderr)
                $test_results = ($test_results | append $ctrf_test)
            },
            {error: $err} => {
                print $"❌ Test execution failed: ($err)"
                $all_tests_passed = false
                let ctrf_test = (create_enhanced_ctrf_test "unknown_test" "failed" $duration $test_start $test_end "integration" --message $"Test execution error: ($err)" --stdout [] --stderr [])
                $test_results = ($test_results | append $ctrf_test)
            }
        }
    }

    let stop_time = ((date now | into int) / 1_000_000 | into int)

    print "\n================================================="
    if $all_tests_passed {
        print "🎉 All integration tests passed successfully!"
    } else {
        print "❌ Some tests failed. Please check the output above."
    }

    # Generate CTRF report
    print "\n📊 Generating CTRF report..."
    let ctrf_report = (generate_ctrf_report $test_results $start_time $stop_time)
    $ctrf_report | to json | save -f $report
    print $"✅ CTRF report saved to ($report)"

    # a failed test fails the run: CI reads the exit code
    if not $all_tests_passed {
        exit 1
    }
}
