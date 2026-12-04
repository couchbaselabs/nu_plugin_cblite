use crate::CouchbaseLitePlugin;
use crate::ops::vector_ops;
use nu_plugin::{EvaluatedCall, PluginCommand};
use nu_protocol::{Category, Example, LabeledError, PipelineData, Signature, SyntaxShape};

// ── cbl vector index create ───────────────────────────────────────────────────

pub struct CblVectorIndexCreate;

impl PluginCommand for CblVectorIndexCreate {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector index create"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Vector index name")
            .required("field", SyntaxShape::String, "Document field whose value is the vector")
            .required("dimensions", SyntaxShape::Int, "Number of dimensions in each vector")
            .named("centroids", SyntaxShape::Int, "Number of centroids (default: sqrt(dimensions))", Some('n'))
            .named("distance", SyntaxShape::String, "Distance metric: euclidean_squared (default), euclidean, cosine, dot", Some('m'))
            .named("encoding", SyntaxShape::String, "How vectors are stored: none (default, lossless), sq4, sq6, sq8 (scalar quantizer, bits per dimension) or pq:<subquantizers>x<bits> (product quantizer, e.g. pq:8x8)", Some('e'))
            .named("min-training-size", SyntaxShape::Int, "Vectors needed before the index trains (default: the number of centroids; 0 = automatic)", None)
            .named("max-training-size", SyntaxShape::Int, "Most vectors used for training (default: automatic)", None)
            .named("num-probes", SyntaxShape::Int, "Centroids searched per query (default: automatic)", None)
            .switch("lazy", "Create a lazy index, filled with 'cbl vector index update' instead of by the database", None)
            .named("extension-path", SyntaxShape::String, "Path to the CouchbaseLiteVectorSearch extension directory", Some('x'))
            .named("scope", SyntaxShape::String, "Scope name (uses context if not provided)", Some('s'))
            .named("database", SyntaxShape::String, "Database name (uses context if not provided)", Some('d'))
            .named("path", SyntaxShape::String, "Database path (uses context if not provided)", Some('p'))
            .named("collection", SyntaxShape::String, "Collection name (uses context if not provided)", Some('c'))
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Create a vector index for similarity search (add --lazy to fill it yourself)"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl vector index create embed_idx embedding 384",
                description: "Create a 384-dimensional vector index on the 'embedding' field",
                result: None,
            },
            Example {
                example: "cbl vector index create embed_idx embedding 384 --distance cosine --extension-path /opt/cblite/extensions",
                description: "Create with cosine distance and explicit extension path",
                result: None,
            },
            Example {
                example: "cbl vector index create embed_idx embedding 384 --encoding pq:8x8 --num-probes 8",
                description: "Store the vectors with a product quantizer (smaller index) and search 8 centroids per query",
                result: None,
            },
            Example {
                example: "cbl vector index create embed_idx embedding 384 --lazy",
                description: "Create a lazy index; fill it with 'cbl vector index update'",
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
        let index_name = call.req::<String>(0)?;
        let field = call.req::<String>(1)?;
        let dimensions = call.req::<i64>(2)?;
        let centroids = call.get_flag::<i64>("centroids")?;
        let metric = call.get_flag::<String>("distance")?;
        let ext_path = call.get_flag::<String>("extension-path")?;
        let options = vector_ops::VectorIndexOptions {
            encoding: call.get_flag::<String>("encoding")?,
            min_training_size: call.get_flag::<i64>("min-training-size")?,
            max_training_size: call.get_flag::<i64>("max-training-size")?,
            num_probes: call.get_flag::<i64>("num-probes")?,
            lazy: call.has_flag("lazy")?,
        };

        #[cfg(feature = "enterprise")]
        {
            let default_path = crate::context::vector_search_path();
            let path = ext_path.as_deref().unwrap_or(default_path.as_str());
            couchbase_lite::enable_vector_search(path).map_err(|e| {
                LabeledError::new("Failed to load vector search extension")
                    .with_label(
                        format!("{e}. Set --extension-path to the directory containing CouchbaseLiteVectorSearch."),
                        call.head,
                    )
            })?;
        }

        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::create_vector_index(
            &context, index_name, field, dimensions, centroids, metric, options, db_name, db_path,
            scope, collection, call.head,
        )
    }
}

// ── cbl vector index update ───────────────────────────────────────────────────

pub struct CblVectorIndexUpdate;

impl PluginCommand for CblVectorIndexUpdate {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector index update"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Vector index name")
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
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
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .input_output_types(vec![(
                nu_protocol::Type::List(Box::new(nu_protocol::Type::Any)),
                nu_protocol::Type::String,
            )])
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Feed computed vectors into a lazy vector index"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: r#"[[id, vector]; ["doc1", [0.1, 0.2, 0.3]] ["doc2", [0.4, 0.5, 0.6]]] | cbl vector index update embed_idx"#,
            description: "Feed two pre-computed vectors into the index",
            result: None,
        }]
    }

    fn run(
        &self,
        plugin: &Self::Plugin,
        _engine: &nu_plugin::EngineInterface,
        call: &EvaluatedCall,
        input: PipelineData,
    ) -> Result<PipelineData, LabeledError> {
        let index_name = call.req::<String>(0)?;
        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::update_index(
            &context, index_name, input, db_name, db_path, scope, collection, call.head,
        )
    }
}

