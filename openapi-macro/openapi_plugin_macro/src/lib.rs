//! Procedural macro: openapi_nu!(spec = <string literal> | include_str!("path/to/spec"))
//!
//! Expands into complete Nushell plugin code (structs, impls, helpers).
//! - Parses YAML or JSON at compile time.
//! - Generates real Rust items (no string templating).
//! - Safely handles weird parameter names like "#name", "x.custom", "user-id", etc.
//!
//! In the *generated* code you’ll use cbm vars named after your OpenAPI title
//! (PascalCase → UPPER_SNAKE), e.g., if title is "My API":
//!   MY_API_BASE_URL, MY_API_API_KEY, MY_API_TIMEOUT, MY_API_USER_AGENT, MY_API_VERBOSE.

use proc_macro::TokenStream;
use proc_macro2::{Ident, Literal, Span, TokenStream as TS};
use quote::{format_ident, quote};
use syn::{
    Expr, ExprLit, ExprMacro, Lit, LitBool, LitStr, Macro, Token, parse::Parse, parse_macro_input,
};

use openapiv3::{OpenAPI, Operation, Parameter, PathItem, ReferenceOr};
use syn::parse::ParseStream;

/// openapi_nu!(spec = <expr>)
/// where <expr> is either a string literal or include_str!("path")
use syn::punctuated::Punctuated;

struct MacroInput {
    spec_expr: Expr,
    public_expr: Expr,
}

impl Parse for MacroInput {
    fn parse(input: ParseStream<'_>) -> Result<Self, syn::Error> {
        let pairs = Punctuated::<KeyValue, Token![,]>::parse_terminated(input)?;

        let mut spec = None::<Expr>;
        let mut public = None::<Expr>;

        for kv in pairs {
            match kv.key.to_string().as_str() {
                "spec" => {
                    if spec.is_some() {
                        return Err(syn::Error::new_spanned(kv.key, "duplicate `spec`"));
                    }
                    spec = Some(kv.value);
                }
                "public" => {
                    if public.is_some() {
                        return Err(syn::Error::new_spanned(kv.key, "duplicate `public`"));
                    }
                    public = Some(kv.value);
                }
                other => {
                    return Err(syn::Error::new_spanned(
                        kv.key,
                        format!("unknown key `{other}`"),
                    ));
                }
            }
        }

        let spec_expr = spec.ok_or_else(|| input.error("missing `spec = <expr>`"))?;
        let public_expr = public.ok_or_else(|| input.error("missing `public = <expr>`"))?;
        Ok(Self {
            spec_expr,
            public_expr,
        })
    }
}

struct KeyValue {
    key: Ident,
    value: Expr,
}

impl Parse for KeyValue {
    fn parse(input: ParseStream<'_>) -> Result<Self, syn::Error> {
        let key: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        let value: Expr = input.parse()?;
        Ok(Self { key, value })
    }
}

#[proc_macro]
pub fn openapi_nu(input: TokenStream) -> TokenStream {
    let MacroInput {
        spec_expr,
        public_expr,
    } = parse_macro_input!(input as MacroInput);
    // Resolve the spec contents now (supports string literal or include_str!("path"))
    let spec_src = match resolve_spec_to_string(&spec_expr) {
        Ok(s) => s,
        Err(e) => return e.to_compile_error().into(),
    };

    let public = match resolve_spec_to_bool(&public_expr) {
        Ok(s) => s,
        Err(e) => return e.to_compile_error().into(),
    };

    // Parse OpenAPI
    let openapi: OpenAPI = parse_openapi(&spec_src).unwrap_or_else(|e| {
        panic!("Failed to parse OpenAPI spec: {e}");
    });

    // Build tokens from OpenAPI
    let ts = build_from_openapi(&openapi, public);
    ts.into()
}

/* ------------------------ Spec resolution & parsing ----------------------- */

fn resolve_spec_to_bool(expr: &Expr) -> Result<bool, syn::Error> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Bool(s), ..
        }) => Ok(s.value()),
        _ => Err(syn::Error::new_spanned(
            expr,
            "spec must be a string literal or include_str!(\"...\")",
        )),
    }
}

