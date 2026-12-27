# Native extension compatibility

The compiler parses the whole file with Oxc. A file must export a default factory with one API parameter. Its body can register multiple handlers in source order. Files over 64 KiB, unsupported architectures, and systems that disallow executable mappings use the original loader.

| API | Supported subset |
| --- | --- |
| `pi.on` | Literal event names. Read `type`, input `text` and `source`, tool call/result `toolName`, and before-agent-start `prompt` and `systemPrompt`. |
| `pi.registerCommand` | A literal name, optional description, and a handler that can use the argument string. |
| `pi.registerTool` | Static name, description, optional label, object schema, and execute function. Required string fields can be read from the parameters. |
| `ctx.ui` | `notify`, `setStatus`, `setTitle`, `setEditorText`, and `setWorkingMessage` with supported text arguments. |

Handlers can use string literals, template strings, early returns, and `if` / `else` with `===`, `!==`, `startsWith`, `endsWith`, or `includes` against a string literal. Results can contain objects, arrays, booleans, and text. An async declaration is fine; awaiting work falls back.

Type-only imports are erased. Static tools can use the SDK's `defineTool` wrapper and `Type.Object` with required `Type.String` fields. Other runtime imports, mutable state, arbitrary calls, providers, custom renderers, and dynamic registrations use the original runtime. Unsupported code in even one branch sends the entire file back to pi. There is no partial registration.

## Check files outside pi

The optional [release binary](https://github.com/yannelli/pi-rust-compile/releases/latest) checks files without invoking their handlers. It isn't required to install the extension.

```sh
pi-rust-compile --json examples/short.ts
```

## Build and release

Run `cargo test --locked` and `cargo clippy --all-targets --locked -- -D warnings`. The release workflow tests native builds and publishes checksummed archives. Conventional Commits determine the next version: `fix:` and `perf:` bump the patch, `feat:` bumps the minor, and `!:` or `BREAKING CHANGE:` bumps the major.

Pi pins the compiler crate at build time. The Git install enables it for the user profile; it never downloads machine code to execute. Update pi to get a newer compiler engine.
