use openapi_plugin_macro::openapi_nu;

openapi_nu!(
    public = false,
    spec = include_str!("data/openapi/sg-metrics-openapi-updated.json")
);
