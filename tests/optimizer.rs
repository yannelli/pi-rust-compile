use pi_rust_compile::{Artifact, build, compile};
use std::path::Path;

#[test]
fn optimizes_the_entire_typescript_module() {
    let source = r#"
        import type { ExtensionAPI } from "sdk";
        import "./setup.js";
        import { format } from "./format.js";
        const unused = () => "remove this";
        const factor: number = 7 * 6;
        export default async function install(pi: ExtensionAPI) {
            let calls = 0;
            for (const name of ["a", "b"]) {
                pi.registerCommand(name, {
                    async handler(text: string, ctx: any) {
                        if (false) throw new Error("dead branch");
                        const answer = await format(text.trim(), ++calls, factor);
                        ctx.ui.notify(answer);
                    }
                });
            }
        }
    "#;
    let path = Path::new("commands.ts");
    assert!(compile(path, source).is_none());
    let Artifact::Optimized {
        code,
        standalone: false,
    } = build(path, source).unwrap()
    else {
        panic!()
    };
    for removed in [
        "remove this",
        "dead branch",
        "ExtensionAPI",
        ":string",
        "sdk",
    ] {
        assert!(!code.contains(removed), "{code}");
    }
    for kept in [
        "42",
        "./setup.js",
        "./format.js",
        "install",
        "registerCommand",
        "notify",
        "await",
    ] {
        assert!(code.contains(kept), "{code}");
    }
    assert!(code.len() < source.len());
}

#[test]
fn folded_constants_unlock_native_lowering() {
    let path = Path::new("command.ts");
    let source = r#"
        const prefix: string = "sa" + "y";
        export default function install(pi: any) {
            if (false) throw Error("unused");
            pi.registerCommand(prefix, { handler(s, ctx) { ctx.ui.notify(s) } });
        }
    "#;
    assert!(compile(path, source).is_none());
    let ext = match build(path, source).unwrap() {
        Artifact::Native(ext) => ext,
        Artifact::Optimized { code, .. } => panic!("expected native code for {code}"),
    };
    assert_eq!(ext.registrations()[0]["name"], "say");
}

#[test]
fn standalone_factories_exclude_module_context_and_effects() {
    let path = Path::new("install.ts");
    for source in [
        "export default async pi => await pi.init()",
        "export default () => import('./helper.js')",
        "export default () => import.meta.url",
        "initialize(); export default pi => pi.start()",
        "export default () => eval('arguments')",
    ] {
        assert!(
            matches!(
                build(path, source),
                Some(Artifact::Optimized {
                    standalone: false,
                    ..
                })
            ),
            "{source}"
        );
    }
    let helpers = "function format(s: string) {return s.trim()} export default function install(pi: any) {pi.print(format(pi.name))}";
    assert!(matches!(
        build(path, helpers),
        Some(Artifact::Optimized {
            standalone: true,
            ..
        })
    ));
}

#[test]
fn rejects_unsupported_and_invalid_modules() {
    for source in [
        "export default function(",
        "export default function f() {} export default f;",
        "export default interface Foo {}",
        "export function install() {}",
        "export default () => require('pkg')",
        "@decorator class Test {} export default () => new Test()",
        "module.exports = function () {}",
    ] {
        assert!(build(Path::new("index.ts"), source).is_none(), "{source}");
    }
    let source = "export default () => console.log(import.meta.url)";
    assert!(build(Path::new("index.cjs"), source).is_none());
    let large = format!("/*{}*/{source}", "x".repeat(70_000));
    assert!(matches!(
        build(Path::new("index.mjs"), &large),
        Some(Artifact::Optimized {
            standalone: false,
            ..
        })
    ));
    let oversized = format!("/*{}*/{source}", "x".repeat(2 * 1024 * 1024));
    assert!(build(Path::new("index.js"), &oversized).is_none());
}
