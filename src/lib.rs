mod compiler;
mod machine;
mod runtime;
mod settings;
pub use runtime::Extension;
pub use settings::Session;

use std::path::Path;

pub fn compile(path: &Path, source: &str) -> Option<Extension> {
    compiler::compile(path, source)
}
