# pi-rust extension startup

Median `createAgentSessionRuntime` time in milliseconds, from pi's `PI_TIMING` output. Each cell compares compilation **on / off** in the same optimized build. Lower is faster.

| TypeScript files | Run 1 | Run 2 |
| --- | ---: | ---: |
| 1 compatible | 102 / 102 | 133 / 149 |
| 32 compatible | 109 / 111 | 190 / 193 |
| 128 compatible | 219 / 234 | 321 / 326 |
| 32 unsupported | 104 / 104 | 163 / 181 |

These are synthetic startup measurements on one Apple Silicon Mac during development. Each run alternated modes for 15 samples per mode after warmup. Run 1 used a package manifest. Run 2 used the final manifest-free install layout. Other builds were running on the machine. The difference between runs is larger than many of the differences within runs. The unsupported case runs the same JavaScript either way.

The 128-file case saved 5–15 ms in these runs. This does not establish a speedup for a particular profile, lower memory use, or faster turns. Callbacks still cross pi's host bridge.

## Reproduce

With a release build of pi-rust that includes the compiler:

```sh
node scripts/bench.mjs /path/to/pi 15
```

The script creates a temporary offline profile, registers one slash command per file, checks the command count over RPC, and removes the profile. It never sends a prompt. Node is only needed for this benchmark.
