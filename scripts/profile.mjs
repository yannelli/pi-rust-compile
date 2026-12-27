import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { mkdirSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { localInstall } from "./local-install.mjs";

export function createProfile() {
    const root = mkdtempSync(join(tmpdir(), "pi-compile-"));
    const agent = join(root, "agent");
    const files = join(agent, "extensions");
    const { binary } = localInstall(agent);
    mkdirSync(files, { recursive: true });
    writeFileSync(join(agent, "models.json"), JSON.stringify({ providers: {
        local: { baseUrl: "http://127.0.0.1:1", api: "openai-completions", apiKey: "offline",
            models: [{ id: "tiny", name: "Tiny", contextWindow: 16000, maxTokens: 1024 }] },
    } }));
    return { root, agent, files, binary, close: () => rmSync(root, { recursive: true, force: true }) };
}

export async function startup({ root, agent }, pi, runtime, mode) {
    const env = { PATH: process.env.PATH, HOME: root, PI_CODING_AGENT_DIR: agent, PI_TIMING: "1", PI_OFFLINE: "1" };
    const args = ["--mode", "rpc", "--no-session", "--extension-runtime", runtime];
    if (mode !== "stock") args.push("--compile=" + mode);
    const child = spawn(pi, args, {
        cwd: root, env, timeout: 15000
    });
    const closed = once(child, "close");
    let stderr = "";
    child.stderr.on("data", chunk => { stderr += chunk; });
    let commands;
    child.stdin.write('{"type":"get_commands"}\n');
    for await (const line of createInterface({input:child.stdout})) {
        const message = JSON.parse(line);
        if (message.command === "get_commands") {
            commands = message.data?.commands;
            child.stdin.end();
        }
    }
    const [status] = await closed;
    const compiler = commands?.find(c => c.name === "compile");
    const valid = mode === "stock" ? !compiler : compiler?.description === "Manage extension compilation";
    if (status !== 0 || !commands || !valid) {
        throw new Error(JSON.stringify({ runtime, mode, status, stderr }));
    }
    const ms = stderr.match(/createAgentSessionRuntime: (\d+)ms/);
    if (!ms) throw new Error(stderr);
    return { commands, ms: Number(ms[1]), stderr };
}
