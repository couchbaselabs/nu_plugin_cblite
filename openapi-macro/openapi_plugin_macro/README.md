# OpenAPI/Nushell Macro Generator

This macro generator takes Couchbase Mobile OpenAPI defintions and output Nushell Plugins ready to be registered.

## Example

```rust
openapi_nu!(public=false, spec=include_str!("data/openapi/appservices-metrics-openapi-updated.json"));
```

Public refers to cbm public or admin/metrics sync registration.