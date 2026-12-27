// Installs and runs the specified npm extensions in disposable pi profiles.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { createProfile, startup } from "./profile.mjs";

const [runtime, count, ...packages] = process.argv.slice(2);
const rounds = Number(count);
if (!["quickjs", "node"].includes(runtime) || !Number.isInteger(rounds) || rounds < 1 || !packages.length) {
    throw new Error("Usage: node scripts/bench-packages.mjs <quickjs|node> <rounds> <package@version>...");
}

function checkBundles({ agent, binary }, names) {
    const entries = names.flatMap(name => {
        const root = join(agent, "npm/node_modules", name.replace(/([^/])@[^/]+$/, "$1"));
        const manifest = JSON.parse(readFileSync(join(root, "package.json")));
        return manifest.pi.extensions.map(entry => join(root, entry));
    });
    const output = execFileSync(binary, ["--precompile", agent, ...entries], { encoding: "utf8" });
    const bundles = output.trim().split("\n").map(line => JSON.parse(line));
    assert.equal(bundles.length, entries.length);
    const graphs = new Map();
    for (const bundle of bundles) {
        assert.equal(bundle.cached, true, "The timed run did not populate the graph cache: " + bundle.path);
        graphs.set(dirname(bundle.bundle), bundle.inputs);
    }
    return [...graphs.values()].reduce((sum, n) => sum + n, 0);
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
        const settingsFile = join(profile.agent, "settings.json");
        const enabled = JSON.parse(readFileSync(settingsFile));
        const packages = enabled.packages.filter(p => p !== "git:yannelli/pi-rust-compile");
        const modes = ["stock", "on"];
        const firstMs = {};
        let inputs;
        const times = new Map(modes.map(mode => [mode, []]));
        let expected;
        for (let round = 0; round <= rounds; round++) {
            for (const mode of round % 2 ? [...modes].reverse() : modes) {
                writeFileSync(settingsFile, JSON.stringify(mode === "stock" ? { ...enabled, packages } : enabled));
                const { commands, ms } = await startup(profile, "pi", runtime, mode);
                const registered = commands.map(c => c.name).filter(name => name !== "compile").sort();
                expected ??= registered;
                assert.deepEqual(registered, expected, `Commands changed with --compile=${mode}`);
                if (round) times.get(mode).push(ms);
                else {
                    firstMs[mode] = ms;
                    if (mode === "on") inputs = checkBundles(profile, names);
                }
            }
        }
        const medians = {};
        for (const [mode, samples] of times) {
            medians[mode] = samples.sort((a, b) => a - b)[Math.floor(samples.length / 2)];
        }
        console.log({ names, runtime, inputs, rounds, firstMs, medianMs: medians, commands: expected.length });
    } finally {
        profile.close();
    }
}

for (const name of packages) await measure([name]);
if (packages.length > 1) await measure(packages);
