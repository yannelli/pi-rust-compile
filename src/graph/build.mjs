// Run only on a graph cache miss. Never import an extension in the build process.
import { isBuiltin } from "node:module";
import { dirname, join, relative, resolve, sep } from "node:path";
import { existsSync, readFileSync, realpathSync, statSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const request = await Bun.file("request.json").json();
const root = realpathSync(request.root);
const entries = request.entries.map(entry => ({
    ...entry, path: realpathSync(entry.path), original: entry.path,
}));
const sources = new Map();
const outputs = [];
const configs = new Map();
const directories = new Set();
let total = 0;
const sidecars = new Map();
const peer = /^(?:@(?:earendil-works|mariozechner)\/pi-[^/]+|@sinclair\/typebox|typebox)(?:\/|$)/;
const digest = bytes => new Bun.CryptoHasher("sha256").update(bytes).digest("hex");

function trackResolution(path) {
    for (let dir = dirname(path); !directories.has(dir); dir = dirname(dir)) {
        directories.add(dir);
        for (const name of ["package.json", "tsconfig.json", "jsconfig.json"]) {
            const file = join(dir, name);
            if (existsSync(file)) configs.set(file, digest(readFileSync(file)));
        }
        if (dir === root || dirname(dir) === dir || dir.endsWith(sep + "node_modules")) break;
    }
}

function source(path) {
    const stat = statSync(path);
    total += stat.size;
    if (!stat.isFile() || sources.size >= 4096 || stat.size > 32 * 1024 * 1024 || total > 64 * 1024 * 1024) {
        throw Error("Unsupported graph input");
    }
    trackResolution(path);
    const bytes = readFileSync(path);
    sources.set(path, digest(bytes));
    return bytes;
}

function save(name, bytes) {
    if (!/^[\w.-]+\.(?:mjs|cjs)$/.test(name)) throw Error("Unsupported build output: " + name);
    writeFileSync(name, bytes, { flag: "wx", mode: 0o600 });
    outputs.push(name);
}

const options = {
    target: "node",
    minify: true,
    env: "disable",
    macros: false,
    throw: true,
    metafile: true,
};

// Keep the original directory for createRequire, data files and workers. Rewrite
// only parsed references, not strings or comments mentioning import.meta.url.
function transform(path, bytes, loader) {
    const patches = sidecars.get(path) ?? [];
    for (const { start, end, file } of patches) {
        bytes = Buffer.concat([bytes.subarray(0, start), Buffer.from(JSON.stringify(file)), bytes.subarray(end)]);
    }
    if (!bytes.includes("import.meta")) return { contents: bytes, loader };
    const transpiler = new Bun.Transpiler({
        loader, target: "node", define: {
            "import.meta.url": JSON.stringify(pathToFileURL(path).href),
            "import.meta.filename": JSON.stringify(path),
            "import.meta.dirname": JSON.stringify(dirname(path)),
        },
    });
    const contents = transpiler.transformSync(bytes);
    if (contents.includes("import.meta")) throw Error("Unsupported import.meta usage: " + path);
    return { contents, loader: "js" };
}

// Package imports left to the host cannot resolve relative to the cache.
function resolvePackage({ path, importer, kind }) {
    if (kind === "entry-point") return;
    if (isBuiltin(path) || peer.test(path)) return { path, external: true };
    const file = Bun.resolveSync(path, dirname(importer));
    trackResolution(file);
    if (kind === "dynamic-import" || kind === "require-call" || /\.(node|cjs)$|[/\\]umd[/\\]/.test(file)) {
        const target = process.platform === "win32" && kind !== "require-call" ? pathToFileURL(file).href : file;
        return { path: target, external: true };
    }
}

const packages = { filter: /^[^.#/]/ };
const commonjs = new Map();
for (const { path, requests } of entries) {
    const patches = new Map();
    for (const { start, end, path: specifier } of requests) {
        if (patches.has(start)) continue;
        const file = realpathSync(resolve(dirname(path), specifier));
        if (!file.startsWith(root + sep)) throw Error("Outside package");
        if (commonjs.has(file)) {
            patches.set(start, { start, end, file: commonjs.get(file) });
            continue;
        }
        const result = await Bun.build({
            ...options, entrypoints: [file], format: "cjs", packages: "external",
            plugins: [{ name: "commonjs", setup(builder) {
                builder.onResolve(packages, resolvePackage);
                builder.onLoad({ filter: /.*/ }, ({ path, loader }) => ({ contents: source(path), loader }));
            } }],
        });
        if (result.outputs.length !== 1) throw Error("Unsupported CommonJS output");
        const name = `module-${outputs.length}.cjs`;
        save(name, new Uint8Array(await result.outputs[0].arrayBuffer()));
        commonjs.set(file, resolve(name));
        patches.set(start, { start, end, file: resolve(name) });
    }
    sidecars.set(path, [...patches.values()].sort((a, b) => b.start - a.start));
}

const result = await Bun.build({
    ...options, root, entrypoints: entries.map(e => e.path), format: "esm", splitting: true,
    naming: { entry: "entry-[hash].mjs", chunk: "chunk-[hash].mjs" },
    plugins: [{ name: "pi", setup(builder) {
        builder.onResolve(packages, resolvePackage);
        builder.onLoad({ filter: /.*/ }, ({ path, loader }) => {
            if (!["js", "jsx", "ts", "json"].includes(loader)) throw Error("Unsupported loader: " + loader);
            return transform(path, source(path), loader);
        });
    } }],
});
const files = {};
for (const artifact of result.outputs) {
    const name = relative(process.cwd(), resolve(artifact.path));
    save(name, new Uint8Array(await artifact.arrayBuffer()));
    const info = result.metafile.outputs[artifact.path];
    if (info?.entryPoint && info.exports.includes("default")) {
        const entry = entries.find(e => e.path === resolve(info.entryPoint));
        if (entry) files[entry.original] = name;
    }
}
for (const entry of entries) {
    if (!files[entry.original] || sources.get(entry.path) !== entry.hash) throw Error("Invalid or changed entry");
}
writeFileSync("result.json", JSON.stringify({ files, inputs: [...sources], configs: [...configs], outputs, bun: Bun.version }));
