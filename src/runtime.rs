use crate::machine::Binary;
use serde_json::{Value, json};

pub struct Extension {
    binary: Binary,
    registrations: Vec<Value>,
    data: Vec<Data>,
}

impl Extension {
    /// Handlers are addressed by their registration order, never by a byte offset.
    pub fn registrations(&self) -> &[Value] {
        &self.registrations
    }
    pub fn machine_code(&self) -> &[u8] {
        self.binary.bytes()
    }

    pub fn invoke(&self, handler: usize, arguments: &[Value]) -> Option<Value> {
        let inputs = self.registrations.get(handler)?["inputs"].as_array()?;
        if arguments.len() != inputs.len() || !arguments.iter().all(Value::is_string) {
            return None;
        }
        let mut frame = Frame {
            arguments,
            data: &self.data,
            ui: Vec::new(),
            result: None,
        };
        self.binary.invoke(handler, &mut frame)?;
        if frame.ui.is_empty() && frame.result.is_none() {
            return Some(Value::Null);
        }
        let mut reply = json!({"ui": frame.ui});
        if let Some(result) = frame.result {
            reply["result"] = result;
        }
        Some(reply)
    }
}

pub(crate) type Helper = extern "C" fn(&mut Frame<'_>, u32) -> u32;

pub(crate) enum Instruction {
    Call(Helper, u16),
    If(Vec<Instruction>, Vec<Instruction>),
    Return,
}

#[derive(Default)]
pub(crate) struct Module {
    pub registrations: Vec<Value>,
    pub bodies: Vec<Vec<Instruction>>,
    data: Vec<Data>,
}

impl Module {
    pub fn finish(self) -> Option<Extension> {
        if self.bodies.is_empty() {
            return None;
        }
        let binary = Binary::build(&self.bodies)?;
        Some(Extension {
            binary,
            registrations: self.registrations,
            data: self.data,
        })
    }
    pub fn call(&mut self, helper: Helper, data: Data) -> Option<Instruction> {
        let index = u16::try_from(self.data.len()).ok()?;
        self.data.push(data);
        Some(Instruction::Call(helper, index))
    }
}

pub(crate) struct Frame<'a> {
    arguments: &'a [Value],
    data: &'a [Data],
    ui: Vec<Value>,
    result: Option<Value>,
}

pub(crate) enum Data {
    String(String),
    Bool(bool),
    Input(usize),
    Concat(Vec<Data>),
    List(Vec<Data>),
    Object(Vec<(String, Data)>),
    Test(usize, String),
}

impl Data {
    fn render(&self, args: &[Value]) -> Value {
        match self {
            Self::String(text) => Value::String(text.clone()),
            Self::Bool(b) => Value::Bool(*b),
            Self::Input(i) => args[*i].clone(),
            Self::Concat(items) => Value::String(
                items
                    .iter()
                    .map(|item| match item {
                        Self::String(s) => s.as_str(),
                        Self::Input(i) => args[*i].as_str().unwrap_or_default(),
                        _ => unreachable!(),
                    })
                    .collect(),
            ),
            Self::List(items) => Value::Array(items.iter().map(|item| item.render(args)).collect()),
            Self::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, v)| (key.clone(), v.render(args)))
                    .collect(),
            ),
            Self::Test(..) => unreachable!(),
        }
    }
}

pub(crate) extern "C" fn ui(frame: &mut Frame<'_>, i: u32) -> u32 {
    frame
        .ui
        .push(frame.data[i as usize].render(frame.arguments));
    0
}
pub(crate) extern "C" fn output(frame: &mut Frame<'_>, i: u32) -> u32 {
    frame.result = Some(frame.data[i as usize].render(frame.arguments));
    0
}

fn operands<'a>(frame: &'a Frame<'_>, i: u32) -> (&'a str, &'a str) {
    let Data::Test(input, value) = &frame.data[i as usize] else {
        unreachable!()
    };
    (frame.arguments[*input].as_str().unwrap_or_default(), value)
}
pub(crate) extern "C" fn equal(frame: &mut Frame<'_>, i: u32) -> u32 {
    let (text, value) = operands(frame, i);
    u32::from(text == value)
}
pub(crate) extern "C" fn unequal(frame: &mut Frame<'_>, i: u32) -> u32 {
    let (text, value) = operands(frame, i);
    u32::from(text != value)
}
pub(crate) extern "C" fn starts_with(frame: &mut Frame<'_>, i: u32) -> u32 {
    let (text, value) = operands(frame, i);
    u32::from(text.starts_with(value))
}
pub(crate) extern "C" fn ends_with(frame: &mut Frame<'_>, i: u32) -> u32 {
    let (text, value) = operands(frame, i);
    u32::from(text.ends_with(value))
}
pub(crate) extern "C" fn includes(frame: &mut Frame<'_>, i: u32) -> u32 {
    let (text, value) = operands(frame, i);
    u32::from(text.contains(value))
}
