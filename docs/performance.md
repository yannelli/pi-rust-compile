# Extension startup

Median `createAgentSessionRuntime` time for a cached Rust worker on Apple Silicon. Lower is faster.

| TypeScript files | On | Off |
| --- | ---: | ---: |
| 1 compatible | 109 ms | 102 ms |
| 32 compatible | 134 ms | 129 ms |
| 128 compatible | 253 ms | 287 ms |
| 32 unsupported | 135 ms | 125 ms |

The 128-file fixture saved 34 ms. The other three took 5–10 ms longer with compilation enabled. Starting and verifying a worker has a fixed cost. Handlers with variable inputs also cross a process boundary at run time. These results do not establish faster turns or lower memory use.

This run used [pi-rust 6e782001](https://github.com/yannelli/pi-rust/commit/6e7820019c970d325db2f879399800aa3bdf78cb) with release optimizations, LTO off and 16 codegen units. It used [the extension at 4c85975](https://github.com/yannelli/pi-rust-compile/commit/4c85975), QuickJS and 11 samples per mode. Other workspace tests ran concurrently.

## Reproduce

Use a release build of pi-rust with [extension loaders](https://github.com/yannelli/pi-rust/pull/585):

```sh
cargo build --release --locked
node scripts/bench.mjs /path/to/pi 11
```

The script creates a temporary offline profile with the local release worker already cached. It alternates compilation on and off, verifies slash command registration over RPC and reports median `createAgentSessionRuntime` times in milliseconds after warmup. It never sends a prompt. It does not measure first download, memory use or per-handler calls.
