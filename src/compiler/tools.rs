//! Only the pi SDK's identity wrapper and required string schemas are folded.
use super::{property, string};
use oxc_ast::ast::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Tools<'a> {
    has_type: bool,
    has_define: bool,
    definition: Option<(&'a str, &'a Expression<'a>)>,
}

impl<'a> Tools<'a> {
    pub fn import(&mut self, import: &ImportDeclaration<'_>) -> Option<()> {
        if import.import_kind.is_type() {
            return Some(());
        }
        let specs = import.specifiers.as_ref()?;
        if specs.is_empty() || import.with_clause.is_some() || import.phase.is_some() {
            return None;
        }
        for item in specs {
            let ImportDeclarationSpecifier::ImportSpecifier(spec) = item else {
                return None;
            };
            if spec.import_kind.is_type() {
                continue;
            }
            if spec.local.name.as_str() != spec.imported.name().as_str() {
                return None;
            }
            match (import.source.value.as_str(), spec.local.name.as_str()) {
                (
                    "@earendil-works/pi-coding-agent" | "@mariozechner/pi-coding-agent",
                    "defineTool",
                ) => self.has_define = true,
                ("@earendil-works/pi-ai" | "@mariozechner/pi-ai", "Type") => self.has_type = true,
                _ => return None,
            }
        }
        Some(())
    }

    pub fn declare(&mut self, declaration: &'a VariableDeclaration<'a>) -> Option<()> {
        if declaration.kind != VariableDeclarationKind::Const
            || self.definition.is_some()
            || !self.has_define
        {
            return None;
        }
        let [item] = declaration.declarations.as_slice() else {
            return None;
        };
        let BindingPattern::BindingIdentifier(id) = &item.id else {
            return None;
        };
        if id.name == "undefined" {
            return None;
        }
        let Expression::CallExpression(call) = item.init.as_ref()? else {
            return None;
        };
        let [options] = call.arguments.as_slice() else {
            return None;
        };
        if !call.callee.is_specific_id("defineTool") {
            return None;
        }
        self.definition = Some((id.name.as_str(), options.as_expression()?));
        Some(())
    }

    pub fn done(&self) -> bool {
        self.definition.is_none()
    }

    pub fn resolve(
        &mut self,
        api: &str,
        expr: &'a Expression<'a>,
    ) -> Option<(Value, &'a Expression<'a>)> {
        if let Some((id, options)) = self.definition
            && expr.is_specific_id(id)
        {
            if api == id {
                return None;
            }
            self.definition = None;
            return tool(options, self.has_type);
        }
        tool(expr, self.has_type && api != "Type")
    }
}

fn schema(expr: &Expression<'_>) -> Option<Value> {
    let Expression::CallExpression(call) = expr else {
        return None;
    };
    if !call.callee.is_specific_member_access("Type", "Object") {
        return None;
    }
    let [Argument::ObjectExpression(obj)] = call.arguments.as_slice() else {
        return None;
    };
    let mut fields = json!({});
    let mut required = Vec::new();
    for item in &obj.properties {
        let (key, value) = property(item)?;
        if fields.get(&key).is_some() {
            return None;
        }
        let Expression::CallExpression(call) = value else {
            return None;
        };
        if !call.callee.is_specific_member_access("Type", "String") {
            return None;
        }
        let mut field = json!({"type":"string"});
        match call.arguments.as_slice() {
            [] => {}
            [Argument::ObjectExpression(options)] => {
                let [item] = options.properties.as_slice() else {
                    return None;
                };
                let (name, value) = property(item)?;
                if name != "description" {
                    return None;
                }
                field["description"] = json!(string(value)?);
            }
            _ => return None,
        }
        fields[&key] = field;
        required.push(key);
    }
    if required.is_empty() {
        return None;
    }
    Some(json!({"type":"object","properties":fields,"required":required}))
}

fn tool<'a>(
    expr: &'a Expression<'a>,
    has_type: bool,
) -> Option<(serde_json::Value, &'a Expression<'a>)> {
    let Expression::ObjectExpression(options) = expr else {
        return None;
    };
    let mut result = json!({"kind":"tool"});
    let mut execute = None;
    for item in &options.properties {
        let (key, value) = property(item)?;
        if result.get(&key).is_some() {
            return None;
        }
        match key.as_str() {
            "name" | "label" | "description" => result[key] = json!(string(value)?),
            "parameters" if has_type && matches!(value, Expression::CallExpression(_)) => {
                result[key] = schema(value)?
            }
            "parameters" => result[key] = literal(value, 0)?,
            "execute" if execute.is_none() => execute = Some(value),
            _ => return None,
        }
    }
    result.get("name")?;
    result.get("description")?;
    if result["parameters"]["type"] != "object" {
        return None;
    }
    Some((result, execute?))
}

fn literal(expr: &Expression<'_>, depth: usize) -> Option<serde_json::Value> {
    if depth > 12 {
        return None;
    }
    match expr {
        Expression::ObjectExpression(object) => {
            let mut result = json!({});
            for item in &object.properties {
                let (key, value) = property(item)?;
                if result.get(&key).is_some() {
                    return None;
                }
                result[key] = literal(value, depth + 1)?;
            }
            Some(result)
        }
        Expression::ArrayExpression(array) => {
            let items = array
                .elements
                .iter()
                .map(|item| literal(item.as_expression()?, depth + 1))
                .collect::<Option<Vec<_>>>()?;
            Some(serde_json::Value::Array(items))
        }
        Expression::BooleanLiteral(b) => Some(json!(b.value)),
        _ => Some(json!(string(expr)?)),
    }
}
