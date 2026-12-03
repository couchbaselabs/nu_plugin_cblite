//! Vector search operations for CouchbaseLite plugin.
//!
//! Wraps the real enterprise vector index API:
//!   - `Collection::create_vector_index` (VectorIndexConfiguration)
//!   - `QueryIndex::begin_update` + `IndexUpdater` for lazy index population
//!   - `APPROX_VECTOR_DISTANCE` N1QL for similarity search

use couchbase_lite::{DistanceMetric, IndexUpdater, VectorEncoding, VectorIndexConfiguration};
use nu_protocol::{LabeledError, PipelineData, Span, Value};

use crate::context::CblContext;
use crate::ops::operations::SuccessFormatter;

pub struct VectorOperations;

/// The limit that means "every pending entry" when updating a lazy index. The library fails with
/// "datatype mismatch" for limits around `i64::MAX` and above (`usize::MAX` included), so this
/// is a number no database reaches (newer versions of the crate cap the limit themselves).
const ALL_PENDING: usize = u32::MAX as usize;

/// The tuning options of `cbl vector index create`, as given on the command line.
#[derive(Debug, Default, Clone)]
pub struct VectorIndexOptions {
    /// `none`, `sq4`, `sq6`, `sq8` or `pq:<subquantizers>x<bits>`.
    pub encoding: Option<String>,
    pub min_training_size: Option<i64>,
    pub max_training_size: Option<i64>,
    pub num_probes: Option<i64>,
    /// A lazy index is filled by `cbl vector index update` instead of by the database.
    pub lazy: bool,
}

/// Parses `--encoding`: `none` (4 bytes per dimension, lossless), `sq4`/`sq6`/`sq8` (scalar
/// quantizer, that many bits per dimension) or `pq:<subquantizers>x<bits>` (product quantizer).
pub fn parse_encoding(value: &str, dimensions: i64) -> Result<VectorEncoding, String> {
    use couchbase_lite::ScalarQuantizerType;
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "none" => Ok(VectorEncoding::None),
        "sq4" => Ok(VectorEncoding::ScalarQuantizer(ScalarQuantizerType::SQ4)),
        "sq6" => Ok(VectorEncoding::ScalarQuantizer(ScalarQuantizerType::SQ6)),
        "sq8" => Ok(VectorEncoding::ScalarQuantizer(ScalarQuantizerType::SQ8)),
        other => {
            let spec = other.strip_prefix("pq:").ok_or_else(|| {
                format!("'{other}' is not an encoding: use none, sq4, sq6, sq8 or pq:<subquantizers>x<bits>")
            })?;
            let (subquantizers, bits) = spec
                .split_once('x')
                .and_then(|(s, b)| Some((s.parse::<i64>().ok()?, b.parse::<i64>().ok()?)))
                .ok_or_else(|| format!("'{other}': a product quantizer is written pq:<subquantizers>x<bits>, like pq:8x8"))?;
            if subquantizers < 2 || dimensions % subquantizers != 0 {
                return Err(format!(
                    "pq needs more than one subquantizer, and the number of dimensions ({dimensions}) must be a multiple of it"
                ));
            }
            if !(4..=12).contains(&bits) {
                return Err(format!("pq bits must be from 4 to 12, not {bits}"));
            }
            Ok(VectorEncoding::ProductQuantizer {
                subquantizers: subquantizers as u32,
                bits: bits as u32,
            })
        }
    }
}

/// A non-negative size option as a `u32`.
fn non_negative(value: i64, flag: &str, span: Span) -> Result<u32, LabeledError> {
    u32::try_from(value).map_err(|_| {
        LabeledError::new(format!("Invalid --{flag}"))
            .with_label("must be zero (automatic) or a positive number", span)
    })
}

impl VectorOperations {
    // ── create_vector_index ───────────────────────────────────────────────────

