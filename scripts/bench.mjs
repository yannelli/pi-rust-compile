// Run with an optimized pi-rust build that includes compiler support. No prompts or provider calls.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, copyFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const pi = process.argv[2] ?? "pi";
const rounds = Number(process.argv[3] ?? 11);
const root = mkdtempSync(join(tmpdir(), "pi-compile-bench-"));
const agent = join(root, "agent");
const pkg = join(agent, "git/github.com/yannelli/pi-rust-compile");
const files = join(agent, "extensions");
const env = { PATH: process.env.PATH, HOME: root, PI_CODING_AGENT_DIR: agent, PI_TIMING: "1", PI_OFFLINE: "1" };
const median = values => values.sort((a,b) => a-b)[Math.floor(values.length/2)];

async function run(mode, expected) {
    const child = spawn(pi, ["--mode", "rpc", "--no-session", "--extension-runtime", "quickjs", "--compile=" + mode], {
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
    const count = commands?.filter(c => c.name.startsWith("bench-")).length;
    if (status !== 0 || !commands?.some(c => c.name === "compile" && c.description === "Manage native compilation")
        || count !== expected) {
        throw new Error(JSON.stringify({mode, expected, count, status, stderr:stderr.slice(0,500)}));
    }
    const ms = stderr.match(/createAgentSessionRuntime: (\d+)ms/);
    if (!ms) throw new Error(stderr);
    return Number(ms[1]);
}

try {
    mkdirSync(join(pkg,"extensions"), {recursive:true});
    mkdirSync(files, {recursive:true});
    copyFileSync(fileURLToPath(new URL("../extensions/activate.js",import.meta.url)),join(pkg,"extensions/activate.js"));
    writeFileSync(join(agent,"settings.json"),JSON.stringify({packages:["git:yannelli/pi-rust-compile"]}));
    writeFileSync(join(agent,"models.json"), JSON.stringify({providers:{
        local:{baseUrl:"http://127.0.0.1:1",api:"openai-completions",apiKey:"offline",models:[{id:"tiny",name:"Tiny",contextWindow:16000,maxTokens:1024}]}
    }}));
    for (const [count, eligible] of [[1,true],[32,true],[128,true],[32,false]]) {
        rmSync(files, {recursive:true});
        mkdirSync(files);
        for(let i=0;i<count;i++) {
            const handler = eligible ? 'ctx.ui.notify(args)' : 'ctx.ui.notify(args.trim())';
            writeFileSync(join(files, i+".ts"), `export default function(pi: any) {
                pi.registerCommand("bench-${i}",{description:"Fixture", handler(args,ctx){${handler}}});
            }`);
        }
        const times = { on: [], off: [] };
        for(let i=0; i<=rounds; i++) {
            for(const mode of i%2 ? ["off","on"] : ["on","off"]) {
                const time = await run(mode, count);
                if (i) times[mode].push(time);
            }
        }
        console.log({count, eligible, rounds, onMs:median(times.on), offMs:median(times.off)});
    }
} finally {
    rmSync(root, {recursive:true, force:true});
}
