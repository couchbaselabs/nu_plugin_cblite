//! File paths given on the command line.

use nu_plugin::EngineInterface;

/// Makes a path absolute against the directory the user is in: the plugin process runs
/// somewhere else, so a relative path would point to the wrong place.
pub fn resolve_path(engine: &EngineInterface, path: &str) -> String {
    let path = std::path::Path::new(path);
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    match engine.get_current_dir() {
        Ok(dir) => std::path::Path::new(&dir)
            .join(path)
            .to_string_lossy()
            .into_owned(),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}
