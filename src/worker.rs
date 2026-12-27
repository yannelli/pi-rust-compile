//! One private stdin/stdout stream per loader. EOF drops the session and all executable pages.
use pi_rust_compile::{Extension, Prepared, Session, Target};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

pub fn serve() -> io::Result<()> {
    let mut session = None;
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let mut reply = json!({"id":request["id"]});
        match dispatch(&mut session, &request) {
            Ok(value) => reply["result"] = value,
            Err(error) => reply["error"] = Value::String(error.to_string()),
        }
        serde_json::to_writer(&mut output, &reply)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

fn dispatch(state: &mut Option<Session>, request: &Value) -> io::Result<Value> {
    let invalid = io::ErrorKind::InvalidInput;
    let index = |key: &str| {
        request[key]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(invalid)
    };
    let op = request["op"].as_str().ok_or(invalid)?;
    if op == "prepare" && state.is_none() {
        *state = Some(Session::new(
            Path::new(request["agentDir"].as_str().ok_or(invalid)?),
            request["mode"].as_str(),
            request["bypass"].as_str(),
        )?);
    }
    let session = state.as_mut().ok_or(invalid)?;
    match op {
        "prepare" => {
            let target = match &request["modules"] {
                Value::Bool(true) => Target::Module,
                Value::String(s) if s == "standalone" => Target::Standalone,
                _ => Target::Native,
            };
            let paths = request["paths"]
                .as_array()
                .ok_or(invalid)?
                .iter()
                .map(|file| file.as_str().map(Path::new).ok_or(invalid))
                .collect::<Result<Vec<_>, _>>()?;
            let mut claimed = Vec::new();
            for (path, prepared) in paths.iter().zip(session.prepare_batch(&paths, target)) {
                match prepared {
                    Some(Prepared::Bundle {
                        path: bundle,
                        inputs,
                        bytes,
                        cached,
                    }) => {
                        claimed.push(
                            json!({"path":path, "bundle":bundle, "inputs":inputs, "bytes":bytes, "cached":cached}),
                        );
                    }
                    Some(Prepared::Native(id)) => {
                        let extension = session.extension(id).ok_or(invalid)?;
                        claimed.push(json!({"path":path, "id":id, "handlers":handlers(extension)}));
                    }
                    Some(Prepared::Optimized {
                        code,
                        standalone,
                        cached,
                    }) => {
                        claimed.push(json!({"path":path, "code":code, "standalone":standalone, "cached":cached}));
                    }
                    None => {}
                }
            }
            Ok(Value::Array(claimed))
        }
        "run" => session
            .extension(index("extension")?)
            .and_then(|ext| ext.invoke(index("handler").ok()?, request["values"].as_array()?))
            .ok_or_else(|| invalid.into()),
        "menu" => Ok(session.menu()),
        "toggle" => {
            session.toggle(index("choice")?)?;
            Ok(Value::Null)
        }
        _ => Err(invalid.into()),
    }
}

fn handlers(extension: &Extension) -> Vec<Value> {
    let mut handlers = extension.registrations().to_vec();
    for (index, handler) in handlers.iter_mut().enumerate() {
        // Pure handlers with no variable inputs need no per-event IPC. This also lets
        // shutdown handlers run in their original slots after the worker has stopped.
        let cases = handler.as_object_mut().unwrap().remove("cases");
        let inputs = handler["inputs"]
            .as_array()
            .expect("compiler emits an input list");
        if inputs.is_empty()
            || (handler["kind"] == "event" && inputs.iter().all(|key| key == "type"))
        {
            let values = vec![handler["name"].clone(); inputs.len()];
            handler["constant"] = extension
                .invoke(index, &values)
                .expect("validated static inputs");
        } else if let Some(Value::Array(keys)) = cases {
            // Only === and !== can inspect this one input. All other strings
            // take the same path as the first non-key we find.
            let mut other = String::new();
            while keys.iter().any(|key| key == &other) {
                other.push('\0');
            }
            let run = |key| extension.invoke(index, &[key]).expect("validated case");
            let fallback = run(Value::String(other));
            let entries: Vec<_> = keys
                .into_iter()
                .map(|key| {
                    let output = run(key.clone());
                    Value::Array(vec![key, output])
                })
                .collect();
            handler["dispatch"] = json!({"entries": entries, "fallback": fallback});
        }
    }
    handlers
}
