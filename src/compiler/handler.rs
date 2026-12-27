use super::{names, property, string};
use crate::runtime::{self, Data, Helper, Instruction, Module};
use oxc_ast::ast::*;
use serde_json::Value;

pub(super) struct Handler<'a> {
    registration: &'a Value,
    module: &'a mut Module,
    params: Vec<String>,
    pub inputs: Vec<String>,
    pub cases: Option<Vec<String>>,
}

impl<'a> Handler<'a> {
    pub fn new(registration: &'a Value, module: &'a mut Module) -> Self {
        Self {
            registration,
            module,
            params: Vec::new(),
            inputs: Vec::new(),
            cases: Some(Vec::new()),
        }
    }

    pub fn compile(&mut self, callback: &Expression<'_>) -> Option<Vec<Instruction>> {
        let params = match callback {
            Expression::ArrowFunctionExpression(f) => &f.params,
            Expression::FunctionExpression(f) if !f.generator => &f.params,
            _ => return None,
        };
        self.params = names(params)?.into_iter().map(str::to_owned).collect();
        let mut body = Vec::new();
        let block = match callback {
            Expression::ArrowFunctionExpression(f) => match &f.body {
                ArrowFunctionBody::FunctionBody(block) => block,
                expr => {
                    let expr = expr.as_expression()?;
                    if let Expression::CallExpression(call) = expr {
                        body.push(self.ui(call)?);
                    } else {
                        self.output(Some(expr), &mut body)?;
                    }
                    return Some(body);
                }
            },
            Expression::FunctionExpression(f) => f.body.as_ref()?,
            _ => return None,
        };
        for stmt in &block.statements {
            self.statement(stmt, &mut body, 0)?;
        }
        Some(body)
    }

    fn statement(
        &mut self,
        stmt: &Statement<'_>,
        body: &mut Vec<Instruction>,
        depth: usize,
    ) -> Option<()> {
        if depth > 16 {
            return None;
        }
        match stmt {
            Statement::BlockStatement(block) => {
                for stmt in &block.body {
                    self.statement(stmt, body, depth + 1)?;
                }
            }
            Statement::IfStatement(branch) => {
                body.push(self.test(&branch.test)?);
                let (mut yes, mut no) = (Vec::new(), Vec::new());
                self.statement(&branch.consequent, &mut yes, depth + 1)?;
                if let Some(other) = &branch.alternate {
                    self.statement(other, &mut no, depth + 1)?;
                }
                body.push(Instruction::If(yes, no));
            }
            Statement::ExpressionStatement(expr) => {
                let Expression::CallExpression(call) = &expr.expression else {
                    return None;
                };
                body.push(self.ui(call)?);
            }
            Statement::ReturnStatement(ret) => self.output(ret.argument.as_ref(), body)?,
            _ => return None,
        }
        Some(())
    }

    fn input(&mut self, expr: &Expression<'_>) -> Option<usize> {
        let kind = self.registration["kind"].as_str()?;
        let name = self.registration["name"].as_str()?;
        let key = if kind == "command" && expr.is_specific_id(self.params.first()?) {
            "args"
        } else {
            let Expression::StaticMemberExpression(member) = expr else {
                return None;
            };
            let field = member.property.name.as_str();
            let param = self.params.get(usize::from(kind == "tool"))?;
            if !member.object.is_specific_id(param) {
                return None;
            }
            match (kind, name, field) {
                ("event", _, "type")
                | ("event", "input", "text" | "source")
                | ("event", "tool_call" | "tool_result", "toolName")
                | ("event", "before_agent_start", "systemPrompt" | "prompt") => field,
                ("tool", _, _)
                    if self.registration["parameters"]["properties"][field]["type"] == "string"
                        && self.registration["parameters"]["required"]
                            .as_array()?
                            .iter()
                            .any(|v| v == field) =>
                {
                    field
                }
                _ => return None,
            }
        };
        if let Some(i) = self.inputs.iter().position(|s| s == key) {
            return Some(i);
        }
        self.inputs.push(key.to_owned());
        Some(self.inputs.len() - 1)
    }