fn resolve_spec_to_string(expr: &Expr) -> Result<String, syn::Error> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Str(s), ..
        }) => Ok(s.value()),
        Expr::Macro(ExprMacro {
            mac: Macro { path, tokens, .. },
            ..
        }) => {
            // Handle include_str!("path")
            if path.is_ident("include_str") {
                // Expect: ("...") as tokens
                let lit: Lit = syn::parse2(tokens.clone())?;
                if let Lit::Str(s) = lit {
                    let rel = s.value();
                    // Resolve against caller's manifest dir
                    let manifest_dir =
                        std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
                    let path = std::path::Path::new(&manifest_dir).join(rel);
                    let content = std::fs::read_to_string(&path).map_err(|e| {
                        syn::Error::new_spanned(
                            expr,
                            format!(
                                "include_str! path could not be read: {} ({e})",
                                path.display()
                            ),
                        )
                    })?;
                    Ok(content)
                } else {
                    Err(syn::Error::new_spanned(
                        tokens,
                        "include_str! expects a string literal path",
                    ))
                }
            } else {
                Err(syn::Error::new_spanned(
                    expr,
                    "spec must be a string literal or include_str!(\"...\")",
                ))
            }
        }
        _ => Err(syn::Error::new_spanned(
            expr,
            "spec must be a string literal or include_str!(\"...\")",
        )),
    }
}

fn parse_openapi(spec: &str) -> Result<OpenAPI, String> {
    let trimmed = spec.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        serde_json::from_str::<OpenAPI>(spec).map_err(|e| e.to_string())
    } else {
        serde_yaml::from_str::<OpenAPI>(spec).map_err(|e| e.to_string())
    }
}

/* ------------------------------ Codegen ---------------------------------- */

