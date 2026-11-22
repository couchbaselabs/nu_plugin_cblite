use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "unknown".to_string());

    // Set RPATH so the deployed binary finds its bundled libraries relative to itself.
    set_rpath(&target_os);

    // Copy the CBL runtime library to target/<profile>/libs/ so it ships alongside the binary.
    // The couchbase-lite-rust crate handles linking; we only need to stage the file for deployment.
    if target_os == "linux" || target_os == "macos" {
        copy_cbl_runtime(&target_os);
    }
}

fn set_rpath(target_os: &str) {
    match target_os {
        "linux" => println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/libs"),
        "macos" => println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/libs"),
        _ => {}
    }
}

fn copy_cbl_runtime(target_os: &str) {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    // OUT_DIR = target/<profile>/build/<pkg>-<hash>/out — three parents up is <profile>/
    let profile_dir = match out_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
    {
        Some(p) => p.to_owned(),
        None => return,
    };

    let libs_dir = profile_dir.join("libs");
    if fs::create_dir_all(&libs_dir).is_err() {
        return;
    }

    let lib_glob = if target_os == "macos" { "libcblite.*.dylib" } else { "libcblite.so.4" };

    // 1. Check couchbase-lite-rust's OUT_DIR (populated when the bundled Linux libs are present).
    if let Some(path) = find_in_build_output(&profile_dir, lib_glob) {
        copy_lib(&path, &libs_dir, lib_glob);
        return;
    }

    // 2. Fall back to system-installed CBL (Linux: ldconfig, then find).
    if target_os == "linux" {
        if let Some(path) = find_via_ldconfig("libcblite.so.4") {
            copy_lib(&path, &libs_dir, "libcblite.so.4");
            return;
        }
        if let Some(path) = find_via_find("libcblite.so.4") {
            copy_lib(&path, &libs_dir, "libcblite.so.4");
            return;
        }
    }

    println!("cargo:warning=libcblite runtime library not found; binary may not run portably");
}

/// Searches `target/<profile>/build/couchbase-lite-*/out/` for a file matching `name`.
fn find_in_build_output(profile_dir: &PathBuf, name: &str) -> Option<PathBuf> {
    let build_dir = profile_dir.join("build");
    let entries = fs::read_dir(&build_dir).ok()?;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !file_name.starts_with("couchbase_lite-") && !file_name.starts_with("couchbase-lite-") {
            continue;
        }
        let candidate = entry.path().join("out").join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Finds a shared library using `ldconfig -p`.
fn find_via_ldconfig(soname: &str) -> Option<PathBuf> {
    let output = Command::new("ldconfig").arg("-p").output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        // Format: "  libcblite.so.4 (libc6,x86-64) => /usr/lib/x86_64-linux-gnu/libcblite.so.4"
        if line.trim_start().starts_with(soname) {
            if let Some(path) = line.split("=>").nth(1) {
                return Some(PathBuf::from(path.trim()));
            }
        }
    }
    None
}

/// Finds a shared library using `find` across common system prefixes.
fn find_via_find(name: &str) -> Option<PathBuf> {
    let output = Command::new("find")
        .args(["/usr", "/opt", "/lib", "-name", name, "-type", "f"])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .next()
        .map(|l| PathBuf::from(l.trim()))
        .filter(|p| p.exists())
}

fn copy_lib(src: &PathBuf, libs_dir: &PathBuf, dest_name: &str) {
    let dest = libs_dir.join(dest_name);
    if !dest.exists() {
        match fs::copy(src, &dest) {
            Ok(_) => println!("cargo:warning=Copied {} to libs/", dest_name),
            Err(e) => println!("cargo:warning=Failed to copy {}: {}", dest_name, e),
        }
    }
}
