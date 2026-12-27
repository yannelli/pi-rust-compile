![pi-rust-compile — native JavaScript and TypeScript extensions for pi-rust](docs/cover.jpg)

# pi-rust-compile

A Rust compiler for [pi-rust](https://github.com/yannelli/pi-rust) extensions. It generates native ARM64 or x86-64 code for simple handlers and optimizes whole JavaScript and TypeScript entry files for QuickJS or Node.

## Install

```sh
pi install git:yannelli/pi-rust-compile
```

Start pi again and open **`/compile`**. Compilation is on by default. On first use, the extension downloads its Rust worker and verifies it against the SHA-256 pinned in the installed package. No Node.js or Cargo required.

**Requires a build that includes [pi-rust #585](https://github.com/yannelli/pi-rust/pull/585).** Install it as a user package. Older pi builds and project installs leave extensions unchanged.

## Which extensions compile?

| Status in `/compile` | What runs |
| --- | --- |
| Native | Machine code in the Rust worker. Constant results and simple equality checks run without a per-call worker request. |
| Optimized | Compiled JavaScript in pi’s own runtime, including state, imports and async callbacks. |
| Original | The unchanged module on your configured JavaScript runtime. |
| Bypassed | A file you excluded. |
| Off | Compilation is disabled. |

The compiler strips TypeScript, folds constants, removes unused code and shortens local names. If that makes the whole extension eligible for native code, it uses the native path. Otherwise, it caches the optimized JavaScript. [Check the supported syntax](docs/compatibility.md).

**QuickJS** optimizes self-contained factories by default. Files that need module hooks, including those with runtime imports, stay on pi’s normal loader. Use `pi --compile=full` to optimize their entries too. This can slow startup because the hook affects every dependency in the session. **Node** uses full optimization by default when synchronous hooks are available. [See package benchmarks](docs/performance.md#npm-packages).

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

No. Pi selects the files and calls each factory in registration order. Optimized modules keep pi’s runtime and dependency resolver. They are not standalone executables. If the worker is unavailable or fails verification, pi imports the original files.

[TypeScript example](examples/short.ts) · [Rust releases](https://github.com/yannelli/pi-rust-compile/releases) · [MIT license](LICENSE)
