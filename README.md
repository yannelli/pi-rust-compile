![pi-rust-compile — native JavaScript and TypeScript extensions for pi-rust](docs/cover.jpg)

# pi-rust-compile

A Rust compiler for [pi-rust](https://github.com/yannelli/pi-rust) extensions. It turns compatible JavaScript and TypeScript handlers into native ARM64 or x86-64 machine code at load time. If any part of a file is unsupported, pi loads the original file instead.

## Install

```sh
pi install git:yannelli/pi-rust-compile
```

Start pi again and open **`/compile`**. Compilation is on by default. No Node.js, Cargo, separate compiler download, or changes to your extensions.

**Requires a pi-rust build with [compiler support](https://github.com/yannelli/pi-rust/pulls?q=is%3Apr+author%3Ayannelli+head%3Afeat%2Fnative-compiler).** On older builds, `/compile` reports that the loader is missing and leaves extensions unchanged.

## Which extensions compile?

| Status in `/compile` | What runs |
| --- | --- |
| Native | In-memory machine code. pi doesn't import the source file. |
| Original | The unchanged module on your configured JavaScript runtime. |
| Bypassed | A file you excluded. |
| Off | Compilation is disabled. |

The first release supports simple **event handlers, slash commands, and tools**. Examples include input transforms, tool-name checks, notifications, and text results built from required string arguments. [See a TypeScript example](examples/short.ts) or [check the supported syntax](docs/compatibility.md).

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

No. The compiled handlers run inside pi's Rust process. Pi still uses its existing bridge for registration, event order, and UI calls. Other extensions keep using QuickJS or Node. Native code lives only for the session and is rebuilt on reload. No executable cache is written to disk.

[Startup measurements](docs/performance.md) · [Rust releases](https://github.com/yannelli/pi-rust-compile/releases) · [MIT license](LICENSE)
