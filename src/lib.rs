mod compiler;
mod machine;
mod runtime;
pub use runtime::Extension;

use std::path::Path;

pub fn compile(path: &Path, source: &str) -> Option<Extension> {
    compiler::compile(path, source)
}