    pub fn create_vector_index(
        context: &CblContext,
        index_name: String,
        field: String,
        dimensions: i64,
        centroids: Option<i64>,
        metric: Option<String>,
        options: VectorIndexOptions,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        validate_index_name(&index_name)?;
        validate_dimensions(dimensions)?;

        let (database, scope_name, collection_name) = get_database_scope_collection_with_params(
            context, db_name, db_path, scope, collection, span,
        )?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found").with_label("Scope does not exist", span)
            })?;

        let collection = scope
            .collection(collection_name)
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist", span)
            })?;

        let centroids_val = centroids
            .unwrap_or_else(|| ((dimensions as f64).sqrt().ceil() as i64).max(2))
            .max(2) as u32;

        let distance_metric = parse_metric(metric.as_deref(), span)?;

        let encoding = match options.encoding.as_deref() {
            None => VectorEncoding::None,
            Some(value) => parse_encoding(value, dimensions).map_err(|problem| {
                LabeledError::new("Invalid --encoding").with_label(problem, span)
            })?,
        };
        // Allow training with as few vectors as the centroid count by default, so small
        // collections can be queried immediately.
        let min_training_size = match options.min_training_size {
            Some(n) => non_negative(n, "min-training-size", span)?,
            None => centroids_val,
        };
        let max_training_size = match options.max_training_size {
            Some(n) => non_negative(n, "max-training-size", span)?,
            None => 0,
        };
        if max_training_size != 0 && max_training_size < min_training_size {
            return Err(LabeledError::new("Invalid training sizes").with_label(
                format!("--max-training-size ({max_training_size}) is below --min-training-size ({min_training_size})"),
                span,
            ));
        }
        let num_probes = match options.num_probes {
            Some(n) => non_negative(n, "num-probes", span)?,
            None => 0,
        };

        let config = VectorIndexConfiguration {
            lazy: options.lazy,
            metric: distance_metric,
            encoding,
            min_training_size,
            max_training_size,
            num_probes,
            ..VectorIndexConfiguration::new(&field, dimensions as u32, centroids_val)
        };

        collection
            .create_vector_index(&index_name, &config)
            .map_err(|e| {
                LabeledError::new("Failed to create vector index").with_label(format!("{e}"), span)
            })?;

        Ok(SuccessFormatter::with_name(
            "Vector index",
            &index_name,
            span,
        ))
    }

    // ── pending_entries ───────────────────────────────────────────────────────

    /// Returns the pending entries for a lazy vector index as a list of records.
    ///
    /// Each record has:
    ///   - `index`  : int    — position in the updater (pass back to `update_index`)
    ///   - `value`  : any    — the document field expression result (the raw value
    ///                         CBL needs a vector for, e.g. a text string or existing
    ///                         partial embedding)
    ///
    /// The updater is opened and immediately closed (without calling `finish`),
    /// so the entries remain pending. The next `begin_update` call on the same
    /// index will return the same entries in the same order.
    ///
    /// Typical workflow:
    ///   cbl vector index pending embed_idx
    ///   | each { |row| {index: $row.index, vector: (my-embed $row.value)} }
    ///   | cbl vector index update embed_idx
    pub fn pending_entries(
        context: &CblContext,
        index_name: String,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let (database, scope_name, collection_name) = get_database_scope_collection_with_params(
            context, db_name, db_path, scope, collection, span,
        )?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found").with_label("Scope does not exist", span)
            })?;

        let collection = scope
            .collection(collection_name)
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist", span)
            })?;

        let index = collection.get_index(&index_name).map_err(|e| {
            LabeledError::new("Failed to get index").with_label(format!("{e}"), span)
        })?;

        let updater = match index.begin_update(ALL_PENDING).map_err(|e| {
            LabeledError::new("Failed to begin index update").with_label(format!("{e}"), span)
        })? {
            Some(u) => u,
            None => {
                return Ok(PipelineData::Value(Value::list(vec![], span), None));
            }
        };

        // Materialise all pending entries into Nu records.
        // We use `value(i)` rather than the Iterator so we can capture the index.
        let count = updater.pending_count();
        let mut rows = Vec::with_capacity(count);

        for i in 0..count {
            let nu_val = crate::fleece_nu::fleece_to_nu(updater.value(i), span);

            let record = Value::record(
                nu_protocol::Record::from_iter(vec![
                    ("index".to_string(), Value::int(i as i64, span)),
                    ("value".to_string(), nu_val),
                ]),
                span,
            );
            rows.push(record);
        }

        // Drop the updater without calling finish — entries remain pending.
        drop(updater);

        Ok(PipelineData::Value(Value::list(rows, span), None))
    }

    // ── update_index ──────────────────────────────────────────────────────────

    /// Feeds vectors into a lazy index from a pipeline of `{id, vector}` records.
    ///
    /// The pipeline must contain exactly as many records as the index has pending
    /// entries. Each record must have a `vector` field (list of floats). The `id`
    /// field is optional and used only for error messages.
    pub fn update_index(
        context: &CblContext,
        index_name: String,
        input: PipelineData,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let (database, scope_name, collection_name) = get_database_scope_collection_with_params(
            context, db_name, db_path, scope, collection, span,
        )?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found").with_label("Scope does not exist", span)
            })?;

        let collection = scope
            .collection(collection_name)
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist", span)
            })?;

        let index = collection.get_index(&index_name).map_err(|e| {
            LabeledError::new("Failed to get index").with_label(format!("{e}"), span)
        })?;

        let updater = match index.begin_update(ALL_PENDING).map_err(|e| {
            LabeledError::new("Failed to begin index update").with_label(format!("{e}"), span)
        })? {
            Some(u) => u,
            None => {
                return Ok(SuccessFormatter::simple(
                    "Vector index is already up-to-date",
                    span,
                ));
            }
        };

        let pending = updater.pending_count();
        let records: Vec<Value> = input.into_iter().collect();

        // If records carry an `index` field (produced by `cbl vector index pending`),
        // use that as the updater position. Otherwise fall back to positional order
        // and require an exact count match.
        let has_index_field = records
            .first()
            .and_then(|r| r.as_record().ok())
            .map(|r| r.get("index").is_some())
            .unwrap_or(false);

        let mut updated = 0usize;

        if has_index_field {
            // Sparse update: each record carries its own updater index.
            // Pre-collect (idx, vector) pairs and the set of covered indices.
            let mut pairs: Vec<(usize, Vec<f32>)> = Vec::with_capacity(records.len());
            let mut covered = std::collections::HashSet::new();

            for record in &records {
                let rec = record.as_record().map_err(|_| {
                    LabeledError::new("Expected a record with 'index' and 'vector' fields")
                })?;
                let idx = rec
                    .get("index")
                    .ok_or_else(|| LabeledError::new("Missing 'index' field in record"))?
                    .as_int()
                    .map_err(|_| LabeledError::new("'index' field must be an integer"))?
                    as usize;

                if idx >= pending {
                    return Err(LabeledError::new(format!(
                        "Record index {idx} is out of range (index has {pending} pending entries)"
                    )));
                }

                let vector = extract_vector(record, idx, span)?;
                let floats: Vec<f32> = vector.iter().map(|v| *v as f32).collect();
                covered.insert(idx);
                pairs.push((idx, floats));
            }

            // Apply vectors.
            for (idx, floats) in &pairs {
                updater.set_vector(*idx, floats).map_err(|e| {
                    LabeledError::new("Failed to set vector")
                        .with_label(format!("Entry {idx}: {e}"), span)
                })?;
                updated += 1;
            }

            // Skip entries not covered by the pipeline.
            // Use UFCS to call the inherent `skip` method, not Iterator::skip.
            for i in 0..pending {
                if !covered.contains(&i) {
                    IndexUpdater::skip(&updater, i);
                }
            }
        } else {
            // Positional update: pipeline must cover all pending entries exactly.
            if records.len() != pending {
                return Err(LabeledError::new("Vector count mismatch").with_label(
                    format!(
                        "Index has {pending} pending entries but pipeline provided {}. \
                         Use 'cbl vector index pending' to inspect pending entries first.",
                        records.len()
                    ),
                    span,
                ));
            }

            for (i, record) in records.iter().enumerate() {
                let vector = extract_vector(record, i, span)?;
                let floats: Vec<f32> = vector.iter().map(|v| *v as f32).collect();
                updater.set_vector(i, &floats).map_err(|e| {
                    LabeledError::new("Failed to set vector")
                        .with_label(format!("Entry {i}: {e}"), span)
                })?;
            }
            updated = pending;
        }

        updater.finish().map_err(|e| {
            LabeledError::new("Failed to finish index update").with_label(format!("{e}"), span)
        })?;

        Ok(SuccessFormatter::simple(
            &format!("Updated {updated} vectors in index '{index_name}'"),
            span,
        ))
    }

    // ── search_vectors ────────────────────────────────────────────────────────

    pub fn search_vectors(
        context: &CblContext,
        vector_data: Vec<f64>,
        field: String,
        limit: i64,
        index_name: Option<String>,
        metric: Option<String>,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        if vector_data.is_empty() {
            return Err(LabeledError::new("Vector cannot be empty"));
        }
        validate_limit(limit)?;

        // The query vector is a parameter, not part of the query text: a function can't take more
        // than 127 arguments, so a vector of 128 or more floats written as an array literal
        // fails ("Wrong number of arguments to array_of()").
        let vector_param = "$vector";
        let avd = match (metric.as_deref(), index_name.as_deref()) {
            (Some(m), Some(idx)) => {
                format!("APPROX_VECTOR_DISTANCE({field}, {vector_param}, \"{m}\", \"{idx}\")")
            }
            (Some(m), None) => {
                format!("APPROX_VECTOR_DISTANCE({field}, {vector_param}, \"{m}\")")
            }
            (None, _) => format!("APPROX_VECTOR_DISTANCE({field}, {vector_param})"),
        };

        // Search the collection that was asked for (a bare `FROM _` is always the default one).
        let (_, scope_name, collection_name) = get_database_scope_collection_with_params(
            context,
            db_name.clone(),
            db_path.clone(),
            scope,
            collection,
            span,
        )?;
        let query = format!(
            "SELECT META().id, {avd} AS distance FROM {scope_name}.{collection_name} \
             ORDER BY {avd} LIMIT {limit}"
        );
        let bindings = nu_protocol::record! {
            "vector" => Value::list(
                vector_data.iter().map(|f| Value::float(*f, span)).collect(),
                span,
            ),
        };

        crate::ops::query_ops::QueryOperations::execute_query_with_bindings(
            context,
            query,
            Some(limit),
            false,
            db_name,
            db_path,
            None,
            None,
            None,
            Some(&bindings),
            span,
        )
    }

    // ── list_vector_indexes ───────────────────────────────────────────────────

    pub fn list_vector_indexes(
        context: &CblContext,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        let (database, scope_name, collection_name) = get_database_scope_collection_with_params(
            context, db_name, db_path, scope, collection, span,
        )?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found").with_label("Scope does not exist", span)
            })?;

        let collection = scope
            .collection(collection_name)
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist", span)
            })?;

        let index_names = collection.get_index_names().map_err(|e| {
            LabeledError::new("Failed to list indexes").with_label(format!("{e}"), span)
        })?;

        let rows: Vec<Value> = index_names
            .iter()
            .filter_map(|v| v.as_string().map(|s| s.to_string()))
            .map(|name| {
                Value::record(
                    nu_protocol::Record::from_iter(vec![(
                        "name".to_string(),
                        Value::string(name, span),
                    )]),
                    span,
                )
            })
            .collect();

        if rows.is_empty() {
            Ok(SuccessFormatter::simple("No indexes found", span))
        } else {
            Ok(PipelineData::Value(Value::list(rows, span), None))
        }
    }

    // ── delete_vector_index ───────────────────────────────────────────────────

    pub fn delete_vector_index(
        context: &CblContext,
        index_name: String,
        db_name: Option<String>,
        db_path: Option<String>,
        scope: Option<String>,
        collection: Option<String>,
        span: Span,
    ) -> Result<PipelineData, LabeledError> {
        validate_index_name(&index_name)?;

        let (database, scope_name, collection_name) = get_database_scope_collection_with_params(
            context, db_name, db_path, scope, collection, span,
        )?;

        let scope = database
            .scope(scope_name)
            .map_err(|e| {
                LabeledError::new("Failed to get scope")
                    .with_label(format!("Scope error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Scope not found").with_label("Scope does not exist", span)
            })?;

        let collection = scope
            .collection(collection_name)
            .map_err(|e| {
                LabeledError::new("Failed to get collection")
                    .with_label(format!("Collection error: {e}"), span)
            })?
            .ok_or_else(|| {
                LabeledError::new("Collection not found")
                    .with_label("Collection does not exist", span)
            })?;

        collection.delete_index(&index_name).map_err(|e| {
            LabeledError::new("Failed to delete vector index").with_label(format!("{e}"), span)
        })?;

        Ok(SuccessFormatter::with_name(
            "Vector index",
            &index_name,
            span,
        ))
    }
}

