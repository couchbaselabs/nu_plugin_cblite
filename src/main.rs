use nu_plugin::{serve_plugin, MsgPackSerializer};
use nu_plugin_cbl::CouchbaseLitePlugin;

fn main() {
    env_logger::init();
    serve_plugin(&CouchbaseLitePlugin::new(), MsgPackSerializer {})
}