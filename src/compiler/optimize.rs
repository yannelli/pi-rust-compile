use oxc_allocator::Allocator;
use oxc_ast::ast::{ExportDefaultDeclarationKind, Program, Statement};
use oxc_codegen::{Codegen, CodegenOptions};
use oxc_minifier::{
    CompressOptions, CompressOptionsUnused, MangleOptions, MangleOptionsKeepNames, Minifier,
    MinifierOptions, TreeShakeOptions,
};
use oxc_parser::ParserReturn;
use oxc_semantic::Scoping;
use oxc_span::GetSpan;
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

/// Isolated functions need neither a module loader nor a separate loader thread.
pub(super) fn standalone(parsed: &ParserReturn<'_>, scoping: &Scoping) -> Option<String> {
    let program = &parsed.program;
    let record = &parsed.module_record;
    if !record.import_metas.is_empty()
        || !record.dynamic_imports.is_empty()
        // pi instruments await for async context propagation when it loads modules.
        || program.source_text.contains("await")
        || ["arguments", "eval"].iter().any(|name| scoping.root_unresolved_references().contains_key(*name))
    {
        return None;
    }
    // Only hoist declarations. Initializers, imports and other top-level work
    // must still execute in the original module environment.
    let mut body = String::new();
    let mut result = None;
    for statement in &program.body {
        match statement {
            Statement::FunctionDeclaration(helper) => {
                body.push_str(helper.span.source_text(program.source_text));
            }
            Statement::ExportDefaultDeclaration(export) => {
                let text = export.declaration.span().source_text(program.source_text);
                match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) if f.id.is_some() => {
                        body.push_str(text);
                        result = Some(f.id.as_ref()?.name.to_string());
                    }
                    ExportDefaultDeclarationKind::FunctionDeclaration(_)
                    | ExportDefaultDeclarationKind::ArrowFunctionExpression(_) => {
                        result = Some(format!("({{default:{text}}}).default"));
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some(format!("{body}return {};", result?))
}
