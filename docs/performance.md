# Extension performance

Measured on Linux ARM64 (Neoverse V3) with pi-rust 0.13.34. Startup and callback times are separate measurements. Smaller output does not establish a speedup.

## npm packages

Median `createAgentSessionRuntime` times in milliseconds with the [release worker at ded19fb](https://github.com/yannelli/pi-rust-compile/commit/ded19fb). Each row used a separate profile with the compiler installed. The last row loaded all four packages together. QuickJS used seven launches per mode and Node 24.19.0 used five. The npm installs were not timed.

| Package | QuickJS off | QuickJS on | QuickJS full | Node off | Node on |
| --- | ---: | ---: | ---: | ---: | ---: |
| @earendil-works/pi-voice 0.2.0 | 85 | 92 | 129 | 364 | 355 |
| pi-lens 4.9.0 | 345 | 352 | 356 | 426 | 423 |
| @gotgenes/pi-permission-system 58.1.0 | 136 | 143 | 1,104 | 452 | 455 |
| pi-open-tui 0.5.1 | 84 | 92 | 268 | 364 | 372 |
| All four | 433 | 444 | 1,567 | 632 | 642 |

**For these four packages alone, leave compilation off.** All five entry files need imports. None qualify for native compilation. QuickJS `on` lets pi load their original modules but still pays for starting the compiler. In `full` mode QuickJS routes the whole dependency graph through asynchronous hooks. Node uses synchronous hooks in both `on` and `full`; the small Node differences are within the observed run-to-run variation.

The full optimizer reduced Voice’s 42-byte re-export to 36 bytes. Lens’s entry and build guard went from 3,219 bytes to 919 bytes combined. Its 6.9 MiB `core.cjs` stayed unchanged. The permission system entry went from 21,893 bytes to 7,722 and Open TUI’s from 16,559 to 7,676. Their imported files stayed with pi.

Every mode returned the same command names over RPC. These tests did not record audio, run permission checks, exercise Lens tools or render the TUI.

To repeat the comparison with installed npm packages, use a release build of the worker. The script installs the specified packages in disposable profiles, warms up each mode and reverses mode order between rounds. It executes the extensions as the current user.

```sh
cargo build --release --locked
node scripts/bench-packages.mjs quickjs 7 @earendil-works/pi-voice@0.2.0 pi-lens@4.9.0 @gotgenes/pi-permission-system@58.1.0 pi-open-tui@0.5.1
node scripts/bench-packages.mjs node 5 @earendil-works/pi-voice@0.2.0 pi-lens@4.9.0 @gotgenes/pi-permission-system@58.1.0 pi-open-tui@0.5.1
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
