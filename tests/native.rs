use pi_rust_compile::compile;
use serde_json::{Value, json};
use std::path::Path;

#[test]
fn typed_input_and_command_execute_in_registration_order() {
    let ext = compile(
        Path::new("input.ts"),
        r#"
        import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
        export default function(pi: ExtensionAPI) {
            pi.on("input", async (event, ctx) => {
                if (event.source === "extension") return {action:"continue"};
                if (event.text.startsWith("!")) {
                    ctx.ui.notify(`Got ${event.text}`, "info");
                    return {action:"handled"};
                } else if (event.text.includes("π")) {
                    return {action:"transform", text:`Read ${event.text}`};
                }
            });
            pi.registerCommand("say", {description:"Say it", async handler(args, ctx) {
                ctx.ui.setStatus("say", args);
                ctx.ui.notify(`Hello ${args}!`);
            }});
        }
    "#,
    )
    .unwrap();
    assert!(!ext.machine_code().is_empty());
    assert_eq!(ext.registrations()[0]["inputs"], json!(["source", "text"]));
    assert_eq!(
        ext.invoke(0, &[json!("extension"), json!("!test")])
            .unwrap()["result"]["action"],
        "continue"
    );
    assert_eq!(
        ext.invoke(0, &[json!("user"), json!("!🔥")]),
        Some(json!({"ui":[["notify","Got !🔥","info"]],"result":{"action":"handled"}}))
    );
    assert_eq!(
        ext.invoke(0, &[json!("user"), json!("π")]).unwrap()["result"]["text"],
        "Read π"
    );
    assert_eq!(
        ext.invoke(0, &[json!("user"), json!("a")]),
        Some(Value::Null)
    );
    assert_eq!(
        ext.invoke(1, &[json!("π")]).unwrap()["ui"],
        json!([["setStatus", "say", "π"], ["notify", "Hello π!"]])
    );
    assert_eq!(ext.invoke(1, &[json!(false)]), None);
    assert_eq!(ext.invoke(0, &[]), None);
    assert_eq!(ext.invoke(9, &[]), None);
}

#[test]
fn js_tool_and_hooks_share_a_binary() {
    let ext = compile(Path::new("tools.js"), r#"
        export default (api) => {
            api.registerTool({
                name:"hello", label:"Hello", description:"Greet",
                parameters:{type:"object",properties:{name:{type:"string"}},required:["name"]},
                async execute(id, params) {
                    return {content:[{type:"text",text:`Hello, ${params.name}!`}],details:{greeted:params.name}};
                }
            });
            api.on("tool_call", e => { if (e.toolName !== "read") return {block:true,reason:"Read only"}; });
            api.on("session_start", (_, c) => c.ui.setStatus("ready","yes"));
            api.on("session_shutdown", (_, c) => c.ui.setStatus("ready",undefined));
            api.on("before_agent_start", e => ({systemPrompt:`${e.systemPrompt}\nUse Rust.`}));
        }
    "#).unwrap();
    assert_eq!(
        ext.invoke(0, &[json!("Pi")]).unwrap()["result"],
        json!({"content":[{"type":"text","text":"Hello, Pi!"}],"details":{"greeted":"Pi"}})
    );
    assert_eq!(ext.invoke(1, &[json!("read")]), Some(Value::Null));
    assert_eq!(
        ext.invoke(1, &[json!("edit")]).unwrap()["result"]["block"],
        true
    );
    assert_eq!(
        ext.invoke(2, &[]).unwrap()["ui"],
        json!([["setStatus", "ready", "yes"]])
    );
    assert_eq!(
        ext.invoke(3, &[]).unwrap()["ui"],
        json!([["setStatus", "ready"]])
    );
    assert_eq!(
        ext.invoke(4, &[json!("Original")]).unwrap()["result"]["systemPrompt"],
        "Original\nUse Rust."
    );
}

#[test]
fn sdk_tool_lowers_only_verified_bindings() {
    let source = r#"
        import { Type } from "@earendil-works/pi-ai";
        import { defineTool, type ExtensionAPI } from "@earendil-works/pi-coding-agent";
        const greeting = defineTool({
            name:"greeting", description:"Greet",
            parameters: Type.Object({ person: Type.String({description:"Recipient"}) }),
            async execute(id, args) { return {content:[{type:"text", text:`Hi ${args.person}!`}]} }
        });
        export default function (api: ExtensionAPI) { api.registerTool(greeting); }
    "#;
    let path = Path::new("greet.ts");
    let ext = compile(path, source).unwrap();
    assert_eq!(
        ext.registrations()[0]["parameters"],
        json!({"type":"object","properties":{"person":{"type":"string","description":"Recipient"}},"required":["person"]})
    );
    assert_eq!(
        ext.invoke(0, &[json!("Ryan")]).unwrap()["result"]["content"][0]["text"],
        "Hi Ryan!"
    );
    for invalid in [
        source.replace("@earendil-works/pi-ai", "elsewhere"),
        source.replace("Type.String", "Type.Number"),
        source.replace("description:\"Recipient\"", "default: sideEffect()"),
        source
            .replace("api: ExtensionAPI", "greeting: ExtensionAPI")
            .replace("api.registerTool", "greeting.registerTool"),
    ] {
        assert!(compile(path, &invalid).is_none());
    }
}

#[test]
fn fallback_is_whole_file_even_for_unreachable_code() {
    let valid = r#"pi.on("input", e => ({action:"continue"}));"#;
    for extra in [
        "pi.on('turn_start', () => { if(false) console.log(42); });",
        "pi.on('input', event => { event.text = ''; });",
        "pi.on('input', (e,c) => c.ui.notify(e.unknown));",
        "pi.on('input', (e = call()) => {});",
        "pi.on('input', async function*() {});",
        "pi.on('input', () => ({get action() { return 'handled' }}));",
        "pi.registerCommand('x',{handler(){}, getArgumentCompletions(){}});",
        "pi.registerTool({name:'t',parameters:Type.Object({}),execute(){}});",
        "const x = 1;",
        "throw Error();",
        "}",
    ] {
        let source = format!("export default function(pi) {{ {valid} {extra} }}");
        assert!(compile(Path::new("file.ts"), &source).is_none(), "{extra}");
    }
    for prefix in ["import './init.js';", "export const x = 2;", "run();"] {
        let source = format!("{prefix} export default function(pi) {{ {valid} }}");
        assert!(compile(Path::new("file.ts"), &source).is_none());
    }
}
