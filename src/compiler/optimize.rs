use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_minifier::{
    CompressOptions, CompressOptionsUnused, MangleOptions, MangleOptionsKeepNames, Minifier,
    MinifierOptions, TreeShakeOptions,
};
use oxc_semantic::Scoping;
use oxc_transformer::{TransformOptions, Transformer};
use std::path::Path;

pub(super) fn module<'a>(
    arena: &'a Allocator,
    path: &Path,
    mut program: Program<'a>,
    scoping: Scoping,
) -> Option<String> {
    // A custom module load would skip pi's injection of CommonJS globals.
    let globals = scoping.root_unresolved_references();
    if ["require", "module", "exports", "__filename", "__dirname"]
        .iter()
        .any(|name| globals.contains_key(*name))
    {
        return None;
    }
    if program.source_type.is_typescript() {
        let options = TransformOptions::default();
        let result =
            Transformer::new(arena, path, &options).build_with_scoping(scoping, &mut program);
        if !result.diagnostics.is_empty() {
            return None;
        }
    }

    let optimized = Minifier::new(MinifierOptions {
        compress: Some(CompressOptions {
            unused: CompressOptionsUnused::Remove,
            treeshake: TreeShakeOptions {
                annotations: false,
                invalid_import_side_effects: true,
                ..TreeShakeOptions::default()
            },
            ..CompressOptions::safest()
        }),
        mangle: Some(MangleOptions {
            keep_names: MangleOptionsKeepNames::all_true(),
            ..MangleOptions::default()
        }),
        mangle_properties: None,
    })
    .minify(arena, &mut program);
    let code = Codegen::new()
        .with_options(CodegenOptions::minify())
        .with_scoping(optimized.scoping)
        .with_private_member_mappings(optimized.class_private_mappings)
        .build(&program)
        .code;
    (code.len() <= super::MAX_SOURCE_BYTES).then_some(code)
}
