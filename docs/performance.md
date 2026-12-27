# Extension startup

The compiler now runs in a separate process. Measurements from the earlier build with the compiler linked into pi do not apply to this version.

## Reproduce

Use a release build of pi-rust with [extension loaders](https://github.com/yannelli/pi-rust/pull/585):

```sh
cargo build --release --locked
node scripts/bench.mjs /path/to/pi 15
```

The script creates a temporary offline profile with the local release worker already cached. It alternates compilation on and off, verifies slash command registration over RPC and reports median `createAgentSessionRuntime` times in milliseconds after warmup. It never sends a prompt. It does not measure first download, memory use or per-handler calls.
