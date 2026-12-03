use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "unknown".to_string());

    // Set RPATH so the deployed binary finds its bundled libraries relative to itself.
    set_rpath(&target_os);

    // Copy the CBL runtime library to target/<profile>/libs/ so it ships alongside the binary.
    // The couchbase-lite-rust crate handles linking; we only need to stage the file for deployment.
    if target_os == "linux" || target_os == "macos" || target_os == "windows" {
        copy_cbl_runtime(&target_os);
    }

    // With the `litert` feature the plugin needs the LiteRT library at run time. litert-sys downloads
    // it and tells us where (DEP_LITERT_LIB_DIR): put it where the binary finds it.
    println!("cargo:rerun-if-env-changed=DEP_LITERT_LIB_DIR");
    if let Ok(dir) = env::var("DEP_LITERT_LIB_DIR") {
        stage_litert(Path::new(&dir), &target_os);
    }
}

/// Copies the LiteRT libraries next to the binary (Windows looks there, there is no rpath) or into
/// `libs/` (Linux and macOS, where the rpath points).
fn stage_litert(lib_dir: &Path, target_os: &str) {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let Some(profile_dir) = profile_dir_of(&out_dir) else {
        return;
    };
    let profile_dir = profile_dir.as_path();
    let dest_dir = if target_os == "windows" {
        profile_dir.to_owned()
    } else {
        profile_dir.join("libs")
    };
    if fs::create_dir_all(&dest_dir).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(lib_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_lib = name.starts_with("libLiteRt")
            && (name.ends_with(".dll") || name.contains(".so") || name.ends_with(".dylib"));
        if is_lib {
            copy_lib(&entry.path(), &dest_dir, &name);
        }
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
    let profile_dir = match profile_dir_of(&out_dir) {
        Some(p) => p,
        None => return,
    };

    // Windows has no rpath: the DLL must sit next to the binary. Linux and macOS use libs/.
    let libs_dir = if target_os == "windows" {
        profile_dir.clone()
    } else {
        profile_dir.join("libs")
    };
    if fs::create_dir_all(&libs_dir).is_err() {
        return;
    }

    // 1. Check couchbase-lite-rust's OUT_DIR (populated when the bundled libs are present).
    if let Some(path) = find_in_build_output(&profile_dir, target_os) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        copy_lib(&path, &libs_dir, &name);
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

/// `target/<profile>`, from this build script's OUT_DIR: the directory that holds `build/`. Cargo
/// puts OUT_DIR at `build/<pkg>-<hash>/out` (older layout) or `build/<pkg>/<hash>/out` (newer), so
/// the number of parents up varies: look for the `build` directory instead of counting.
fn profile_dir_of(out_dir: &Path) -> Option<PathBuf> {
    out_dir
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(|p| p.parent())
        .map(|p| p.to_owned())
}

/// Searches the build output of the couchbase_lite crate (`build/couchbase_lite-<hash>/out/` or
/// `build/couchbase_lite/<hash>/out/`) for the versioned CBL runtime (`libcblite.so.<major>` on
/// Linux, `libcblite.<major>.dylib` on macOS).
fn find_in_build_output(profile_dir: &Path, target_os: &str) -> Option<PathBuf> {
    let build_dir = profile_dir.join("build");
    for entry in fs::read_dir(&build_dir).ok()?.flatten() {
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        if !dir_name.starts_with("couchbase_lite") && !dir_name.starts_with("couchbase-lite") {
            continue;
        }
        // the older layout has `out` right here, the newer one has a hash directory in between
        let mut outs = vec![entry.path().join("out")];
        if let Ok(hashes) = fs::read_dir(entry.path()) {
            outs.extend(hashes.flatten().map(|h| h.path().join("out")));
        }
        for out in outs {
            let Ok(files) = fs::read_dir(&out) else {
                continue;
            };
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if is_versioned_cbl_lib(&name, target_os) {
                    return Some(file.path());
                }
            }
        }
    }
    None
}

fn is_versioned_cbl_lib(name: &str, target_os: &str) -> bool {
    let is_major = |v: &str| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit());
    match target_os {
        "windows" => name == "cblite.dll",
        "macos" => name
            .strip_prefix("libcblite.")
            .and_then(|r| r.strip_suffix(".dylib"))
            .is_some_and(is_major),
        _ => name.strip_prefix("libcblite.so.").is_some_and(is_major),
    }
}

/// Finds a shared library using `ldconfig -p`.
fn find_via_ldconfig(soname: &str) -> Option<PathBuf> {
    let output = Command::new("ldconfig").arg("-p").output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        // Format: "  libcblite.so.4 (libc6,x86-64) => /usr/lib/x86_64-linux-gnu/libcblite.so.4"
        if line.trim_start().starts_with(soname)
            && let Some(path) = line.split("=>").nth(1)
        {
            return Some(PathBuf::from(path.trim()));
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

fn copy_lib(src: &Path, libs_dir: &Path, dest_name: &str) {
    let dest = libs_dir.join(dest_name);
    if !dest.exists() {
        match fs::copy(src, &dest) {
            Ok(_) => println!("cargo:warning=Copied {} to libs/", dest_name),
            Err(e) => println!("cargo:warning=Failed to copy {}: {}", dest_name, e),
        }
    }
}