// ── helpers ───────────────────────────────────────────────────────────────────

/// Resolve database, scope, and collection from explicit overrides or active context.
fn get_database_scope_collection_with_params(
    context: &CblContext,
    db_name: Option<String>,
    db_path: Option<String>,
    scope: Option<String>,
    collection: Option<String>,
    span: Span,
) -> Result<(couchbase_lite::Database, String, String), LabeledError> {
    use crate::ops::operations::DatabaseConnection;
    struct V;
    impl DatabaseConnection for V {}

    // Resolve database: explicit params → registered name lookup → active context.
    let database =
        DatabaseConnection::open_database(&V, context, db_name.clone(), db_path, None, span)?;

    // Resolve scope/collection: explicit flags → active context for the named db → "_default".
    let (ctx_scope, ctx_collection) = if let Some(ref name) = db_name {
        if let Some(db_info) = context.registered_databases.get(name) {
            let s = db_info
                .active_scope
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| "_default".to_string());
            let c = db_info
                .active_collection
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| "_default".to_string());
            (s, c)
        } else {
            ("_default".to_string(), "_default".to_string())
        }
    } else {
        // Fall back to the active database's scope/collection.
        let (s, c) = if let Some(active_name) = context.get_active() {
            if let Some(db_info) = context.registered_databases.get(&active_name) {
                let s = db_info
                    .active_scope
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| "_default".to_string());
                let c = db_info
                    .active_collection
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| "_default".to_string());
                (s, c)
            } else {
                ("_default".to_string(), "_default".to_string())
            }
        } else {
            ("_default".to_string(), "_default".to_string())
        };
        (s, c)
    };

    let scope_name = scope.unwrap_or(ctx_scope);
    let collection_name = collection.unwrap_or(ctx_collection);

    Ok((database, scope_name, collection_name))
}

