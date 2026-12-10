//! OpenIDEA host adapter for the platform-independent MyBatis core.
mod navigation;
mod tools;

use openidea_plugin::{Error, Invocation, Plugin, register_plugin};

#[derive(Default)]
struct MyBatisPlugin {
    tools: tools::ToolState,
    file_icons: navigation::FileIconState,
}

impl Plugin for MyBatisPlugin {
    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        self.tools.run(id, ctx, arg)
    }
}

register_plugin!(MyBatisPlugin, indexing, views);
