//! Blob command for CouchbaseLite plugin
//!
//! This module provides commands for managing binary data (blobs) in Couchbase Lite databases.

use crate::CouchbaseLitePlugin;
use crate::ops::blob_ops::BlobOperations;
use crate::sync_ext::LockExt;
use nu_plugin::{EngineInterface, EvaluatedCall, PluginCommand};
use nu_protocol::{Category, LabeledError, PipelineData, Signature, SyntaxShape, Type};
use std::path::Path;

/// Command to get blob information
pub struct CBLBlobInfo;

impl PluginCommand for CBLBlobInfo {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob info"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl blob info")
            .required("document_id", SyntaxShape::String, "Document ID")
            .required("property", SyntaxShape::String, "Blob property name")
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "path",
                SyntaxShape::String,
                "Database path (uses context if not provided)",
                Some('p'),
            )
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key (uses context if not provided)",
                Some('k'),
            )
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
            )
            .named(
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Get information about a specific blob"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let document_id: String = call.req(0)?;
        let property: String = call.req(1)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.context.lock_or_recover();
        BlobOperations::get_blob_info_with_params(
            &context,
            document_id,
            property,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

/// Command to create a blob from a file
pub struct CBLCreateBlob;

impl PluginCommand for CBLCreateBlob {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob create"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl blob create")
            .required("document_id", SyntaxShape::String, "Document ID")
            .required("property", SyntaxShape::String, "Blob property name")
            .required("file_path", SyntaxShape::String, "Path to file")
            .optional("content_type", SyntaxShape::String, "MIME content type")
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "path",
                SyntaxShape::String,
                "Database path (uses context if not provided)",
                Some('p'),
            )
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key (uses context if not provided)",
                Some('k'),
            )
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
            )
            .named(
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Create a blob from a file"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let document_id: String = call.req(0)?;
        let property: String = call.req(1)?;
        let file_path: String = call.req(2)?;
        let content_type: Option<String> = call.get_flag("content_type")?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let absolute_path = Path::new(&engine.get_current_dir()?).join(&file_path);
        if !absolute_path.exists() {
            return Err(
                LabeledError::new(format!("{} does not exist", absolute_path.display()))
                    .with_label("file not found", call.head),
            );
        }

        let context = plugin.context.lock_or_recover();
        BlobOperations::create_blob_from_file_with_params(
            &context,
            document_id,
            property,
            absolute_path,
            content_type,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

/// Command to delete a blob from a document
pub struct CBLDeleteBlob;

impl PluginCommand for CBLDeleteBlob {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob delete"
    }

    fn signature(&self) -> Signature {
        Signature::build("cbl blob delete")
            .required("document_id", SyntaxShape::String, "Document ID")
            .required("property", SyntaxShape::String, "Blob property name")
            .named(
                "database",
                SyntaxShape::String,
                "Database name (uses context if not provided)",
                Some('d'),
            )
            .named(
                "path",
                SyntaxShape::String,
                "Database path (uses context if not provided)",
                Some('p'),
            )
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key (uses context if not provided)",
                Some('k'),
            )
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
            )
            .named(
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Custom("couchbase".to_string()))
    }

    fn description(&self) -> &'static str {
        "Delete a blob from a document"
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let document_id: String = call.req(0)?;
        let property: String = call.req(1)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.context.lock_or_recover();
        BlobOperations::delete_blob_with_params(
            &context,
            document_id,
            property,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

// ── standalone blob commands ──────────────────────────────────────────────────

pub struct CBLBlobSaveStandalone;

impl PluginCommand for CBLBlobSaveStandalone {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob save-standalone"
    }

    fn description(&self) -> &str {
        "Save a blob to the database without attaching it to a document. Returns the blob's digest."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "file",
                SyntaxShape::String,
                "Path to the file to store as a blob",
            )
            .named("name", SyntaxShape::String, "Database name", Some('d'))
            .named("db-path", SyntaxShape::String, "Database path", Some('p'))
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key",
                Some('k'),
            )
            .input_output_types(vec![(Type::Nothing, Type::String)])
            .category(Category::Database)
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let file_path = call.req::<String>(0)?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let context = plugin.get_context();
        BlobOperations::save_standalone_blob_with_params(
            &context,
            file_path,
            db_name,
            db_path,
            encryption_key,
            call.head,
        )
    }
}

pub struct CBLBlobGetStandalone;

impl PluginCommand for CBLBlobGetStandalone {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob get-standalone"
    }

    fn description(&self) -> &str {
        "Retrieve a standalone blob from the database by its SHA-1 digest string."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "digest",
                SyntaxShape::String,
                "SHA-1 digest of the blob (e.g. sha1-abc123...)",
            )
            .named("name", SyntaxShape::String, "Database name", Some('d'))
            .named("db-path", SyntaxShape::String, "Database path", Some('p'))
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key",
                Some('k'),
            )
            .input_output_types(vec![(Type::Nothing, Type::Any)])
            .category(Category::Database)
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let digest = call.req::<String>(0)?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let context = plugin.get_context();
        BlobOperations::get_standalone_blob_with_params(
            &context,
            digest,
            db_name,
            db_path,
            encryption_key,
            call.head,
        )
    }
}

pub struct CBLBlobDeleteStandalone;

impl PluginCommand for CBLBlobDeleteStandalone {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &'static str {
        "cbl blob delete-standalone"
    }

    fn description(&self) -> &str {
        "Delete a standalone blob from the database by compacting and verifying removal. \
         Fails if the blob is still referenced by a document."
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "digest",
                SyntaxShape::String,
                "SHA-1 digest of the blob to delete",
            )
            .named("name", SyntaxShape::String, "Database name", Some('d'))
            .named("db-path", SyntaxShape::String, "Database path", Some('p'))
            .named(
                "encryption-key",
                SyntaxShape::String,
                "Database encryption key",
                Some('k'),
            )
            .input_output_types(vec![(Type::Nothing, Type::String)])
            .category(Category::Database)
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let digest = call.req::<String>(0)?;
        let db_name = call.get_flag::<String>("name")?;
        let db_path = call.get_flag::<String>("db-path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let context = plugin.get_context();
        BlobOperations::delete_standalone_blob_with_params(
            &context,
            digest,
            db_name,
            db_path,
            encryption_key,
            call.head,
        )
    }
}
