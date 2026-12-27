import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { localInstall } from "../scripts/local-install.mjs";
import { startWorker } from "../runtime/client.mjs";

function fixture(t, names) {
    const agentDir = realpathSync(mkdtempSync(join(tmpdir(), "pi-graph-")));
    const { binary, loader } = localInstall(agentDir);
    const root = join(agentDir, "npm", "node_modules", "profile-test");
    mkdirSync(join(root, "src"), { recursive: true });
    const paths = names.map(name => join(root, name));
    const write = (path, source) => writeFileSync(join(root, path), source);
    const manifest = { name: "profile-test", type: "module", pi: { extensions: names } };
    write("package.json", JSON.stringify(manifest));
    const build = () => execFileSync(binary, ["--precompile", agentDir, ...paths], { encoding: "utf8" })
        .trim().split("\n").map(line => JSON.parse(line));
    t.after(() => rmSync(agentDir, { recursive: true, force: true }));
    return { agentDir, binary, loader, root, paths, manifest, build, write };
}

test("precompiles a shared graph with lazy chunks and original source URLs", async t => {
    const { agentDir, loader, root, paths, write, build, manifest } = fixture(t, ["index.ts", "other.ts"]);
    manifest.imports = { "#src/*": "./src/*" };
    write("package.json", JSON.stringify(manifest));
    write("index.ts", 'export { default } from "./src/install.ts"');
    write("src/install.ts", `
        import { next } from "#src/counter";
        export default function install(pi: any) {
            pi.on("input", async () => [next(), (await import("./later.ts")).message, import.meta.url]);
        }
    `);
    write("other.ts", 'import {next} from "./src/counter.ts"; export default pi => pi.on("other",next)');
    write("src/counter.ts", 'export const dead = () => "unused sentinel"; let n: number = 0; export const next = () => ++n;');
    write("src/later.ts", 'export const message = "first";');
    const cold = build();
    assert.equal(cold.length, 2);
    for (const entry of cold) {
        assert.equal(entry.mode, "bundled");
        assert.equal(entry.cached, false);
        assert.equal(entry.inputs, 5);
        assert.ok(entry.bundleBytes > 0);
        assert.equal(dirname(entry.bundle), dirname(cold[0].bundle));
    }
    assert.ok(build().every(entry => entry.cached));
    const { loadExtensions, default: activate } = await import(pathToFileURL(loader));
    const events = new Map();
    const pi = { on: (name, fn) => events.set(name, fn), registerFlag() {}, registerCommand() {} };
    const batch = await loadExtensions(paths, { agentDir, flags: { compile: "on" } });
    activate(pi);
    try {
        assert.equal(events.has("input"), false);
        write("src/counter.ts", 'throw Error("used original code")');
        write("src/later.ts", 'throw Error("used original dynamic import")');
        for (const path of paths) await batch.get(path)(pi);
        assert.equal(events.get("other")(), 1);
        assert.deepEqual(await events.get("input")(), [2, "first", pathToFileURL(join(root, "src/install.ts")).href]);
    } finally {
        await events.get("session_shutdown")();
    }
});

test("rebuilds for changed imports, package maps, identical-size edits and corrupt output", async t => {
    const { build, manifest, write } = fixture(t, ["index.ts"]);
    const mapTo = path => write("package.json", JSON.stringify({ ...manifest, imports: { "#data": path } }));
    write("index.ts", 'import {value} from "#data"; export default () => value;');
    write("a.ts", 'export const value = 11');
    write("b.ts", 'export const value = 22');
    mapTo("./a.ts");
    const check = async expected => {
        const [entry] = build();
        assert.equal(entry.cached, false);
        assert.equal((await import(pathToFileURL(entry.bundle))).default(), expected);
        return entry.bundle;
    };
    await check(11);
    mapTo("./b.ts");
    await check(22);
    write("b.ts", 'export const value = 33');
    const file = await check(33);
    writeFileSync(file, 'throw Error("corrupt cache")');
    await check(33);
});

test("follows createRequire through resolve and compiles the actual CommonJS implementation", async t => {
    const { root, build, write } = fixture(t, ["entry.js"]);
    write("entry.js", `
        import {createRequire} from "node:module";
        const label = "π";
        function getCore() {
            const req = createRequire(import.meta.url);
            const file = req.resolve("./src/core.cjs");
            delete req.cache[file];
            return req(file);
        }
        export default function install() { return [label, getCore()]; }
    `);
    write("src/core.cjs", 'module.exports = [__dirname, require("./helper.cjs")];');
    write("src/helper.cjs", 'module.exports = 41 + 1;');
    const [entry] = build();
    assert.equal(entry.inputs, 3);
    assert.doesNotMatch(readFileSync(entry.bundle, "utf8"), /\.\/src\/core\.cjs/);
    write("src/core.cjs", 'throw Error("read original core")');
    write("src/helper.cjs", 'throw Error("read original helper")');
    assert.deepEqual((await import(pathToFileURL(entry.bundle))).default(), ["π", [join(root, "src"), 42]]);
});

test("does not bundle bypassed, disabled or missing dependencies", async t => {
    const { binary, agentDir, paths, write } = fixture(t, ["index.ts"]);
    const prepare = async options => {
        const worker = startWorker(binary);
        try {
            return await worker.call("prepare", { paths, agentDir, modules: "standalone", ...options });
        } finally {
            await worker.close();
        }
    };
    write("index.ts", 'export {default} from "./impl.ts";');
    write("impl.ts", 'export default () => 1;');
    for (const opts of [{ mode: "off" }, { mode: "native" }, { bypass: "index.ts" }]) {
        assert.deepEqual(await prepare(opts), []);
    }
    assert.equal(existsSync(join(agentDir, "cache/pi-rust-compile/graphs")), false);
    write("index.ts", 'export {default} from "./missing.ts";');
    assert.deepEqual(await prepare({}), []);
});
