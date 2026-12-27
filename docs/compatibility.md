# Extension compatibility

The loader processes only the entry paths pi offers in each discovery pass. Each file takes one path. The loader never registers part of a file and then tries the original.

## Optimized JavaScript

The Rust worker first tries native compilation. For eligible ES modules up to 2 MiB (`.js`, `.mjs`, `.ts`, `.mts`), Oxc checks syntax and bindings, transforms TypeScript, folds constants, removes dead branches and unused declarations, and minifies local identifiers. It keeps property, function and class names. The worker validates the generated JavaScript and tries native compilation again.

A self-contained factory with only function declarations can compile directly as a strict function in pi’s runtime. Runtime imports, top-level work, `import.meta` and `await` need module hooks to run optimized output.

- `--compile=on` (default) uses synchronous hooks where available. On QuickJS and older Node versions, files that need hooks stay on pi’s normal loader, even if a previous run cached optimized code.
- `--compile=full` also allows asynchronous hooks. This routes dependency loading through a separate thread for the whole session. It can be significantly slower on QuickJS.
- `--compile=native` skips JS optimization. `--compile=off` skips both paths.

The hook supplies optimized source at the entry’s resolved URL when pi imports it. Relative imports, SDK bindings and live exports still use the host resolver. Dependencies are not bundled. Callbacks run in-process without sending events to Rust. Source locations and function text can differ from the original.

Files with syntax errors, decorators, CommonJS globals that need pi’s loader, or no default export stay with pi. Hosts without module hooks and `--compile=native` use only the native subset. Once a module starts executing, a failure is reported to pi without retrying the original.

## Native handlers

Native compilation accepts files up to 64 KiB, including optimized output that fits that limit. The default factory takes one API parameter and can register multiple handlers in source order. Native code requires ARM64 or x86-64 and executable memory mappings.

| API | Supported subset |
| --- | --- |
| `pi.on` | Literal event names. Read `type`, input `text` and `source`, tool call/result `toolName`, and before-agent-start `prompt` and `systemPrompt`. |
| `pi.registerCommand` | A literal name, optional description, and a handler that can use the argument string. |
| `pi.registerTool` | Static name, description, optional label, object schema, and execute function. Required string fields can be read from the parameters. |
| `ctx.ui` | `notify`, `setStatus`, `setTitle`, `setEditorText`, and `setWorkingMessage` with supported text arguments. |

Handlers can use string literals, template strings, early returns, and `if` / `else` with `===`, `!==`, `startsWith`, `endsWith`, or `includes` against a string literal. Results can contain objects, arrays, booleans, and text. An async declaration is fine; awaiting work requires the JavaScript runtime.

Type-only imports are erased. Static tools can use the SDK's `defineTool` wrapper and `Type.Object` with required `Type.String` fields. Other runtime imports, mutable state, providers, custom renderers and dynamic registrations require JavaScript.

The worker evaluates input-independent handlers at load time. For a single input used only in strict equality or inequality checks against up to 16 distinct strings, it evaluates every case and a default. Pi looks up those results locally and returns a fresh copy. Other native handlers send just the fields they read over the worker’s private stdio pipes.

## Check files outside pi

The same [Rust binary](https://github.com/yannelli/pi-rust-compile/releases/latest) can check files without starting pi or invoking their handlers.

```sh
pi-rust-compile --json examples/short.ts
```

The offline check reports full compilation capability, not the active runtime’s hook policy. The JSON report gives `mode` (`native`, `optimized` or `original`), `sourceBytes`, `codeBytes` and native handler metadata when applicable. It does not run the factory, resolve imports or populate the cache.

## Cache and reload

The worker stores one optimized JavaScript artifact per path in `<agentDir>/cache/pi-rust-compile/modules/`. It checks a SHA-256 digest over the compiler version, format, path, source and output before reuse. An edit or corrupt entry triggers recompilation. A cache write failure does not prevent loading. The cache contains executable JavaScript, so keep it private like the agent directory. Delete the modules directory to clear it. Native code stays in memory.

Each loader owns one worker running as the current user. It is not a sandbox. Use `/reload` to reread source and settings or to restart an exited worker.

## Build and release

Run `cargo test --locked`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo build --release --locked && node --test tests/loader.mjs`. With a loader-capable pi on PATH, run `node --test tests/pi.mjs` for QuickJS and Node integration. The release workflow tests native builds and publishes checksummed archives. Conventional Commits determine the next version: `fix:` and `perf:` bump the patch, `feat:` bumps the minor, and `!:` or `BREAKING CHANGE:` bumps the major.

The release commit pins the worker version and each platform's SHA-256 in `runtime/builds.mjs`. The loader verifies the executable in `<agentDir>/cache/pi-rust-compile/<sha>/` before starting it. With `PI_OFFLINE=1`, a missing or invalid worker leaves the original files in use. Update the Git package to update the compiler independently of pi.
