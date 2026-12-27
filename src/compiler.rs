//! Accept a module only if every runtime statement can be lowered.
use crate::runtime::Module;
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use serde_json::json;
use std::path::Path;

mod handler;
mod tools;
use handler::Handler;

pub(super) fn compile(path: &Path, source: &str) -> Option<crate::Extension> {
    if source.len() > 64 * 1024
        || !source.contains("export")
        || !(source.contains(".on(")
            || source.contains(".registerCommand(")
            || source.contains(".registerTool("))
    {
        return None;
    }
    let kind = match path.extension()?.to_str()? {
        "js" | "mjs" => SourceType::mjs(),
        "ts" | "mts" => SourceType::ts(),
        _ => return None,
    };
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, kind).parse();
    if parsed.fatal_error || !parsed.diagnostics.is_empty() {
        return None;
    }
    let mut module = Module::default();
    let mut found = false;
    let mut tools = tools::Tools::default();
    for statement in &parsed.program.body {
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
    if !found
        || !tools.done()
        || !SemanticBuilder::new_compiler()
            .build(&parsed.program)
            .diagnostics
            .is_empty()
    {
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
    let Expression::StringLiteral(s) = expr else {
        return None;
    };
    (!s.lone_surrogates).then_some(s.value.as_str())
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
        registration["inputs"] = json!(handler.inputs);
        module.bodies.push(instructions);
        module.registrations.push(registration);
    }
    Some(())
}
