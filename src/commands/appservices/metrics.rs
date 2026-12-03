use openapi_plugin_macro::openapi_nu;

openapi_nu!(
    public = false,
    spec = include_str!("data/openapi/appservices-metrics-openapi-updated.json")
);