    fn test(&mut self, test: &Expression<'_>) -> Option<Instruction> {
        let (helper, arg, value): (Helper, _, _) = match test {
            Expression::BinaryExpression(binary) => {
                let helper: Helper = match binary.operator.as_str() {
                    "===" => runtime::equal,
                    "!==" => runtime::unequal,
                    _ => return None,
                };
                let value = string(&binary.right)?;
                if let Some(cases) = &mut self.cases
                    && !cases.iter().any(|s| s == value)
                {
                    // Bound the number of branch outputs sent across stdio.
                    if cases.len() < 16 {
                        cases.push(value.to_owned());
                    } else {
                        self.cases = None;
                    }
                }
                (helper, &binary.left, value)
            }
            Expression::CallExpression(call) => {
                let Expression::StaticMemberExpression(member) = &call.callee else {
                    return None;
                };
                let [value] = call.arguments.as_slice() else {
                    return None;
                };
                let helper: Helper = match member.property.name.as_str() {
                    "startsWith" => runtime::starts_with,
                    "endsWith" => runtime::ends_with,
                    "includes" => runtime::includes,
                    _ => return None,
                };
                self.cases = None;
                (helper, &member.object, string(value.as_expression()?)?)
            }
            _ => return None,
        };
        let input = self.input(arg)?;
        self.module
            .call(helper, Data::Test(input, value.to_owned()))
    }

    fn ui(&mut self, call: &CallExpression<'_>) -> Option<Instruction> {
        let Expression::StaticMemberExpression(method) = &call.callee else {
            return None;
        };
        let Expression::StaticMemberExpression(ui) = &method.object else {
            return None;
        };
        let ctx = if self.registration["kind"] == "tool" {
            4
        } else {
            1
        };
        if ui.property.name != "ui" || !ui.object.is_specific_id(self.params.get(ctx)?) {
            return None;
        }
        let name = method.property.name.as_str();
        let count = call.arguments.len();
        if !matches!(
            (name, count),
            ("notify", 1 | 2)
                | ("setStatus", 2)
                | ("setTitle" | "setEditorText" | "setWorkingMessage", 1)
        ) {
            return None;
        }
        let mut args = vec![Data::String(name.to_owned())];
        for (index, arg) in call.arguments.iter().enumerate() {
            let expr = arg.as_expression()?;
            if name == "setStatus" && index == 1 && expr.is_undefined() {
                break;
            }
            args.push(self.text(expr)?);
        }
        self.module.call(runtime::ui, Data::List(args))
    }

    fn text(&mut self, expr: &Expression<'_>) -> Option<Data> {
        if let Some(s) = string(expr) {
            return Some(Data::String(s.to_owned()));
        }
        // Once an input contributes to the output, a lookup cannot represent all strings.
        self.cases = None;
        if let Expression::TemplateLiteral(lit) = expr {
            let mut parts = Vec::new();
            for (i, quasi) in lit.quasis.iter().enumerate() {
                if quasi.lone_surrogates {
                    return None;
                }
                parts.push(Data::String(quasi.value.cooked?.to_string()));
                if let Some(expr) = lit.expressions.get(i) {
                    parts.push(Data::Input(self.input(expr)?));
                }
            }
            return Some(Data::Concat(parts));
        }
        Some(Data::Input(self.input(expr)?))
    }

    fn value(&mut self, expr: &Expression<'_>, depth: usize) -> Option<Data> {
        if depth > 12 {
            return None;
        }
        match expr {
            Expression::ObjectExpression(obj) => {
                let mut fields = Vec::new();
                for item in &obj.properties {
                    let (key, value) = property(item)?;
                    if fields.iter().any(|(k, _)| k == &key) {
                        return None;
                    }
                    fields.push((key, self.value(value, depth + 1)?));
                }
                Some(Data::Object(fields))
            }
            Expression::ArrayExpression(arr) => Some(Data::List(
                arr.elements
                    .iter()
                    .map(|item| self.value(item.as_expression()?, depth + 1))
                    .collect::<Option<_>>()?,
            )),
            Expression::BooleanLiteral(b) => Some(Data::Bool(b.value)),
            _ => self.text(expr),
        }
    }

    fn output(&mut self, expr: Option<&Expression<'_>>, body: &mut Vec<Instruction>) -> Option<()> {
        if let Some(expr) = expr.filter(|e| !e.is_undefined()) {
            let value = self.value(expr.without_parentheses(), 0)?;
            body.push(self.module.call(runtime::output, value)?);
        }
        body.push(Instruction::Return);
        Some(())
    }
}
