use std::env;
use std::path::Path;

fn main() {
    // Print cargo metadata for the couchbase-lite dependency
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(all(feature = "community", feature = "enterprise"))]
    compile_error!("Cannot specify both 'community' and 'enterprise' features");

    // Link Couchbase Lite library using traditional library paths
    link_couchbase_lite_library();
}

fn link_couchbase_lite_library() {
    // Determine which edition to use based on features
    let edition = if env::var("CARGO_FEATURE_ENTERPRISE").is_ok() {
        "enterprise"
    } else if env::var("CARGO_FEATURE_COMMUNITY").is_ok() {
        "community"
    } else {
        println!("cargo:warning=No edition feature specified, defaulting to community");
        "community"
    };

    // Detect target OS and architecture
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "unknown".to_string());
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "unknown".to_string());

    println!("cargo:warning=Building for {} on {}", target_arch, target_os);

    // Try pkg-config first for cross-platform library detection
    if try_pkg_config(target_os.as_str(), edition) {
        return;
    }

    // Fallback to traditional library search paths
    link_traditional_paths(target_os.as_str(), target_arch.as_str(), edition);
}

fn try_pkg_config(target_os: &str, edition: &str) -> bool {
    // Try using pkg-config to find couchbase-lite
    let pkg_name = match edition {
        "enterprise" => "couchbase-lite-enterprise",
        "community" => "couchbase-lite-community",
        _ => "couchbase-lite-community",
    };

    match pkg_config::Config::new().probe(pkg_name) {
        Ok(library) => {
            println!("cargo:warning=Found {} via pkg-config", pkg_name);
            // pkg-config handles the linking automatically
            true
        }
        Err(_) => {
            println!("cargo:warning={} not found via pkg-config, trying traditional paths", pkg_name);
            false
        }
    }
}

fn link_traditional_paths(target_os: &str, target_arch: &str, edition: &str) {
    let search_paths = get_traditional_search_paths(target_os, target_arch, edition);
    let lib_name = get_library_name(target_os);

    // Add all traditional search paths
    for path in search_paths {
        if Path::new(&path).exists() {
            println!("cargo:rustc-link-search=native={}", path);
        }
    }

    // Link the library
    println!("cargo:rustc-link-lib=dylib={}", lib_name);

    println!("cargo:warning=Linked {} using traditional library paths for {} on {}",
             lib_name, target_arch, target_os);
}

fn get_traditional_search_paths(target_os: &str, target_arch: &str, edition: &str) -> Vec<String> {
    match target_os {
        "linux" => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
            "/usr/lib/x86_64-linux-gnu".to_string(),
            "/usr/lib/aarch64-linux-gnu".to_string(),
            "/usr/lib/arm-linux-gnueabihf".to_string(),
            "/lib/x86_64-linux-gnu".to_string(),
            "/lib/aarch64-linux-gnu".to_string(),
            "/lib/arm-linux-gnueabihf".to_string(),
        ],
        "macos" => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
            "/opt/homebrew/lib".to_string(), // Apple Silicon/Homebrew
            "/opt/local/lib".to_string(),    // MacPorts
        ],
        "windows" => vec![
            "C:\\Windows\\System32".to_string(),
            "C:\\Windows\\SysWOW64".to_string(),
            // Add Program Files paths where Couchbase Lite might be installed
            format!("C:\\Program Files\\Couchbase Lite\\{} Edition", capitalize_first(edition)),
            format!("C:\\Program Files (x86)\\Couchbase Lite\\{} Edition", capitalize_first(edition)),
        ],
        "freebsd" => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
        ],
        "openbsd" => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
        ],
        "netbsd" => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
        ],
        _ => vec![
            "/usr/lib".to_string(),
            "/usr/local/lib".to_string(),
        ],
    }
}

fn get_library_name(target_os: &str) -> &'static str {
    match target_os {
        "windows" => "cblite",
        _ => "cblite", // On Unix-like systems, the library is typically named libcblite.so
    }
}

fn capitalize_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}
