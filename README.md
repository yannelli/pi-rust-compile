![pi-rust-compile — native JavaScript and TypeScript extensions for pi-rust](docs/cover.jpg)

# pi-rust-compile

A Rust compiler for [pi-rust](https://github.com/yannelli/pi-rust) extensions. It turns compatible JavaScript and TypeScript handlers into native ARM64 or x86-64 machine code at load time. If any part of a file is unsupported, pi loads the original file instead.

## Install

```sh
pi install git:yannelli/pi-rust-compile
```

Start pi again and open **`/compile`**. Compilation is on by default. On first use, the extension downloads its Rust worker and verifies it against the SHA-256 pinned in the installed package. No Node.js or Cargo required.

**Requires a build that includes [pi-rust #585](https://github.com/yannelli/pi-rust/pull/585).** Install it as a user package. Older pi builds and project installs leave extensions unchanged.

## Which extensions compile?

| Status in `/compile` | What runs |
| --- | --- |
| Native | In-memory machine code. pi doesn't import the source file. |
| Original | The unchanged module on your configured JavaScript runtime. |
| Bypassed | A file you excluded. |
| Off | Compilation is disabled. |

The compiler supports simple **event handlers, slash commands, and tools**. Examples include input transforms, tool-name checks, notifications, and text results built from required string arguments. [See a TypeScript example](examples/short.ts) or [check the supported syntax](docs/compatibility.md).

## How do I bypass an extension?

Open `/compile`, choose **Bypass** next to a file, then run `/reload`. **Restore** removes a bypass. The menu saves exact paths in `pi-rust-compile.json` in your pi agent directory.

For one run:

```sh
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

No. Pi passes selected files to an extension loader before importing them. A separate Rust process compiles compatible handlers and runs their machine code. The extension registers them through pi’s normal API. The original file never loads into QuickJS or Node unless the loader declines it.

Only the worker executable is cached. Generated code lives in memory until reload or shutdown. If the worker is missing or fails verification, pi loads the original files instead.

[Startup measurements](docs/performance.md) · [Rust releases](https://github.com/yannelli/pi-rust-compile/releases) · [MIT license](LICENSE)
