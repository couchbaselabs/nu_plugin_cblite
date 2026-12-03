use crate::CouchbaseLitePlugin;
use crate::ops::document_ops;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape, Value};

pub struct CblDocGet;

impl PluginCommand for CblDocGet {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc get"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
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
            .named(
                "decrypt-fields",
                SyntaxShape::List(Box::new(SyntaxShape::String)),
                "List of field names to decrypt",
                Some('f'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Get a document by ID from the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl doc get doc123",
            description: "Get document with ID 'doc123'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        let decrypt_fields =
            if let Some(Value::List { vals: fields, .. }) = call.get_flag("decrypt-fields")? {
                convert_fields(fields.as_slice())?
            } else {
                vec![]
            };

        let context = plugin.get_context();
        document_ops::DocumentOperations::get_document_with_params(
            &context,
            doc_id,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            decrypt_fields,
            call.head,
        )
    }
}

pub struct CblDocUpsert;

impl PluginCommand for CblDocUpsert {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc upsert"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
            .required(
                "data",
                SyntaxShape::Any,
                "Document data (record or JSON string)",
            )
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
            .named(
                "encrypt-fields",
                SyntaxShape::List(Box::new(SyntaxShape::String)),
                "List of field names to encrypt",
                Some('e'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Create or update a document in the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl doc upsert doc123 {name: 'John', age: 30}",
                description: "Create or update document with record data",
                result: None,
            },
            Example {
                example: "cbl doc upsert doc123 '{\"name\": \"John\", \"age\": 30}'",
                description: "Create or update document with JSON string",
                result: None,
            },
            Example {
                example: "cbl doc upsert doc123 {name: 'John', ssn: '123-45-6789'} --encrypt-fields [ssn]",
                description: "Create or update document with encrypted fields",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;
        let data = call.req::<Value>(1)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        let encrypt_fields =
            if let Some(Value::List { vals: fields, .. }) = call.get_flag("encrypt-fields")? {
                convert_fields(fields.as_slice())?
            } else {
                vec![]
            };

        let context = plugin.get_context();
        let doc_ops = document_ops::DocumentOperations;
        doc_ops.upsert_document_with_params(
            &context,
            engine,
            doc_id,
            data,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            encrypt_fields,
            call.head,
        )
    }
}
fn convert_fields(columns: &[Value]) -> Result<Vec<String>, LabeledError> {
    let res = columns
        .iter()
        .map(|value| match &value {
            Value::String { val: s, .. } => Ok(s.clone()),
            _ => Err(LabeledError::new("Error while getting Encryption Fields")
                .with_label("Value must be a string", value.span())),
        })
        .collect::<Result<Vec<String>, _>>()?;
    Ok(res)
}
pub struct CblDocRemove;

impl PluginCommand for CblDocRemove {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc remove"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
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
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Remove a document by ID from the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl doc remove doc123",
            description: "Remove document with ID 'doc123'",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        let doc_ops = document_ops::DocumentOperations;
        doc_ops.remove_document_with_params(
            &context,
            doc_id,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblDocs;

impl PluginCommand for CblDocs {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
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
            .named(
                "limit",
                SyntaxShape::Int,
                "Limit number of documents returned",
                Some('l'),
            )
            .named(
                "offset",
                SyntaxShape::Int,
                "Offset for pagination",
                Some('o'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "List documents in the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl docs",
                description: "List all documents in current collection",
                result: None,
            },
            Example {
                example: "cbl docs --limit 10",
                description: "List first 10 documents",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let limit = call.get_flag::<usize>("limit")?;
        let offset = call.get_flag::<usize>("offset")?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        let doc_ops = document_ops::DocumentOperations;
        doc_ops.list_documents_with_params(
            &context,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            limit,
            offset,
            call.head,
        )
    }
}

pub struct CblDocExist;

impl PluginCommand for CblDocExist {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc exist"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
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
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Check if a document exists by ID"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl doc exist doc123",
                description: "Check if document with ID 'doc123' exists",
                result: None,
            },
            Example {
                example: "cbl doc exist missing_doc",
                description: "Check if document with ID 'missing_doc' exists (returns false)",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        document_ops::DocumentOperations::document_exists_with_params(
            &context,
            doc_id,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}

pub struct CblDocInsert;

impl PluginCommand for CblDocInsert {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc insert"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("id", SyntaxShape::String, "Document ID")
            .required(
                "data",
                SyntaxShape::Any,
                "Document data (record or JSON string)",
            )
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
            .named(
                "encrypt-fields",
                SyntaxShape::List(Box::new(SyntaxShape::String)),
                "List of field names to encrypt",
                Some('e'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Insert a new document (fails if document already exists)"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl doc insert doc123 {name: 'John', age: 30}",
                description: "Insert a new document with record data",
                result: None,
            },
            Example {
                example: "cbl doc insert doc123 '{\"name\": \"John\", \"age\": 30}'",
                description: "Insert a new document with JSON string",
                result: None,
            },
            Example {
                example: "cbl doc insert doc123 {name: 'John', ssn: '123-45-6789'} --encrypt-fields [ssn]",
                description: "Insert a new document with encrypted fields",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        _input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let doc_id = call.req::<String>(0)?;
        let data = call.req::<Value>(1)?;

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        let encrypt_fields =
            if let Some(Value::List { vals: fields, .. }) = call.get_flag("encrypt-fields")? {
                convert_fields(fields.as_slice())?
            } else {
                vec![]
            };

        let context = plugin.get_context();
        let doc_ops = document_ops::DocumentOperations;
        doc_ops.insert_document_with_params(
            &context,
            engine,
            doc_id,
            data,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            encrypt_fields,
            call.head,
        )
    }
}

pub struct CblDocImport;

impl PluginCommand for CblDocImport {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl doc import"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .named(
                "id-column",
                SyntaxShape::String,
                "The name of the id column (defaults to 'id')",
                Some('i'),
            )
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
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Import documents from a list of records"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "[{id: 'doc1', name: 'John'}, {id: 'doc2', name: 'Jane'}] | cbl doc import",
                description: "Import documents from a list of records using 'id' column as document ID",
                result: None,
            },
            Example {
                example: "[{doc_id: 'doc1', name: 'John'}, {doc_id: 'doc2', name: 'Jane'}] | cbl doc import --id-column doc_id",
                description: "Import documents using 'doc_id' column as document ID",
                result: None,
            },
        ]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let id_column = call.get_flag::<String>("id-column")?;
        let id_column = id_column.unwrap_or_else(|| String::from("id"));

        // Get database parameters
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let encryption_key = call.get_flag::<String>("encryption-key")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;

        let context = plugin.get_context();
        let doc_ops = document_ops::DocumentOperations;
        doc_ops.import_documents(
            &context,
            engine,
            input,
            id_column,
            db_name,
            db_path,
            encryption_key,
            scope,
            collection,
            call.head,
        )
    }
}
