//! Native lowering is all-or-nothing. Other ES modules stay in the host engine.
use crate::runtime::Module;
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::{Parser, ParserReturn};
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::SourceType;
use serde_json::json;
use std::path::Path;

mod handler;
mod optimize;
mod tools;
use handler::Handler;

pub(crate) const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;

pub enum Artifact {
    Native(crate::Extension),
    Optimized { code: String, standalone: bool },
}

fn parse<'a>(
    arena: &'a Allocator,
    path: &Path,
    source: &'a str,
) -> Option<(ParserReturn<'a>, Scoping)> {
    let kind = match path.extension()?.to_str()? {
        "js" | "mjs" => SourceType::mjs(),
        "ts" | "mts" => SourceType::ts(),
        _ => return None,
    };
    let parsed = Parser::new(arena, source, kind).parse();
    let record = &parsed.module_record;
    if parsed.fatal_error
        || !parsed.diagnostics.is_empty()
        || !record
            .local_export_entries
            .iter()
            .chain(&record.indirect_export_entries)
            .any(|entry| entry.export_name.default_export_span().is_some())
    {
        return None;
    }
    let checked = SemanticBuilder::new_compiler()
        .with_build_nodes(source.contains('@'))
        .with_enum_eval(true)
        .build(&parsed.program);
    if !checked.diagnostics.is_empty()
        || checked
            .semantic
            .nodes()
            .iter()
            .any(|node| node.kind().as_decorator().is_some())
    {
        return None;
    }
    let scoping = checked.semantic.into_scoping();
    Some((parsed, scoping))
}

/// Prefer native code, including when optimization removes the last unsupported statement.
pub fn build(path: &Path, source: &str) -> Option<Artifact> {
    build_for_host(path, source, true)
}

pub(crate) fn build_for_host(path: &Path, source: &str, modules: bool) -> Option<Artifact> {
    if source.len() > MAX_SOURCE_BYTES || !source.contains("export") {
        return None;
    }
    let arena = Allocator::default();
    let (parsed, scoping) = parse(&arena, path, source)?;
    let program = parsed.program;
    if source.len() <= 64 * 1024
        && let Some(extension) = lower(&program)
    {
        return Some(Artifact::Native(extension));
    }
    // Don't optimize dependency graphs that pi will import unchanged.
    if !modules
        && parsed
            .module_record
            .requested_modules
            .values()
            .flatten()
            .any(|request| !request.is_type)
    {
        return None;
    }
    let code = optimize::module(&arena, path, program, scoping)?;
    let validation = Allocator::default();
    let (parsed, scoping) = parse(&validation, Path::new("output.mjs"), &code)?;
    if code.len() <= 64 * 1024
        && let Some(extension) = lower(&parsed.program)
    {
        return Some(Artifact::Native(extension));
    }
    if let Some(factory) = optimize::standalone(&parsed, &scoping) {
        return Some(Artifact::Optimized {
            code: factory,
            standalone: true,
        });
    }
    modules.then_some(Artifact::Optimized {
        code,
        standalone: false,
    })
}

/// Native-only compatibility check without optimization.
pub fn compile(path: &Path, source: &str) -> Option<crate::Extension> {
    if source.len() > 64 * 1024 {
        return None;
    }
    let arena = Allocator::default();
    let (parsed, _) = parse(&arena, path, source)?;
    lower(&parsed.program)
}

