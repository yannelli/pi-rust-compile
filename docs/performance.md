# Extension performance

Measured on Linux ARM64 (Neoverse V3) with pi-rust 0.13.34. Startup and callback times are separate measurements. Smaller output does not establish a speedup.

## npm packages

All four packages together started **62 ms faster on QuickJS** and **145 ms faster on Node** with a warm cache. The compiler followed 459 inputs across five entry points, including the 7,159,923-byte CommonJS implementation behind the Lens loader. Voice’s 42-byte entry re-exports a module that leads to 68 build inputs.

### Warm startup

Median `createAgentSessionRuntime` in milliseconds over seven measured launches per mode. Stock means the compiler package was absent, not just disabled. Compiled means `--compile=on` with the [release-mode worker at eef5812](https://github.com/yannelli/pi-rust-compile/commit/eef5812), Bun 1.5.0 on PATH and Node 24.19.0 for the Node runs.

| Package | Build inputs | QuickJS stock | QuickJS compiled | Node stock | Node compiled |
| --- | ---: | ---: | ---: | ---: | ---: |
| @earendil-works/pi-voice 0.2.0 | 68 | 81 | 91 | 340 | 348 |
| pi-lens 4.9.0 | 4 | 350 | 331 | 419 | 396 |
| @gotgenes/pi-permission-system 58.1.0 | 362 | 147 | 132 | 453 | 363 |
| pi-open-tui 0.5.1 | 25 | 91 | 95 | 340 | 333 |
| **All four** | **459** | **424** | **362** | **594** | **449** |

The combined improvement was 14.6% on QuickJS and 24.4% on Node. Individual results include the worker’s fixed startup and cache verification cost. Voice alone was slower on both engines. Open TUI was 4 ms slower on QuickJS and 7 ms faster on Node. Small differences can fall within normal run-to-run variation.

### First launch

One observation per profile in milliseconds, before the measured rounds. Stock ran first. The compiled launch included the initial graph build using the same installed packages and profile, so some host and filesystem caches could already be warm. Neither timing includes package installation or downloading the Rust worker.

| Package | QuickJS stock | QuickJS compiled | Node stock | Node compiled |
| --- | ---: | ---: | ---: | ---: |
| Voice | 86 | 115 | 355 | 392 |
| Lens | 429 | 552 | 433 | 605 |
| Permission System | 146 | 175 | 487 | 403 |
| Open TUI | 90 | 115 | 351 | 353 |
| All four | 512 | 567 | 654 | 649 |

The test verifies cache hits for every entry after the first compiled launch. It compares command names over RPC, excluding `/compile`. The combined profile returned the same 31 names in both modes. It does not measure provider calls, audio capture, permission decisions, Lens tools or TUI rendering.

To repeat the comparison with installed npm packages, use a release build of the worker. The script installs the specified packages in disposable profiles, warms up each mode and reverses mode order between rounds. It executes the extensions as the current user.

```sh
cargo build --release --locked
node scripts/bench-packages.mjs quickjs 7 @earendil-works/pi-voice@0.2.0 pi-lens@4.9.0 @gotgenes/pi-permission-system@58.1.0 pi-open-tui@0.5.1
node scripts/bench-packages.mjs node 7 @earendil-works/pi-voice@0.2.0 pi-lens@4.9.0 @gotgenes/pi-permission-system@58.1.0 pi-open-tui@0.5.1
```

## Compiler coverage

The [pi-rust extension fixtures](https://github.com/yannelli/pi-rust/tree/d50e0a73381657798e0ea70773051cd681fb02c5/crates/pi-coding-agent/tests/fixtures/extensions) contain 21 TypeScript entries (`*.ts` and `*/index.ts`). The v0.2.0 CLI classified one as native and 20 as original. The new CLI classified one as native and 20 as optimized. The 20 JavaScript outputs totaled 41,872 bytes from 89,389 source bytes. This was a compile check, not an execution test of those extensions.

## Tool checks

Median elapsed time for 10,000 sequential `tool_call` callbacks in Node 24.19.0, alternating `read` and `edit`. The handler blocks everything except `read`. Each sample checks that exactly 5,000 calls were blocked.

| Handler | Time |
| --- | ---: |
| v0.2.0 native (worker request per call) | 108.90 ms |
| Native with precomputed branches | 1.01 ms |
| Original JavaScript | 0.72 ms |

The new path avoids 10,000 worker requests. Plain JavaScript was still faster on this test. Substring checks and handlers that interpolate their inputs do not qualify for this optimization. The benchmark excludes startup, model calls and UI work.

## Synthetic QuickJS startup

The following fixture results used [e05d58b](https://github.com/yannelli/pi-rust-compile/commit/e05d58b), before asynchronous hooks became opt-in. The imported fixture used what is now `full` mode.

`createAgentSessionRuntime` in milliseconds with the verified worker already installed. The first pair is a single observation before warming the module cache. The last pair gives medians for 11 more launches per mode. Lower is faster.

| TypeScript entries | First on | First off | Warm on | Warm off |
| --- | ---: | ---: | ---: | ---: |
| 1 native command | 80 | 73 | 79 | 72 |
| 128 native commands | 175 | 171 | 175 | 171 |
| 32 stateful commands | 89 | 81 | 88 | 81 |
| 8 commands importing `node:path` | 91 | 74 | 89 | 74 |
| 8 large files with unused helpers | 100 | 90 | 85 | 89 |

The large fixture deliberately favors dead-code removal: each file uses one of 1,500 helper functions. It saved 4 ms warm but cost 10 ms on the first run. The smaller fixtures took 4–15 ms longer warm. Worker verification and startup have a fixed cost. QuickJS also starts a loader thread when a file needs module hooks. Use `--compile=native` to skip JS optimization or `--compile=off` to skip the worker entirely.

## Reproduce

```sh
cargo build --release --locked
node scripts/bench.mjs /path/to/pi 11 quickjs
node scripts/bench-handlers.mjs
```

The startup script uses a temporary offline profile, alternates the order of the two modes and verifies command registration over RPC. Pass `node` instead of `quickjs` to switch engines. The handler script runs one warmup and 11 measured batches. To compare with [v0.2.0](https://github.com/yannelli/pi-rust-compile/commit/a8de4aa), copy `scripts/bench-handlers.mjs` into that checkout’s `scripts/` directory and run it against that checkout’s release build.
