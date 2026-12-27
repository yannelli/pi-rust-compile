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

The same [Rust binary](https://github.com/yannelli/pi-rust-compile/releases/latest) can check files without starting pi or invoking their handlers.

```sh
pi-rust-compile --json examples/short.ts
```

## Build and release

Run `cargo test --locked`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo build --release --locked && node --test tests/loader.mjs`. The release workflow tests native builds and publishes checksummed archives. Conventional Commits determine the next version: `fix:` and `perf:` bump the patch, `feat:` bumps the minor, and `!:` or `BREAKING CHANGE:` bumps the major.

The release commit pins the worker version and each platform's SHA-256 in `runtime/builds.mjs`. The loader verifies the executable in `<agentDir>/cache/pi-rust-compile/<sha>/` before starting it. With `PI_OFFLINE=1`, a missing or invalid worker leaves the original files in use. Update the Git package to update the compiler independently of pi.

Each loader owns one worker. The loader sends only file paths from the current pass and the fields each handler reads. Handlers with no variable inputs are evaluated once during preparation. Other handlers use a request over the worker's private stdio pipes. The worker runs as the current user, not in a sandbox. If it exits during a session, use `/reload` to rebuild the registrations.
