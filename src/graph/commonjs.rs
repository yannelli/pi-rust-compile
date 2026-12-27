//! A loader may resolve a prebuilt CJS file before requiring it to clear require.cache.
//! Bun cannot follow the local require returned by createRequire(import.meta.url).
use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::*};
use oxc_parser::Parser;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::SourceType;
use serde_json::{Value, json};

fn initializer<'a>(
    expr: &Expression<'a>,
    semantic: &'a oxc_semantic::Semantic<'a>,
) -> Option<&'a Expression<'a>> {
    let Expression::Identifier(id) = expr else {
        return None;
    };
    let scope = semantic.scoping();
    let symbol = scope.get_reference(id.reference_id.get()?).symbol_id()?;
    if scope.symbol_is_mutated(symbol) {
        return None;
    }
    let node = semantic.nodes().get_node(scope.symbol_declaration(symbol));
    let AstKind::VariableDeclarator(decl) = node.kind() else {
        return None;
    };
    decl.init.as_ref()
}

fn same_binding(left: &Expression<'_>, right: &Expression<'_>, scope: &Scoping) -> Option<()> {
    let (Expression::Identifier(a), Expression::Identifier(b)) = (left, right) else {
        return None;
    };
    let a = scope.get_reference(a.reference_id.get()?).symbol_id()?;
    let b = scope.get_reference(b.reference_id.get()?).symbol_id()?;
    (a == b).then_some(())
}

fn sidecar<'a>(
    call: &CallExpression<'a>,
    semantic: &'a oxc_semantic::Semantic<'a>,
) -> Option<Value> {
    let Expression::CallExpression(create) = initializer(&call.callee, semantic)? else {
        return None;
    };
    let Expression::Identifier(id) = &create.callee else {
        return None;
    };
    let scope = semantic.scoping();
    let symbol = scope.get_reference(id.reference_id.get()?).symbol_id()?;
    let node = semantic.nodes().get_node(scope.symbol_declaration(symbol));
    let AstKind::ImportSpecifier(spec) = node.kind() else {
        return None;
    };
    let AstKind::ImportDeclaration(import) = semantic.nodes().parent_kind(node.id()) else {
        return None;
    };
    if !matches!(import.source.value.as_str(), "module" | "node:module")
        || spec.imported.name() != "createRequire"
    {
        return None;
    }
    let [Argument::StaticMemberExpression(url)] = create.arguments.as_slice() else {
        return None;
    };
    if url.property.name != "url" || !matches!(url.object, Expression::ImportMeta(_)) {
        return None;
    }
    let [arg] = call.arguments.as_slice() else {
        return None;
    };
    let arg = arg.as_expression()?;
    let request = match arg {
        Expression::StringLiteral(s) => s,
        _ => {
            let Expression::CallExpression(resolve) = initializer(arg, semantic)? else {
                return None;
            };
            let Expression::StaticMemberExpression(member) = &resolve.callee else {
                return None;
            };
            if member.property.name != "resolve" {
                return None;
            }
            same_binding(&member.object, &call.callee, scope)?;
            let [Argument::StringLiteral(s)] = resolve.arguments.as_slice() else {
                return None;
            };
            s
        }
    };
    let path = request.value.as_str();
    (path.starts_with("./") && path.ends_with(".cjs") && !request.lone_surrogates)
        .then(|| json!({"start":request.span.start, "end":request.span.end, "path":path}))
}

pub(super) fn requests(source: &str) -> Vec<Value> {
    if !source.contains("createRequire") || !source.contains(".cjs") {
        return vec![];
    }
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, SourceType::ts()).parse();
    if !parsed.diagnostics.is_empty() {
        return vec![];
    }
    let semantic = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program)
        .semantic;
    semantic
        .nodes()
        .iter()
        .filter_map(|node| match node.kind() {
            AstKind::CallExpression(call) => sidecar(call, &semantic),
            _ => None,
        })
        .collect()
}
