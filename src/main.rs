use nu_plugin::{MsgPackSerializer, serve_plugin};
use nu_plugin_cbl::CouchbaseLitePlugin;

fn main() {
    env_logger::init();
    serve_plugin(&CouchbaseLitePlugin::new(), MsgPackSerializer {})
}