fn get_database_scope_collection(
    context: &CblContext,
    span: Span,
) -> Result<(couchbase_lite::Database, String, String), LabeledError> {
    let database = context.get_active_database().ok_or_else(|| {
        LabeledError::new("No active database")
            .with_label("Use 'cbl-cbm use <name>' to select a database", span)
    })?;

    let (scope_name, collection_name) = {
        if let Some(active_db_name) = &context.get_active() {
            if let Some(db_info) = context.get_registered_databases().get(active_db_name) {
                let scope = db_info.active_scope.lock().unwrap().clone();
                let collection = db_info.active_collection.lock().unwrap().clone();
                (scope, collection)
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    };

    Ok((
        database,
        scope_name.unwrap_or_else(|| "_default".to_string()),
        collection_name.unwrap_or_else(|| "_default".to_string()),
    ))
}

fn parse_metric(metric: Option<&str>, span: Span) -> Result<DistanceMetric, LabeledError> {
    match metric.unwrap_or("euclidean_squared") {
        "euclidean" => Ok(DistanceMetric::Euclidean),
        "euclidean_squared" | "euclidean-squared" => Ok(DistanceMetric::EuclideanSquared),
        "cosine" => Ok(DistanceMetric::Cosine),
        "dot" | "dot_product" => Ok(DistanceMetric::Dot),
        other => Err(
            LabeledError::new(format!("Unknown distance metric: '{other}'")).with_label(
                "Valid values: euclidean, euclidean_squared, cosine, dot",
                span,
            ),
        ),
    }
}

fn extract_vector(record: &Value, index: usize, span: Span) -> Result<Vec<f64>, LabeledError> {
    let rec = record.as_record().map_err(|_| {
        LabeledError::new(format!("Entry {index}: expected a record")).with_label(
            "Each pipeline item must be a record with a 'vector' field",
            span,
        )
    })?;

    let vec_val = rec.get("vector").ok_or_else(|| {
        LabeledError::new(format!("Entry {index}: missing 'vector' field")).with_label(
            "Record must have a 'vector' field containing a list of floats",
            span,
        )
    })?;

    let list = vec_val.as_list().map_err(|_| {
        LabeledError::new(format!("Entry {index}: 'vector' must be a list"))
            .with_label("Expected a list of floats", span)
    })?;

    list.iter()
        .enumerate()
        .map(|(j, v)| {
            v.as_float()
                .or_else(|_| v.as_int().map(|i| i as f64))
                .map_err(|_| {
                    LabeledError::new(format!("Entry {index}, element {j}: expected a number"))
                        .with_label("Vector elements must be floats or ints", span)
                })
        })
        .collect()
}

fn validate_index_name(name: &str) -> Result<(), LabeledError> {
    if name.trim().is_empty() {
        return Err(LabeledError::new("Vector index name cannot be empty"));
    }
    if name.len() > 255 {
        return Err(LabeledError::new(
            "Vector index name too long (max 255 characters)",
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return Err(LabeledError::new(
            "Vector index name may only contain alphanumeric characters, underscores, and hyphens",
        ));
    }
    Ok(())
}

fn validate_dimensions(dimensions: i64) -> Result<(), LabeledError> {
    if dimensions <= 0 {
        return Err(LabeledError::new("Vector dimensions must be positive"));
    }
    if dimensions > 4096 {
        return Err(LabeledError::new("Vector dimensions too large (max 4096)"));
    }
    Ok(())
}

fn validate_limit(limit: i64) -> Result<(), LabeledError> {
    if limit <= 0 {
        return Err(LabeledError::new("Search limit must be positive"));
    }
    if limit > 10000 {
        return Err(LabeledError::new("Search limit too large (max 10000)"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_index_name_empty() {
        assert!(validate_index_name("").is_err());
    }
    #[test]
    fn validate_index_name_too_long() {
        assert!(validate_index_name(&"a".repeat(256)).is_err());
    }
    #[test]
    fn validate_index_name_invalid_chars() {
        assert!(validate_index_name("bad name").is_err());
    }
    #[test]
    fn validate_index_name_ok() {
        assert!(validate_index_name("valid_index-123").is_ok());
    }
    #[test]
    fn validate_dimensions_zero() {
        assert!(validate_dimensions(0).is_err());
    }
    #[test]
    fn validate_dimensions_too_large() {
        assert!(validate_dimensions(5000).is_err());
    }
    #[test]
    fn validate_dimensions_ok() {
        assert!(validate_dimensions(384).is_ok());
    }
    #[test]
    fn validate_limit_zero() {
        assert!(validate_limit(0).is_err());
    }
    #[test]
    fn validate_limit_too_large() {
        assert!(validate_limit(20000).is_err());
    }
    #[test]
    fn validate_limit_ok() {
        assert!(validate_limit(100).is_ok());
    }

    #[test]
    fn encodings_are_parsed_case_insensitively() {
        use couchbase_lite::ScalarQuantizerType as Sq;
        assert!(matches!(
            parse_encoding("none", 384),
            Ok(VectorEncoding::None)
        ));
        assert!(matches!(
            parse_encoding("SQ8", 384),
            Ok(VectorEncoding::ScalarQuantizer(Sq::SQ8))
        ));
        assert!(matches!(
            parse_encoding(" sq6 ", 384),
            Ok(VectorEncoding::ScalarQuantizer(Sq::SQ6))
        ));
        assert!(matches!(
            parse_encoding("sq4", 384),
            Ok(VectorEncoding::ScalarQuantizer(Sq::SQ4))
        ));
        assert!(matches!(
            parse_encoding("PQ:8x8", 384),
            Ok(VectorEncoding::ProductQuantizer {
                subquantizers: 8,
                bits: 8
            })
        ));
    }

    #[test]
    fn bad_encodings_say_what_is_wrong() {
        let err = |v: &str, dims: i64| parse_encoding(v, dims).err().expect("should be rejected");
        assert!(err("sq5", 384).contains("not an encoding"));
        assert!(err("", 384).contains("not an encoding"));
        assert!(err("pq", 384).contains("not an encoding"));
        assert!(err("pq:8", 384).contains("pq:<subquantizers>x<bits>"));
        assert!(err("pq:ax8", 384).contains("pq:<subquantizers>x<bits>"));
        // the subquantizers must divide the dimensions, and there must be several
        assert!(err("pq:7x8", 384).contains("multiple"));
        assert!(err("pq:1x8", 384).contains("more than one"));
        assert!(err("pq:0x8", 384).contains("more than one"));
        // 4 to 12 bits
        assert!(err("pq:8x3", 384).contains("4 to 12"));
        assert!(err("pq:8x13", 384).contains("4 to 12"));
        assert!(parse_encoding("pq:8x4", 384).is_ok() && parse_encoding("pq:8x12", 384).is_ok());
    }

    #[test]
    fn sizes_must_not_be_negative() {
        assert_eq!(non_negative(0, "x", Span::unknown()).unwrap(), 0);
        assert_eq!(non_negative(1000, "x", Span::unknown()).unwrap(), 1000);
        assert!(non_negative(-1, "x", Span::unknown()).is_err());
    }
    #[test]
    fn parse_metric_known() {
        assert!(parse_metric(Some("cosine"), Span::unknown()).is_ok());
        assert!(parse_metric(Some("dot"), Span::unknown()).is_ok());
        assert!(parse_metric(Some("euclidean"), Span::unknown()).is_ok());
        assert!(parse_metric(Some("euclidean_squared"), Span::unknown()).is_ok());
    }
    #[test]
    fn parse_metric_unknown() {
        assert!(parse_metric(Some("manhattan"), Span::unknown()).is_err());
    }
}
