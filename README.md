![pi-rust-compile — native JavaScript and TypeScript extensions for pi-rust](docs/cover.jpg)

# pi-rust-compile

Precompile [pi-rust](https://github.com/yannelli/pi-rust) extensions. The Rust worker uses Bun to bundle package dependencies and split lazy imports. QuickJS compiles the generated modules on pi’s prefetch threads. Node can reuse V8’s disk compile cache. Simple handlers can run as native ARM64 or x86-64 code.

## Install

```sh
pi install git:yannelli/pi-rust-compile
```

**Install [Bun](https://bun.com/docs/installation) on PATH for package compilation** (tested with 1.4.3 and 1.5.0). Restart pi and open **`/compile`**. Look for **Bundled** next to each package entry. Without Bun, native handlers and single-file optimization still work.

Compilation is on by default. On first use, the extension downloads its Rust worker and verifies it against the SHA-256 pinned in the installed package. No separate Node.js or Cargo install is needed for QuickJS.

**Requires a build that includes [pi-rust #585](https://github.com/yannelli/pi-rust/pull/585).** Install it as a user package. Older pi builds and project installs leave extensions unchanged.

## Which extensions compile?

| Status in `/compile` | What runs |
| --- | --- |
| Bundled | A package built from its entries and dependencies. Lazy imports load on demand. |
| Native | Machine code in the Rust worker. Constant results and simple equality checks run without a per-call worker request. |
| Optimized | Compiled JavaScript in pi’s own runtime, including state, imports and async callbacks. |
| Original | The unchanged module on your configured JavaScript runtime. |
| Bypassed | A file you excluded. |
| Off | Compilation is disabled. |

The first build takes extra time. Subsequent launches reuse the bundle after checking the source files, package metadata and build outputs. [See package benchmarks](docs/performance.md#npm-packages) for first and warm launches with Voice, Lens, Permission System and Open TUI.

Use `--compile=on` for normal operation. `--compile=full` also enables slower asynchronous loader hooks for unbundled modules. It is not needed for package builds. [Compatibility and offline precompilation](docs/compatibility.md).

## How do I bypass an extension?

Open `/compile`, choose **Bypass** next to a file, then run `/reload`. **Restore** removes a bypass. The menu saves exact paths in `pi-rust-compile.json` in your pi agent directory.

For one run, use `native` to skip the JavaScript optimizer or `off` to skip both paths:

```sh
pi --compile=native
pi --compile=off
pi --compile=on --compile-bypass=tools.ts,clock.js
```

Or set defaults in your shell:

```sh
export PI_COMPILE=on
export PI_COMPILE_BYPASS=tools.ts,clock.js
```

Flags override the corresponding environment variables. Temporary bypasses accept filenames or full paths and add to saved exclusions.

## Does this replace QuickJS?

No. Pi selects the files and calls each factory in registration order. Bun builds the code but does not run the extensions. Pi still provides the runtime and SDK bindings. If the worker is unavailable or fails verification, pi imports the original files.

[TypeScript example](examples/short.ts) · [Rust releases](https://github.com/yannelli/pi-rust-compile/releases) · [MIT license](LICENSE)
