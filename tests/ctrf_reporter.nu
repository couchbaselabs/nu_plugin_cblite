
# Generate CTRF (Common Test Report Format) report
def generate_ctrf_report [test_results: list, start_time: int, stop_time: int] {
    let passed_count = ($test_results | where {|r| $r.status == "passed"} | length)
    let failed_count = ($test_results | where {|r| $r.status == "failed"} | length)
    let report_id = random uuid
    let ctrf_report = {
        reportFormat : "CTRF",
        specVersion : "0.0.0",
        reportId : $report_id,
        timestamp : (date now | into int | into string),
        generatedBy: "nu_plugin_cblite integration tests",
        results: {
            tool: {
                name: "Nushell Integration Tests"
            },
            summary: {
                tests: ($test_results | length),
                passed: $passed_count,
                failed: $failed_count,
                pending: 0,
                skipped: 0,
                other: 0,
                start: $start_time,
                stop: $stop_time
            },
            tests: $test_results,
            environment: {
                appName: "nu_plugin_cblite",
                buildName: "integration-tests",
                buildNumber: 1
            }
        },
        extra: {
            testFramework: "Nushell",
            testType: "integration",
        }
    }

    $ctrf_report
}

# Create a CTRF test result with enhanced metadata
def create_ctrf_test [name: string, status: string, duration: int, start_time: int, stop_time: int, suite: string, message?: string, trace?: string] {
    let test_result = {
        name: $name,
        status: $status,
        duration: $duration,
        start: $start_time,
        stop: $stop_time,
        suite: $suite,
        type: "integration",
        filepath: "tests/cblite_integration_test.nu",
        tags: ["cblite", "integration", "database"]
    }

    # Add optional fields if provided
    if $message != null {
        $test_result | merge { message: $message }
    } else {
        $test_result
    } | if $trace != null {
        merge { trace: $trace }
    } else {
        $in
    }
}

# Create a test step for detailed reporting
def create_test_step [name: string, status: string, duration: int] {
    {
        name: $name,
        status: $status,
        duration: $duration
    }
}

# Create a test attachment
def create_test_attachment [name: string, path: string, type: string] {
    {
        name: $name,
        path: $path,
        type: $type
    }
}

# Enhanced test result with steps and attachments
def create_enhanced_ctrf_test [
     name: string,
     status: string,
     duration: int
     start_time: int,
     stop_time: int,
     suite: string,
     --message: string,
     --trace: string,
     --steps: list,
     --attachments: list,
     --stdout: list,
     --stderr: list
 ] {
    mut test_result = {
        name: $name,
        status: $status,
        duration: $duration,
        start: $start_time,
        stop: $stop_time,
        suite: $suite,
        type: "integration",
        filepath: "tests/cblite_integration_test.nu",
        tags: ["cblite", "integration", "database"]
    }

    # Add optional fields if provided
    if $message != null {
        $test_result = ($test_result | merge { message: $message })
    }
    if $trace != null {
        $test_result = ($test_result | merge { trace: $trace })
    }
    if $steps != null and ($steps | length) > 0 {
        $test_result = ($test_result | merge { steps: $steps })
    }
    if $attachments != null and ($attachments | length) > 0 {
        $test_result = ($test_result | merge { attachments: $attachments })
    }
    if $stdout != null and ($stdout | length) > 0 {
        $test_result = ($test_result | merge { stdout: $stdout })
    }
    if $stderr != null and ($stderr | length) > 0 {
        $test_result = ($test_result | merge { stderr: $stderr })
    }

    $test_result
}

# Add extra data to CTRF report
def add_ctrf_extra [report: record, key: string, value: any] {
    $report | update extra { |extra|
        $extra | merge { $key: $value }
    }
}
