use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn worker_reuses_the_session_across_batches_and_rejects_invalid_calls() {
    let dir = std::env::temp_dir().join(format!("pi-worker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("events.ts");
    let tool = dir.join("tool.js");
    std::fs::write(
        &script,
        r#"export default (pi) => {
        pi.on('input', (e) => ({action:'transform', text:e.text}));
        pi.on('session_shutdown', (e, ctx) => ctx.ui.notify(e.type));
    }"#,
    )
    .unwrap();
    std::fs::write(
        &tool,
        r#"export default (pi) => {
        pi.registerTool({name:'demo',description:'Test',parameters:{type:'object',properties:{}},
            execute() { return {content:[{type:'text',text:'ok'}]}; }});
    }"#,
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_pi-rust-compile"))
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut call = |mut request: Value| {
        request["id"] = json!(42);
        writeln!(child.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], 42);
        reply
    };
    let first =
        call(json!({"op":"prepare","agentDir":dir,"paths":[dir.join("missing.js"),script]}));
    let spec = &first["result"][0];
    assert_eq!(spec["id"], 1);
    assert_eq!(
        spec["handlers"][1]["constant"]["ui"][0][1],
        "session_shutdown"
    );
    assert!(call(json!({"op":"run","extension":2,"handler":0,"values":[]}))["error"].is_string());
    let second = call(json!({"op":"prepare","paths":[tool]}));
    assert_eq!(
        second["result"][0]["handlers"][0]["constant"]["result"]["content"][0]["text"],
        "ok"
    );
    let run = call(json!({"op":"run","extension":1,"handler":0,"values":["π\n🍊"]}));
    assert_eq!(run["result"]["result"]["text"], "π\n🍊");
    assert_eq!(
        call(json!({"op":"menu"}))["result"]["title"],
        "Compile · 2/3 native"
    );
    assert!(call(json!({"op":"toggle", "choice":2}))["error"].is_null());
    let stateful = dir.join("stateful.ts");
    std::fs::write(
        &stateful,
        "export default pi => { let n: number = 0; pi.on('input', () => ++n) }",
    )
    .unwrap();
    let request = json!({"op":"prepare", "modules":true, "paths":[stateful]});
    let cold = call(request.clone());
    let warm = call(request);
    assert_eq!(cold["result"][0]["cached"], false);
    assert_eq!(warm["result"][0]["cached"], true);
    assert_eq!(warm["result"][0]["standalone"], true);
    assert!(warm["result"][0]["code"].is_string());
    assert_eq!(cold["result"][0]["code"], warm["result"][0]["code"]);
    let imported = dir.join("imported.ts");
    std::fs::write(&imported, "export { default } from './src/index.ts';").unwrap();
    let single = json!({"op":"prepare", "modules":"standalone", "paths":[imported, stateful]});
    let check_standalone = |reply: Value| {
        let entries = reply["result"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["path"], stateful.to_str().unwrap());
        assert_eq!(entries[0]["standalone"], true);
    };
    check_standalone(call(single.clone()));
    let full = call(json!({"op":"prepare", "modules":true, "paths":[imported]}));
    assert_eq!(full["result"][0]["standalone"], false);
    assert_eq!(full["result"][0]["cached"], false);
    check_standalone(call(single));
    assert!(child.wait().unwrap().success());
    let mut next = pi_rust_compile::Session::new(&dir, None, None).unwrap();
    assert!(next.prepare(&script).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}
