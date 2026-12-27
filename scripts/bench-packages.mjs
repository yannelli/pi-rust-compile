// Installs and runs the specified npm extensions in disposable pi profiles.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createProfile, startup } from "./profile.mjs";

const [runtime, count, ...packages] = process.argv.slice(2);
const rounds = Number(count);
if (!["quickjs", "node"].includes(runtime) || !Number.isInteger(rounds) || rounds < 1 || !packages.length) {
    throw new Error("Usage: node scripts/bench-packages.mjs <quickjs|node> <rounds> <package@version>...");
}

async function measure(names) {
    const profile = createProfile();
    try {
        for (const name of names) {
            execFileSync("pi", ["install", "npm:" + name, "--no-approve"], {
                cwd: profile.root,
                env: {
                    PATH: process.env.PATH, HOME: profile.root, PI_CODING_AGENT_DIR: profile.agent,
                    npm_config_ignore_scripts: "true", npm_config_audit: "false", npm_config_fund: "false",
                },
                timeout: 60000,
            });
        }
        const modes = runtime === "quickjs" ? ["off", "on", "full"] : ["off", "on"];
        const times = new Map(modes.map(mode => [mode, []]));
        let expected;
        for (let round = 0; round <= rounds; round++) {
            for (const mode of round % 2 ? [...modes].reverse() : modes) {
                const { commands, ms } = await startup(profile, "pi", runtime, mode);
                const registered = commands.map(c => c.name).sort();
                expected ??= registered;
                assert.deepEqual(registered, expected, `Commands changed with --compile=${mode}`);
                if (round) times.get(mode).push(ms);
            }
        }
        const medians = {};
        for (const [mode, samples] of times) {
            medians[mode] = samples.sort((a, b) => a - b)[Math.floor(samples.length / 2)];
        }
        console.log({ names, runtime, rounds, medianMs: medians, commands: expected.length });
    } finally {
        profile.close();
    }
}

for (const name of packages) await measure([name]);
if (packages.length > 1) await measure(packages);