fn lower(program: &Program<'_>) -> Option<crate::Extension> {
    let mut module = Module::default();
    let mut found = false;
    let mut tools = tools::Tools::default();
    for statement in &program.body {
        match statement {
            Statement::ImportDeclaration(import) if !found => tools.import(import)?,
            Statement::VariableDeclaration(decl) if !found => tools.declare(decl)?,
            Statement::TSInterfaceDeclaration(_) | Statement::TSTypeAliasDeclaration(_) => {}
            Statement::ExportDefaultDeclaration(export) if !found => {
                found = true;
                match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function)
                        if !function.generator =>
                    {
                        factory(
                            &mut module,
                            &mut tools,
                            &function.params,
                            function.body.as_ref()?,
                        )?;
                    }
                    ExportDefaultDeclarationKind::ArrowFunctionExpression(arrow) => {
                        let ArrowFunctionBody::FunctionBody(body) = &arrow.body else {
                            return None;
                        };
                        factory(&mut module, &mut tools, &arrow.params, body)?;
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    if !found || !tools.done() {
        return None;
    }
    module.finish()
}

fn names<'a>(params: &'a FormalParameters<'a>) -> Option<Vec<&'a str>> {
    if params.rest.is_some() {
        return None;
    }
    params
        .items
        .iter()
        .map(|param| {
            if !param.decorators.is_empty() || param.initializer.is_some() {
                return None;
            }
            let BindingPattern::BindingIdentifier(id) = &param.pattern else {
                return None;
            };
            (id.name != "undefined").then_some(id.name.as_str())
        })
        .collect()
}

fn string<'a>(expr: &'a Expression<'a>) -> Option<&'a str> {
    match expr {
        Expression::StringLiteral(s) if !s.lone_surrogates => Some(s.value.as_str()),
        Expression::TemplateLiteral(template) if template.expressions.is_empty() => {
            let part = template.quasis.first()?;
            (!part.lone_surrogates).then_some(part.value.cooked?.as_str())
        }
        _ => None,
    }
}

fn property<'a>(item: &'a ObjectPropertyKind<'a>) -> Option<(String, &'a Expression<'a>)> {
    let ObjectPropertyKind::ObjectProperty(prop) = item else {
        return None;
    };
    if prop.computed || prop.kind != PropertyKind::Init {
        return None;
    }
    let name = match &prop.key {
        PropertyKey::StaticIdentifier(id) => id.name.to_string(),
        PropertyKey::StringLiteral(s) if !s.lone_surrogates => s.value.to_string(),
        _ => return None,
    };
    (name != "__proto__").then_some((name, &prop.value))
}

fn factory<'a>(
    module: &mut Module,
    tools: &mut tools::Tools<'a>,
    params: &FormalParameters<'a>,
    body: &'a FunctionBody<'a>,
) -> Option<()> {
    let [api] = *names(params)?.as_slice() else {
        return None;
    };
    for statement in &body.statements {
        let Statement::ExpressionStatement(expr) = statement else {
            return None;
        };
        let Expression::CallExpression(call) = &expr.expression else {
            return None;
        };
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        if !member.object.is_specific_id(api) {
            return None;
        }
        let (mut registration, callback) =
            match (member.property.name.as_str(), call.arguments.as_slice()) {
                ("on", [event, callback]) => {
                    let name = string(event.as_expression()?)?;
                    (
                        json!({"kind":"event","name":name}),
                        callback.as_expression()?,
                    )
                }
                ("registerCommand", [name, options]) => {
                    let name = string(name.as_expression()?)?;
                    let Expression::ObjectExpression(options) = options.as_expression()? else {
                        return None;
                    };
                    let mut description = None;
                    let mut handler = None;
                    for item in &options.properties {
                        let (key, value) = property(item)?;
                        match key.as_str() {
                            "description" if description.is_none() => {
                                description = Some(string(value)?)
                            }
                            "handler" if handler.is_none() => handler = Some(value),
                            _ => return None,
                        }
                    }
                    (
                        json!({"kind":"command","name":name,"description":description}),
                        handler?,
                    )
                }
                ("registerTool", [options]) => tools.resolve(api, options.as_expression()?)?,
                _ => return None,
            };
        let mut handler = Handler::new(&registration, module);
        let instructions = handler.compile(callback)?;
        let Handler { inputs, cases, .. } = handler;
        if inputs.len() == 1
            && let Some(keys) = cases
        {
            registration["cases"] = json!(keys);
        }
        registration["inputs"] = json!(inputs);
        module.bodies.push(instructions);
        module.registrations.push(registration);
    }
    Some(())
}