// ── cbl vector search ─────────────────────────────────────────────────────────

pub struct CblVectorSearch;

impl PluginCommand for CblVectorSearch {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector search"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required(
                "vector",
                SyntaxShape::String,
                "Query vector as a JSON array, e.g. '[0.1, 0.2, 0.3]'",
            )
            .required(
                "field",
                SyntaxShape::String,
                "Document field that holds the stored vectors",
            )
            .required("limit", SyntaxShape::Int, "Maximum number of results")
            .named(
                "index",
                SyntaxShape::String,
                "Vector index name hint",
                Some('i'),
            )
            .named(
                "distance",
                SyntaxShape::String,
                "Distance metric: euclidean_squared (default), euclidean, cosine, dot",
                Some('m'),
            )
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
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
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Search for nearest neighbours using APPROX_VECTOR_DISTANCE"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl vector search '[0.1, 0.2, 0.3]' embedding 10",
                description: "Find the 10 nearest documents to the given vector",
                result: None,
            },
            Example {
                example: "cbl vector search '[0.1, 0.2, 0.3]' embedding 5 --index embed_idx --distance cosine",
                description: "Search with a specific index and cosine distance",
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
        let vector_str = call.req::<String>(0)?;
        let vector_data = crate::commands::cblite::utils::parse_vector_string(&vector_str)
            .map_err(|e| {
                LabeledError::new("Invalid vector").with_label(format!("{e}"), call.head)
            })?;
        let field = call.req::<String>(1)?;
        let limit = call.req::<i64>(2)?;
        let index_name = call.get_flag::<String>("index")?;
        let metric = call.get_flag::<String>("distance")?;

        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::search_vectors(
            &context,
            vector_data,
            field,
            limit,
            index_name,
            metric,
            db_name,
            db_path,
            scope,
            collection,
            call.head,
        )
    }
}

// ── cbl vector index pending ──────────────────────────────────────────────────

pub struct CblVectorIndexPending;

impl PluginCommand for CblVectorIndexPending {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector index pending"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Vector index name")
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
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
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "List entries that need vectors computed for a lazy vector index"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![
            Example {
                example: "cbl vector index pending embed_idx",
                description: "List all entries that need vectors computed",
                result: None,
            },
            Example {
                example: r#"cbl vector index pending embed_idx
  | each { |row| $row | insert vector (my-embed $row.value) }
  | cbl vector index update embed_idx"#,
                description: "Full round-trip: inspect pending values, compute embeddings, update index",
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
        let index_name = call.req::<String>(0)?;
        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::pending_entries(
            &context, index_name, db_name, db_path, scope, collection, call.head,
        )
    }
}

// ── cbl vector index list ─────────────────────────────────────────────────────

pub struct CblVectorIndexList;

impl PluginCommand for CblVectorIndexList {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector index list"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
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
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "List all indexes in the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl vector index list",
            description: "List all indexes in the current collection",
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
        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::list_vector_indexes(
            &context, db_name, db_path, scope, collection, call.head,
        )
    }
}

// ── cbl vector index delete ───────────────────────────────────────────────────

pub struct CblVectorIndexDelete;

impl PluginCommand for CblVectorIndexDelete {
    type Plugin = CouchbaseLitePlugin;

    fn name(&self) -> &str {
        "cbl vector index delete"
    }

    fn signature(&self) -> Signature {
        Signature::build(self.name())
            .required("name", SyntaxShape::String, "Vector index name")
            .named(
                "scope",
                SyntaxShape::String,
                "Scope name (uses context if not provided)",
                Some('s'),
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
                "collection",
                SyntaxShape::String,
                "Collection name (uses context if not provided)",
                Some('c'),
            )
            .category(Category::Database)
    }

    fn description(&self) -> &str {
        "Delete a vector index from the current collection"
    }

    fn examples(&self) -> Vec<Example<'_>> {
        vec![Example {
            example: "cbl vector index delete embed_idx",
            description: "Delete the 'embed_idx' vector index",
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
        let index_name = call.req::<String>(0)?;
        let context = plugin.get_context();
        let db_name = call.get_flag::<String>("database")?;
        let db_path = call.get_flag::<String>("path")?;
        let scope = call.get_flag::<String>("scope")?;
        let collection = call.get_flag::<String>("collection")?;
        vector_ops::VectorOperations::delete_vector_index(
            &context, index_name, db_name, db_path, scope, collection, call.head,
        )
    }
}
