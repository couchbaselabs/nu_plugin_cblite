//! File paths given on the command line.
//!
//! The plugin process runs in its own directory, not in the one the user is in, so a relative path
//! such as `--db-path ./data` would point next to the plugin's binary. Every command therefore
//! runs from the user's current directory ([`InUserDir`]), and paths that are stored for later
//! are made absolute ([`absolute`]).

use crate::CouchbaseLitePlugin;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Example, LabeledError, PipelineData, Signature};

/// Makes a path absolute against the directory the user is in.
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

/// A path made absolute against the process's current directory (which a command runs in: the
/// user's). A path that can't be made absolute is returned unchanged.
pub fn absolute(path: &str) -> String {
    std::path::absolute(path)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string())
}

/// Moves the plugin process to the directory the user is in.
pub fn enter_user_dir(engine: &EngineInterface) {
    if let Ok(dir) = engine.get_current_dir() {
        let _ = std::env::set_current_dir(dir);
    }
}

/// Runs a command from the directory the user is in, so the relative paths it is given (database
/// directories, files to import or export, certificates...) mean what the user expects.
pub struct InUserDir(pub Box<dyn PluginCommand<Plugin = CouchbaseLitePlugin>>);

impl PluginCommand for InUserDir {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        self.0.name()
    }

    fn signature(&self) -> Signature {
        self.0.signature()
    }

    fn description(&self) -> &str {
        self.0.description()
    }

    fn extra_description(&self) -> &str {
        self.0.extra_description()
    }

    fn search_terms(&self) -> Vec<&str> {
        self.0.search_terms()
    }

    fn examples(&self) -> Vec<Example<'_>> {
        self.0.examples()
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        enter_user_dir(engine);
        self.0.run(plugin, engine, call, input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_become_absolute_and_absolute_ones_stay() {
        let relative = absolute("some/dir");
        assert!(std::path::Path::new(&relative).is_absolute(), "{relative}");
        assert!(relative.replace('\\', "/").ends_with("some/dir"));

        let here = std::env::current_dir().unwrap();
        let already = here.join("x").to_string_lossy().into_owned();
        assert_eq!(absolute(&already), already);
    }
}
