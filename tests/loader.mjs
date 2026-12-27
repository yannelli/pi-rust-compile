import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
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
    (await tool.execute()).content[0].text = "changed";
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

test("native equality branches dispatch without a live worker and return fresh objects", async t => {
    const { agentDir, load, activate, events, pi } = await fixture(t);
    const file = join(agentDir, "gate.ts");
    writeFileSync(file, `export default function(pi) {
        pi.on("tool_call", (e, ctx) => {
            if (e.toolName === "") return;
            if (e.toolName !== "read") {
                ctx.ui.notify("Blocked");
                return {block:true, reason:"Read only"};
            }
            return {block:false};
        });
        pi.on("tool_result", e => {
            if (e.toolName === "read") return {text:"ok"};
            return {text:e.toolName};
        });
        pi.on("input", e => {
            if (e.text.startsWith("/")) return {action:"handled"};
        });
    }`);
    const batch = await load([file]);
    activate();
    batch.get(file)(pi);
    assert.deepEqual(await events.get("tool_result")({ toolName: "write" }), { text: "write" });
    assert.equal(await events.get("input")({ text: "/go" }).then(r => r.action), "handled");
    await events.get("session_shutdown")();
    const notices = [];
    const run = toolName => events.get("tool_call")({ toolName }, { ui: { notify: s => notices.push(s) } });
    assert.equal(await run(""), undefined);
    assert.deepEqual(await run("read"), { block: false });
    (await run("edit")).block = false;
    assert.deepEqual(await run("__proto__"), { block: true, reason: "Read only" });
    assert.deepEqual(notices, ["Blocked", "Blocked"]);
    await assert.rejects(run(1), TypeError);
    await assert.rejects(events.get("tool_result")({ toolName: "edit" }), /stopped/);
    await assert.rejects(events.get("input")({ text: "/go" }), /stopped/);
});

test("optimized modules run in order at the original URL with live imports and async state", async t => {
    const { agentDir, load, activate, commands, events, pi } = await fixture(t);
    const alias = join(agentDir, "alias");
    symlinkSync(agentDir, alias, "junction");
    const file = join(alias, "state #1.ts");
    const second = join(agentDir, "second.mjs");
    const helper = join(agentDir, "counter.mjs");
    writeFileSync(helper, "export let count = 0; export function increment() { count++; }");
    writeFileSync(file, `
        import { count, increment } from "./counter.mjs";
        enum Style { Upper, Lower }
        export default async function install(api: unknown) {
            let turns: number = 0;
            const { increment: init } = await import("./counter.mjs");
            init();
            for (const name of ["one", "two"]) {
                api.registerCommand(name, {
                    description: import.meta.url,
                    async handler(text: string) {
                        const style = ++turns % 2 ? Style.Upper : Style.Lower;
                        increment();
                        const value = style === Style.Upper ? text.toUpperCase() : text.toLowerCase();
                        return [await Promise.resolve(value), count, turns];
                    }
                });
            }
            api.on("input", e => e.text.trim());
        }
    `);
    writeFileSync(second, `
        import { count } from "./counter.mjs";
        export default pi => pi.registerCommand("count", { handler: () => count });
    `);
    const batch = await load([file], { compile: "full" });
    const later = await load([second]);
    activate();
    assert.equal(commands.has("one"), false);
    // Distinguish compiled output from a delayed import of the original TypeScript.
    writeFileSync(file, "throw Error('the loader read the original file')");
    await batch.get(file)(pi);
    await later.get(second)(pi);
    assert.equal(commands.get("one").description, pathToFileURL(realpathSync(file)).href);
    assert.deepEqual(await commands.get("one").handler("Pi"), ["PI", 2, 1]);
    assert.deepEqual(await commands.get("two").handler("Pi"), ["pi", 3, 2]);
    assert.equal(commands.get("count").handler(), 3);
    assert.equal(events.get("input")({ text: " 🍊 " }), "🍊");
    await commands.get("compile").handler("", { ui: { select(title, choices) {
        assert.equal(title, "Compile · 0 native · 2 optimized · 2 total");
        assert.match(choices[1], /Optimized/);
    } } });
});

test("native-only, bypassed and invalid entries are not optimized", async t => {
    for (const flags of [{ compile: "native" }, { "compile-bypass": "state.ts" }]) {
        const { agentDir, load, activate } = await fixture(t);
        const state = join(agentDir, "state.ts");
        const invalid = join(agentDir, "invalid.js");
        writeFileSync(state, "export default pi => { let n = 0; pi.on('input', () => ++n); }");
        writeFileSync(invalid, "export default (");
        assert.equal((await load([state, invalid], flags)).size, 0);
        activate();
        assert.throws(() => readFileSync(join(agentDir, "cache/pi-rust-compile/modules")), { code: "ENOENT" });
    }
});

test("standalone factories keep strict mode, names and local state", async t => {
    const { agentDir, load, activate, pi, events } = await fixture(t);
    const file = join(agentDir, "standalone.ts");
    writeFileSync(file, `
        function clean(text: string) { return text.trim(); }
        export default function (pi: any) {
            let n: number = 0;
            pi.on("input", e => [this, clean(e.text), ++n]);
        }
    `);
    const batch = await load([file]);
    activate();
    const install = batch.get(file);
    assert.equal(install.name, "default");
    assert.equal(events.has("input"), false);
    install(pi);
    const run = events.get("input");
    assert.deepEqual(run({ text: " test " }), [undefined, "test", 1]);
    assert.deepEqual(run({ text: " loop " }), [undefined, "loop", 2]);
});

test("a throwing optimized factory is never retried", async t => {
    const { agentDir, load, activate, pi } = await fixture(t);
    const file = join(agentDir, "bad.mjs");
    writeFileSync(file, 'export default pi => { pi.count++; throw Error("broken factory"); }');
    const batch = await load([file]);
    activate();
    pi.count = 0;
    await assert.rejects(async () => batch.get(file)(pi), /broken factory/);
    assert.equal(pi.count, 1);
});

test("disabled mode avoids worker downloads and corrupt binaries never run", async t => {
    const { binary, load, activate, commands } = await fixture(t);
    writeFileSync(binary, "not a worker");
    assert.equal(await load(["test.js"], { compile: "off" }), undefined);
    activate();
    assert.equal(commands.get("compile").description, "Manage extension compilation");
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
