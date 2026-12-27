// No prompts or provider calls. Compare fresh pi processes using the same offline profile.
import assert from "node:assert/strict";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { createProfile, startup } from "./profile.mjs";

const pi = process.argv[2] ?? "pi";
const rounds = Number(process.argv[3] ?? 11);
const runtime = process.argv[4] ?? "quickjs";
const median = values => values.sort((a, b) => a - b)[Math.floor(values.length / 2)];

function fixture(kind, i) {
    if (kind === "native") return `export default function(pi: any) {
        pi.registerCommand("bench-${i}", {description: "Fixture", handler(args, ctx) {ctx.ui.notify(args)}});
    }`;
    let prelude = "";
    let label = "args.trim()";
    if (kind === "large") {
        prelude = Array.from({ length: 1500 }, (_, j) =>
            `function format${j}(input: string) { return input.trim().toUpperCase() + "${j}"; }`).join("\n");
        label = "format0(args)";
    } else if (kind === "imported") {
        prelude = 'import { basename } from "node:path";';
        label = "basename(args)";
    }
    return `${prelude}
        export default function install(pi: any) {
            let calls = 0;
            pi.registerCommand("bench-${i}", {description: "Fixture", async handler(args: string, ctx: any) {
                const label = ${label};
                ctx.ui.notify(label + ++calls);
            }});
        }`;
}

const profile = createProfile();
try {
    for (const [count, kind] of [[1, "native"], [128, "native"], [32, "stateful"], [8, "imported"], [8, "large"]]) {
        rmSync(profile.files, { recursive: true });
        mkdirSync(profile.files);
        for (let i = 0; i < count; i++) {
            writeFileSync(join(profile.files, i + ".ts"), fixture(kind, i));
        }
        const times = { on: [], off: [] };
        const cold = {};
        for (let i = 0; i <= rounds; i++) {
            for (const mode of i % 2 ? ["off", "on"] : ["on", "off"]) {
                const { commands, ms, stderr } = await startup(profile, pi, runtime, mode);
                assert.equal(commands.filter(c => c.name.startsWith("bench-")).length, count, stderr);
                if (i) times[mode].push(ms);
                else cold[mode] = ms;
            }
        }
        console.log({ count, kind, rounds, cold, onMs: median(times.on), offMs: median(times.off) });
    }
} finally {
    profile.close();
}
