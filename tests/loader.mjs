import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { localInstall } from "../scripts/local-install.mjs";

process.env.PI_OFFLINE = "1";

async function fixture(t) {
    const agentDir = mkdtempSync(join(tmpdir(), "pi-loader-"));
    const { binary, loader, pkg } = localInstall(agentDir);
    const { default: activate, loadExtensions } = await import(pathToFileURL(loader));
    const commands = new Map(), events = new Map(), tools = new Map();
    const pi = {
        registerCommand: (name, command) => commands.set(name, command),
        registerFlag() {},
        registerTool: tool => tools.set(tool.name, tool),
        on: (event, fn) => events.set(event, fn),
    };
    const load = (paths, flags = {}) => loadExtensions(paths, { agentDir, flags });
    t.after(async () => {
        await events.get("session_shutdown")?.();
        rmSync(agentDir, { recursive: true, force: true });
    });
    return { agentDir, binary, pkg, load, activate: () => activate(pi), pi, commands, events, tools };
}

test("worker handles concurrent calls, trust batches, flags and the menu", async t => {
    const { agentDir, load, activate, pi, commands, tools, events } = await fixture(t);
    const file = join(agentDir, "demo.ts");
    const other = join(agentDir, "skip.js");
    const source = `export default function (pi) {
        pi.registerCommand("greet",{handler: (args, ctx) => ctx.ui.notify(args)});
        pi.on("input", e => ({ action:"transform", text:e.text }));
        pi.registerTool({name:"hello",description:"Hello",parameters:{type:"object",properties:{}},
            execute() {return {content:[{type:"text",text:"ok"}]};}});
    }`;
    writeFileSync(file, source);
    writeFileSync(other, source);
    const batch = await load([file], { compile: "on", "compile-bypass": "skip.js" });
    activate();
    batch.get(file)(pi);
    assert.equal((await load([other])).size, 0);
    const inputs = ["用户", "a\nb", "🍊".repeat(40000)];
    const results = await Promise.all(inputs.map(text => events.get("input")({ text })));
    assert.deepEqual(results.map(x => x.text), inputs);
    const tool = tools.get("hello");
    (await tool.execute()).content.pop();
    assert.equal((await tool.execute()).content[0].text, "ok");
    const notices = [];
    const ctx = { ui: {
        notify: text => notices.push(text),
        select: (title, choices) => {
            assert.equal(title, "Compile · 1/2 native");
            assert.match(choices[2], /Bypassed/);
            if (choices[1].startsWith("Bypass")) return choices[1];
        },
    } };
    await commands.get("greet").handler("hello", ctx);
    assert.equal(notices[0], "hello");
    await commands.get("compile").handler("", ctx);
    const settings = JSON.parse(readFileSync(join(agentDir, "pi-rust-compile.json")));
    assert.deepEqual(settings.bypass, [file]);
});

test("disabled mode avoids worker downloads and corrupt binaries never run", async t => {
    const { binary, load, activate, commands } = await fixture(t);
    writeFileSync(binary, "not a worker");
    assert.equal(await load(["test.js"], { compile: "off" }), undefined);
    activate();
    assert.equal(commands.get("compile").description, "Manage native compilation");
    const second = await fixture(t);
    writeFileSync(second.binary, "not a worker");
    assert.equal(await second.load(["test.js"], { compile: "on" }), undefined);
    second.activate();
    const messages = [];
    await second.commands.get("compile").handler("", { ui: { notify: message => messages.push(message) } });
    assert.match(messages[0], /not cached/);
});

test("missing binary downloads once and verifies the pinned bytes", async t => {
    const { binary, pkg, agentDir } = await fixture(t);
    const { workerBinary } = await import(pathToFileURL(join(pkg, "runtime/binary.mjs")));
    const bytes = readFileSync(binary);
    rmSync(binary);
    const offline = process.env.PI_OFFLINE;
    delete process.env.PI_OFFLINE;
    t.after(() => { if (offline !== undefined) process.env.PI_OFFLINE = offline; });
    const fetch = t.mock.method(globalThis, "fetch", async () => new Response("wrong"));
    await assert.rejects(workerBinary(agentDir), /checksum mismatch/);
    fetch.mock.mockImplementation(async () => new Response(bytes));
    assert.equal(await workerBinary(agentDir), binary);
    assert.equal(await workerBinary(agentDir), binary);
    assert.equal(fetch.mock.callCount(), 2);
});
