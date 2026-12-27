// Measure a pure tool gate without pi startup, model calls or UI work.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { localInstall } from "./local-install.mjs";

process.env.PI_OFFLINE = "1";
const agentDir = mkdtempSync(join(tmpdir(), "pi-compile-gate-"));
const events = new Map();
const pi = {
    on: (name, callback) => events.set(name, callback),
    registerFlag() {},
    registerCommand() {},
};

async function measure(run) {
    const samples = [];
    const inputs = [{ toolName: "read" }, { toolName: "edit" }];
    for (let i = 0; i <= 11; i++) {
        const start = performance.now();
        let blocked = 0;
        for (let j = 0; j < 10000; j++) {
            if ((await run(inputs[j % 2]))?.block) blocked++;
        }
        if (i) samples.push(performance.now() - start);
        assert.equal(blocked, 5000);
    }
    return samples.sort((a, b) => a - b)[5];
}

try {
    const { loader } = localInstall(agentDir);
    const { default: activate, loadExtensions } = await import(pathToFileURL(loader));
    const path = join(agentDir, "gate.mjs");
    writeFileSync(path, `export default function install(pi) {
        pi.on("tool_call", e => {
            if (e.toolName !== "read") return { block: true, reason: "Read only" };
        });
    }`);
    const batch = await loadExtensions([path], { agentDir, flags: { compile: "on" } });
    activate(pi);
    await batch.get(path)(pi);
    const compiled = events.get("tool_call");
    const { default: original } = await import(pathToFileURL(path));
    original(pi);
    const js = events.get("tool_call");
    console.log({ compiledMs: await measure(compiled), originalMs: await measure(js) });
} finally {
    await events.get("session_shutdown")?.();
    rmSync(agentDir, { recursive: true, force: true });
}