fn build_from_openapi(openapi: &OpenAPI, public: bool) -> TS {
    let plugin_name = "CouchbaseLitePlugin";
    let plugin_env_prefix = plugin_name.to_uppercase();

    let base_url = openapi
        .servers
        .first()
        .map(|s| s.url.clone())
        .unwrap_or_else(|| "http://localhost".to_string());

    let mut structs: Vec<TS> = vec![];
    let mut impls: Vec<TS> = vec![];
    let mut ctor: Vec<TS> = vec![];

    for (path, item) in &openapi.paths.paths {
        if let ReferenceOr::Item(path_item) = item {
            for (method, op) in get_operations(path_item) {
                let exclude = if let Some(ext) = op.extensions.get("x-cli-exclude") {
                    ext.as_bool().expect("could not parse x-cli-exclude")
                } else {
                    false
                };
                if (!exclude) {
                    gen_command(path, method, op, &mut structs, &mut impls, &mut ctor);
                }
            }
        }
    }

    let context_literal = if (public) {
        quote! { let syncs = context.get_registered_public_syncs(); }
    } else {
        quote! { let syncs = context.get_registered_admin_syncs(); }
    };

    let env_timeout = format!("{}_TIMEOUT", plugin_env_prefix);
    let env_verbose = format!("{}_VERBOSE", plugin_env_prefix);

    let base_url_lit = Literal::string(&base_url);
    let env_timeout_lit = Literal::string(&env_timeout);
    let env_verbose_lit = Literal::string(&env_verbose);

    let helpers = generate_helper_functions_ts();

    quote! {
        use crate::CouchbaseLitePlugin;
        use valico::json_schema::Scope;

        // === Generated Nushell Plugin (from OpenAPI) ===
        const DEFAULT_TIMEOUT_SECS: u64 = 30;
        const BASE_URL: &str = #base_url_lit;

        pub fn all_commands() -> Vec<Box<dyn nu_plugin::PluginCommand<Plugin = CouchbaseLitePlugin>>> {
            vec![ #( #ctor ),* ]
        }

        fn get_default_user_agent() -> String {
            format!("{}/{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
        }
        fn get_timeout() -> std::time::Duration {
            let secs = std::env::var(#env_timeout_lit).ok().and_then(|s| s.parse().ok()).unwrap_or(DEFAULT_TIMEOUT_SECS);
            std::time::Duration::from_secs(secs)
        }
        fn is_verbose() -> bool {
            std::env::var(#env_verbose_lit).map(|v| v == "1").unwrap_or(false)
        }

        fn build_sync_info(
            plugin: &CouchbaseLitePlugin,
            call: &nu_plugin::EvaluatedCall
        ) -> Result<(String, String, String), nu_protocol::LabeledError> {
            let active_sync = plugin.get_context().get_active_sync();
            let (url, username, password) = if let Some(sync_name) = call.get_flag::<String>("sync")? {
                let context = plugin.get_context();
                #context_literal
                let sync_info = syncs.get(&sync_name).ok_or_else(|| {
                    nu_protocol::LabeledError::new(format!("Sync '{}' not found", sync_name))
                })?;
                let endpoint = sync_info.endpoint.clone();
                let (user, pass) = sync_info.credentials().ok_or_else(|| {
                    nu_protocol::LabeledError::new(format!("Sync '{}' missing credentials", sync_name))
                })?;
                (endpoint, user.to_string(), pass.to_string())
            } else if let Some(url) = call.get_flag::<String>("endpoint")? {
                let username = call.get_flag::<String>("username")?.ok_or_else(|| {
                    nu_protocol::LabeledError::new("Username is required when using direct connection")
                })?;
                let password = call.get_flag::<String>("password")?.ok_or_else(|| {
                    nu_protocol::LabeledError::new("Password is required when using direct connection")
                })?;
                (url, username, password)
            } else if let Some(sync_name) = active_sync {
                // Use registered sync
                let context = plugin.get_context();
                #context_literal
                let sync_info = syncs.get(&sync_name).ok_or_else(|| {
                    nu_protocol::LabeledError::new(format!("Sync '{}' not found", sync_name))
                })?;

                let endpoint = sync_info.endpoint.clone();
                let (user, pass) = sync_info.credentials().ok_or_else(|| {
                    nu_protocol::LabeledError::new(format!("Sync '{}' missing credentials", sync_name))
                })?;
                (endpoint, user.to_string(), pass.to_string())
            } else {
                return Err(nu_protocol::LabeledError::new("No sync found, you should either pass a sync name, an endpoint/username/password triplet or have an active sync in context."))
            };
            Ok((url, username, password))
        }

        fn create_client() -> Result<reqwest::blocking::Client, nu_protocol::LabeledError> {
            reqwest::blocking::Client::builder()
                .timeout(get_timeout())
                .build()
                .map_err(|e| nu_protocol::LabeledError::new(format!("Failed to create HTTP client: {}", e)))
        }

        fn apply_auth(
            mut request: reqwest::blocking::RequestBuilder,
            username: String,
            password: String
        ) -> reqwest::blocking::RequestBuilder {
            use base64::{Engine as _, engine::general_purpose};
            let encoded = general_purpose::STANDARD.encode(format!("{}:{}", username, password));
            request = request.header("Authorization", format!("Basic {}", encoded));
            // Examples:
            // request = request.header("X-API-Key", _api_key);
            // request = request.query(&[("api_key", _api_key)]);
            request
        }

        fn parse_response(
            body: String,
            content_type: Option<&str>,
            span: nu_protocol::Span
        ) -> Result<nu_protocol::Value, nu_protocol::LabeledError> {
            let ct = content_type.unwrap_or("");
            if ct.contains("json") || body.trim_start().starts_with('{') || body.trim_start().starts_with('[') {
                match serde_json::from_str::<serde_json::Value>(&body) {
                    Ok(json) => Ok(json_to_nu_value(&json, span)),
                    Err(_) => Ok(nu_protocol::Value::string(body, span)),
                }
            } else if ct.contains("xml") {
                Ok(nu_protocol::Value::string(body, span))
            } else {
                Ok(nu_protocol::Value::string(body, span))
            }
        }

        fn format_error(status: reqwest::StatusCode, body: &str) -> String {
            let error_msg = match status.as_u16() {
                400 => "Bad Request",
                401 => "Unauthorized - check your API key",
                403 => "Forbidden - insufficient permissions",
                404 => "Not Found",
                429 => "Rate Limited - too many requests",
                500 => "Internal Server Error",
                502 => "Bad Gateway",
                503 => "Service Unavailable",
                _ => "Request Failed",
            };
            if body.is_empty() {
                format!("{} (status {})", error_msg, status)
            } else {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
                    if let Some(msg) = json.get("error").and_then(|e| e.as_str()) {
                        return format!("{} (status {}): {}", error_msg, status, msg);
                    }
                    if let Some(msg) = json.get("message").and_then(|m| m.as_str()) {
                        return format!("{} (status {}): {}", error_msg, status, msg);
                    }
                }
                format!("{} (status {}): {}", error_msg, status, body)
            }
        }

        #helpers

        // === Commands ===
        #( #structs )*
        #( #impls )*
    }
}

fn gen_command(
    path: &str,
    method: &str,
    op: &Operation,
    structs: &mut Vec<TS>,
    impls: &mut Vec<TS>,
    ctor: &mut Vec<TS>,
) {
    // Struct name
    let struct_name = if let Some(id) = &op.operation_id {
        format!("{}Command", to_pascal_case(id))
    } else {
        let clean = path.replace('/', "_").replace('{', "").replace('}', "");
        format!("{}{}Command", method.to_uppercase(), to_pascal_case(&clean))
    };
    let cmd_ident = format_ident!("{}", struct_name);

    // Command display name
    let cmd_name = if let Some(ext) = op.extensions.get("x-cli-name") {
        ext.as_str()
            .expect("could not parse x-cli-name")
            .to_string()
    } else if let Some(id) = &op.operation_id {
        to_kebab_case(id)
    } else {
        let clean = path
            .replace('/', " ")
            .replace('{', "")
            .replace('}', "")
            .trim()
            .to_string();
        format!("{} {}", method.to_lowercase(), clean.to_lowercase())
    };

    let desc = op
        .summary
        .as_deref()
        .or(op.description.as_deref())
        .unwrap_or("No description")
        .to_string();
    let desc_lit = Literal::string(&desc);
    let name_lit = Literal::string(&cmd_name);

    // Build signature parts (params + body + sync flags)
    let sig_parts = build_signature_parts(op);

    // Extractions, url expr, query/headers/body application
    let extract = gen_extractions(op);
    let url_expr = gen_url_expr(path, op);
    let query_apply = gen_query_params(op);
    let header_apply = gen_header_params(op);
    let schema_json = request_body_schema_json(op);
    let schema_lit = schema_json.as_ref().map(|s| Literal::string(s));
    let body_apply = gen_body_apply(op, method, schema_lit);

    let req_method_ident = format_ident!("{}", method);

    // STRUCT
    structs.push(quote! { pub struct #cmd_ident; });

    // IMPL
    impls.push(quote! {
        impl nu_plugin::PluginCommand for #cmd_ident
        {
            type Plugin = CouchbaseLitePlugin;

            fn name(&self) -> &str { #name_lit }
            fn description(&self) -> &str { #desc_lit }

            fn signature(&self) -> nu_protocol::Signature {
                let mut sig = nu_protocol::Signature::build(#name_lit)
                    .description(#desc_lit)
                    .category(nu_protocol::Category::Network)
                    .input_output_type(nu_protocol::Type::Any, nu_protocol::Type::Any);
                #( sig = sig #sig_parts; )*
                sig
            }

            fn run(
                &self,
                plugin: &Self::Plugin,
                _engine: &nu_plugin::EngineInterface,
                call: &nu_plugin::EvaluatedCall,
                _input: nu_protocol::PipelineData,
            ) -> Result<nu_protocol::PipelineData, nu_protocol::LabeledError> {
                #extract

                let (endpoint, username, password) = build_sync_info(plugin, call)?;
                let url = { #url_expr };

                let clientz = create_client()?;
                let mut request = clientz.#req_method_ident(&url);

                #query_apply
                #header_apply
                request = apply_auth(request, username, password);
                #body_apply

                if is_verbose() { eprintln!("Sending request to: {}", url); }

                let response = request.send()
                    .map_err(|e| nu_protocol::LabeledError::new(format!("Request failed: {}", report(&e))))?;
                let status = response.status();
                let headers = response.headers();
                let content_type = headers.get("content-type")
                    .and_then(|v| v.to_str().ok()).map(|s| s.to_string());

                if is_verbose() {
                    eprintln!("Response status: {}", status);
                    if let Some(ref ct) = content_type { eprintln!("Content-Type: {}", ct); }
                }

                let body = response.text()
                    .map_err(|e| nu_protocol::LabeledError::new(format!("Failed to read response: {}", e)))?;

                if !status.is_success() {
                    return Err(nu_protocol::LabeledError::new(format_error(status, body.as_str())));
                }

                if is_verbose() && !body.is_empty() {
                    eprintln!("Response body (truncated): {}",
                        if body.len() > 500 { format!("{}...", &body[..500]) } else { body.clone() }
                    );
                }

                let value = parse_response(body, content_type.as_deref(), call.head)?;
                Ok(nu_protocol::PipelineData::Value(value, None))
            }
        }
    });

    // ctor entry
    ctor.push(quote! { Box::new(#cmd_ident) });
}

fn build_signature_parts(op: &Operation) -> Vec<TS> {
    let mut v: Vec<TS> = vec![];

    // parameters
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            let data = p.parameter_data_ref();
            let nm_lit = Literal::string(&data.name);
            let desc_lit = Literal::string(data.description.as_deref().unwrap_or(""));
            let short = if let Some(s) = data.extensions.get("x-cli-short") {
                let c = s.as_str().unwrap_or_default().chars().next().unwrap_or('x');
                quote! { Some(#c) }
            } else {
                quote! { None }
            };

            if data.required {
                v.push(quote! { .required(#nm_lit, nu_protocol::SyntaxShape::String, #desc_lit) });
            } else {
                v.push(
                    quote! { .named(#nm_lit, nu_protocol::SyntaxShape::String, #desc_lit, #short) },
                );
            }
        }
    }

    // request body?
    if let Some((req, desc)) = request_body_req_and_desc(op) {
        let desc_lit = Literal::string(&desc);
        if req {
            v.push(quote! { .required("body", nu_protocol::SyntaxShape::String, #desc_lit) });
        } else {
            v.push(quote! { .named("body", nu_protocol::SyntaxShape::String, #desc_lit, None) });
        }
    }

    // sync/endpoint/user/pass
    v.push(quote! { .named("sync", nu_protocol::SyntaxShape::String, "Registered sync name", Some('s')) });
    v.push(quote! { .named("endpoint", nu_protocol::SyntaxShape::String, "App Services URL", Some('e')) });
    v.push(quote! { .named("username", nu_protocol::SyntaxShape::String, "Username", Some('u')) });
    v.push(quote! { .named("password", nu_protocol::SyntaxShape::String, "Password", Some('p')) });

    v
}

/* --------------------------- Generation pieces ---------------------------- */

fn gen_extractions(op: &Operation) -> TS {
    let mut idx = 0usize;
    let mut out: Vec<TS> = vec![];

    // required path (positional)
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            if let Parameter::Path { .. } = p {
                let data = p.parameter_data_ref();
                if data.required {
                    let var = safe_ident_from_param(&data.name);
                    let nm_lit = Literal::string(&data.name);
                    let i = syn::Index::from(idx);
                    out.push(quote! {
                        let #var = call.req::<String>(#i)
                            .map_err(|e| nu_protocol::LabeledError::new(
                                format!("Missing required parameter '{}': {}", #nm_lit, e)
                            ))?;
                    });
                    idx += 1;
                }
            }
        }
    }

    // required non-path (positional)
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            if !matches!(p, Parameter::Path { .. }) {
                let data = p.parameter_data_ref();
                if data.required {
                    let var = safe_ident_from_param(&data.name);
                    let nm_lit = Literal::string(&data.name);
                    let i = syn::Index::from(idx);
                    out.push(quote! {
                        let #var = call.req::<String>(#i)
                            .map_err(|e| nu_protocol::LabeledError::new(
                                format!("Missing required parameter '{}': {}", #nm_lit, e)
                            ))?;
                    });
                    idx += 1;
                }
            }
        }
    }

    // body
    if let Some(req) = request_body_required(op) {
        if req {
            let i = syn::Index::from(idx);
            out.push(quote! {
                let body = if let Ok(body_arg) = call.req::<String>(#i) {
                    body_arg
                } else {
                    let input_value = _input.into_value(call.head)?;
                    nu_value_to_string(&input_value, call.head)?
                };
            });
        } else {
            out.push(quote! {
                let body = if let Some(body_flag) = call.get_flag::<String>("body")? {
                    body_flag
                } else {
                    match _input.into_value(call.head) {
                        Ok(input_value) if !matches!(input_value, nu_protocol::Value::Nothing { .. }) => {
                            nu_value_to_string(&input_value, call.head)?
                        }
                        _ => String::new()
                    }
                };
            });
        }
    }

    // optional flags
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            let data = p.parameter_data_ref();
            if !data.required {
                let var = safe_ident_from_param(&data.name);
                let nm_lit = Literal::string(&data.name);
                out.push(quote! {
                    let #var = call.get_flag::<String>(#nm_lit)
                        .map_err(|e| nu_protocol::LabeledError::new(
                            format!("Invalid parameter '{}': {}", #nm_lit, e)
                        ))?;
                });
            }
        }
    }

    quote! { #( #out )* }
}

fn gen_url_expr(path: &str, op: &Operation) -> TS {
    // collect path params
    let mut path_params: Vec<String> = vec![];
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            if let Parameter::Path { .. } = p {
                path_params.push(p.parameter_data_ref().name.clone());
            }
        }
    }

    if path_params.is_empty() {
        let path_lit = Literal::string(path);
        return quote! { format!("{}{}", endpoint, #path_lit) };
    }

    // Replace {param} with {} and format with safe idents
    let mut template = format!("{{}}{}", path);
    for p in &path_params {
        template = template.replace(&format!("{{{}}}", p), "{}");
    }
    let tmpl_lit = Literal::string(&template);
    let args: Vec<Ident> = path_params
        .iter()
        .map(|n| safe_ident_from_param(n))
        .collect();

    quote! { format!(#tmpl_lit, endpoint, #( #args ),* ) }
}

fn gen_query_params(op: &Operation) -> TS {
    let mut lines: Vec<TS> = vec![];
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            if let Parameter::Query { .. } = p {
                let data = p.parameter_data_ref();
                let var = safe_ident_from_param(&data.name);
                let nm_lit = Literal::string(&data.name);
                if data.required {
                    lines.push(quote! { request = request.query(&[(#nm_lit, &#var)]); });
                } else {
                    lines.push(quote! {
                        if let Some(ref val) = #var {
                            request = request.query(&[(#nm_lit, val)]);
                        }
                    });
                }
            }
        }
    }
    quote! { #( #lines )* }
}

fn gen_header_params(op: &Operation) -> TS {
    let mut lines: Vec<TS> =
        vec![quote! { request = request.header("User-Agent", get_default_user_agent()); }];
    for p in &op.parameters {
        if let ReferenceOr::Item(p) = p {
            if let Parameter::Header { .. } = p {
                let data = p.parameter_data_ref();
                let var = safe_ident_from_param(&data.name);
                let nm_lit = Literal::string(&data.name);
                if data.required {
                    lines.push(quote! { request = request.header(#nm_lit, &#var); });
                } else {
                    lines.push(quote! {
                        if let Some(ref val) = #var {
                            request = request.header(#nm_lit, val);
                        }
                    });
                }
            }
        }
    }
    quote! { #( #lines )* }
}

fn gen_body_apply(op: &Operation, method: &str, schema_lit: Option<Literal>) -> TS {
    let has_schema = schema_lit.is_some();
    let (required, ct) = request_body_req_and_ct(op);
    let json_validation_block = if has_schema {
        let lit = schema_lit.unwrap();
        quote! {
            if should_validate_schema() {
                let schema_str = #lit;
                let schema: serde_json::Value = serde_json::from_str(schema_str)
                    .map_err(|e| nu_protocol::LabeledError::new(format!("Schema compilation error: {}", e)))?;
                let mut scope = valico::json_schema::Scope::new();
                let validator = scope.compile_and_return(schema, false)
                    .map_err(|e| nu_protocol::LabeledError::new(format!("Schema compilation error: {:?}", e)))?;
                let result = validator.validate(&json_body);
                if !result.is_valid() {
                    let errors: Vec<String> = result.errors.iter().map(|e| format!("{:?}", e)).collect();
                    return Err(nu_protocol::LabeledError::new(format!("JSON schema validation failed: {}", errors.join("; "))));
                }
            }
        }
    } else {
        quote! {}
    };
    match (required, ct.as_deref()) {
        (Some(true), Some("application/json")) => quote! {
            let json_body: serde_json::Value = serde_json::from_str(&body)
                .map_err(|e| nu_protocol::LabeledError::new(format!("Invalid JSON body: {}", e)))?;
            #json_validation_block
            if is_verbose() {
                eprintln!("Request body: {}", serde_json::to_string_pretty(&json_body).unwrap_or_default());
            }
            request = request.json(&json_body);
        },
        (Some(false), Some("application/json")) | (None, Some("application/json")) => quote! {
            if !body.is_empty() {
                let json_body: serde_json::Value = serde_json::from_str(&body)
                    .map_err(|e| nu_protocol::LabeledError::new(format!("Invalid JSON body: {}", e)))?;
                #json_validation_block
                if is_verbose() {
                    eprintln!("Request body: {}", serde_json::to_string_pretty(&json_body).unwrap_or_default());
                }
                request = request.json(&json_body);
            }
        },
        (Some(true), Some("application/x-www-form-urlencoded")) => quote! {
            if is_verbose() { eprintln!("Request body (form): {}", body); }
            request = request.header("Content-Type", "application/x-www-form-urlencoded").body(body);
        },
        (Some(false), Some("application/x-www-form-urlencoded"))
        | (None, Some("application/x-www-form-urlencoded")) => quote! {
            if !body.is_empty() {
                if is_verbose() { eprintln!("Request body (form): {}", body); }
                request = request.header("Content-Type", "application/x-www-form-urlencoded").body(body);
            }
        },
        (Some(true), Some(other)) => quote! {
            if is_verbose() { eprintln!("Request body: {}", body); }
            request = request.header("Content-Type", #other).body(body);
        },
        (Some(false), Some(other)) | (None, Some(other)) => quote! {
            if !body.is_empty() {
                if is_verbose() { eprintln!("Request body: {}", body); }
                request = request.header("Content-Type", #other).body(body);
            }
        },
        _ => {
            let m = method.to_uppercase();
            if matches!(m.as_str(), "POST" | "PUT" | "PATCH") {
                quote! {}
            } else {
                quote! {}
            }
        }
    }
}

/* ------------------------------- Helpers --------------------------------- */

fn get_operations(path_item: &PathItem) -> Vec<(&'static str, &Operation)> {
    let mut v = Vec::new();
    if let Some(op) = &path_item.get {
        v.push(("get", op));
    }
    if let Some(op) = &path_item.post {
        v.push(("post", op));
    }
    if let Some(op) = &path_item.put {
        v.push(("put", op));
    }
    if let Some(op) = &path_item.delete {
        v.push(("delete", op));
    }
    if let Some(op) = &path_item.patch {
        v.push(("patch", op));
    }
    v
}

fn to_pascal_case(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
                }
            }
        })
        .collect()
}

fn to_kebab_case(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c.to_ascii_lowercase() as char
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn safe_ident_from_param(name: &str) -> Ident {
    // map to snake-case-ish, replacing non-alnum with '_'
    let mut s = String::with_capacity(name.len() + 6);
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
        } else {
            s.push('_');
        }
    }
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    s = s.trim_matches('_').to_string();
    if s.is_empty() || s.chars().next().unwrap().is_ascii_digit() {
        s = format!("param_{}", s);
    }
    const RESERVED: &[&str] = &[
        "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
        "use", "where", "while", "async", "await", "dyn", "try", "abstract", "become", "box", "do",
        "final", "macro", "override", "priv", "typeof", "unsized", "virtual", "yield",
    ];
    if RESERVED.contains(&s.as_str()) {
        s.push('_');
    }
    Ident::new(&s, Span::call_site())
}

fn request_body_required(op: &Operation) -> Option<bool> {
    op.request_body.as_ref().and_then(|rb| match rb {
        ReferenceOr::Item(b) => Some(b.required),
        _ => None,
    })
}

fn request_body_req_and_desc(op: &Operation) -> Option<(bool, String)> {
    op.request_body.as_ref().and_then(|rb| match rb {
        ReferenceOr::Item(b) => {
            let required = b.required;
            let desc = b
                .description
                .clone()
                .unwrap_or_else(|| "Request body".into());
            Some((required, desc))
        }
        _ => None,
    })
}

fn request_body_req_and_ct(op: &Operation) -> (Option<bool>, Option<String>) {
    if let Some(ReferenceOr::Item(b)) = op.request_body.as_ref() {
        let required = b.required;
        let ct = if b.content.contains_key("application/json") {
            "application/json".to_string()
        } else if b.content.contains_key("application/x-www-form-urlencoded") {
            "application/x-www-form-urlencoded".to_string()
        } else {
            b.content
                .keys()
                .next()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "application/json".into())
        };
        (Some(required), Some(ct))
    } else {
        (None, None)
    }
}

fn request_body_schema_json(op: &Operation) -> Option<String> {
    if let Some(ReferenceOr::Item(b)) = op.request_body.as_ref() {
        if let Some(media) = b.content.get("application/json") {
            media.schema.as_ref().and_then(|s| {
                if let ReferenceOr::Item(schema) = s {
                    serde_json::to_string(schema).ok()
                } else {
                    None
                }
            })
        } else {
            None
        }
    } else {
        None
    }
}

fn generate_helper_functions_ts() -> TS {
    quote! {

        fn report(mut err: &(dyn std::error::Error + 'static)) -> String {
            let mut s = format!("{}", err);
            while let Some(src) = err.source() {
                s.push_str(&format!("\n\nCaused by: {}", src));
                err = src;
            }
            s
        }


        // JSON -> Nushell values
        fn json_to_nu_value(json: &serde_json::Value, span: nu_protocol::Span) -> nu_protocol::Value {
            match json {
                serde_json::Value::Null => nu_protocol::Value::nothing(span),
                serde_json::Value::Bool(b) => nu_protocol::Value::bool(*b, span),
                serde_json::Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        nu_protocol::Value::int(i, span)
                    } else if let Some(f) = n.as_f64() {
                        nu_protocol::Value::float(f, span)
                    } else {
                        nu_protocol::Value::nothing(span)
                    }
                }
                serde_json::Value::String(s) => nu_protocol::Value::string(s.clone(), span),
                serde_json::Value::Array(arr) => {
                    nu_protocol::Value::list(arr.iter().map(|v| json_to_nu_value(v, span)).collect(), span)
                }
                serde_json::Value::Object(obj) => {
                    nu_protocol::Value::record(
                        obj.iter().map(|(k, v)| (k.clone(), json_to_nu_value(v, span))).collect(),
                        span
                    )
                }
            }
        }

        // Nushell Value -> JSON string (for piping bodies)
        fn nu_value_to_string(value: &nu_protocol::Value, _span: nu_protocol::Span) -> Result<String, nu_protocol::LabeledError> {
            match value {
                nu_protocol::Value::String { val, .. } => Ok(val.clone()),
                nu_protocol::Value::Record { val, .. } => {
                    let mut map = serde_json::Map::new();
                    for (k, v) in val.iter() {
                        let json_val = nu_value_to_json(v)?;
                        map.insert(k.clone(), json_val);
                    }
                    serde_json::to_string(&serde_json::Value::Object(map))
                        .map_err(|e| nu_protocol::LabeledError::new(format!("Failed to serialize record: {}", e)))
                }
                nu_protocol::Value::List { vals, .. } => {
                    let json_vals: Result<Vec<_>, _> = vals.iter().map(nu_value_to_json).collect();
                    serde_json::to_string(&serde_json::Value::Array(json_vals?))
                        .map_err(|e| nu_protocol::LabeledError::new(format!("Failed to serialize list: {}", e)))
                }
                _ => {
                    let json = nu_value_to_json(value)?;
                    serde_json::to_string(&json)
                        .map_err(|e| nu_protocol::LabeledError::new(format!("Failed to serialize value: {}", e)))
                }
            }
        }

        fn should_validate_schema() -> bool {
            std::env::var("NU_PLUGIN_CBLITE_SKIP_SCHEMA_VALIDATION").map_or(true, |v| v != "1" && v.to_lowercase() != "true")
        }

        fn nu_value_to_json(value: &nu_protocol::Value) -> Result<serde_json::Value, nu_protocol::LabeledError> {
            Ok(match value {
                nu_protocol::Value::Nothing { .. } => serde_json::Value::Null,
                nu_protocol::Value::Bool { val, .. } => serde_json::Value::Bool(*val),
                nu_protocol::Value::Int { val, .. } => serde_json::Value::Number((*val).into()),
                nu_protocol::Value::Float { val, .. } => {
                    serde_json::Number::from_f64(*val).ok_or_else(|| nu_protocol::LabeledError::new("Invalid float value"))?.into()
                }
                nu_protocol::Value::String { val, .. } => serde_json::Value::String(val.clone()),
                nu_protocol::Value::List { vals, .. } => {
                    let json_vals: Result<Vec<_>, _> = vals.iter().map(nu_value_to_json).collect();
                    serde_json::Value::Array(json_vals?)
                }
                nu_protocol::Value::Record { val, .. } => {
                    let mut map = serde_json::Map::new();
                    for (k, v) in val.iter() {
                        map.insert(k.clone(), nu_value_to_json(v)?);
                    }
                    serde_json::Value::Object(map)
                }
                _ => serde_json::Value::String(value.to_expanded_string("", &nu_protocol::Config::default())),
            })
        }
    }
}
