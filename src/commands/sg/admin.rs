use openapi_plugin_macro::openapi_nu;
use std::error::Error;
use thiserror;

openapi_nu!(
    public = false,
    spec = include_str!("data/openapi/sg-admin-openapi-updated.json")
);
