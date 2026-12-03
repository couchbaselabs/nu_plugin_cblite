use openapi_plugin_macro::openapi_nu;

openapi_nu!(
    public = true,
    spec = include_str!("data/openapi/sg-openapi-updated.json")
);
