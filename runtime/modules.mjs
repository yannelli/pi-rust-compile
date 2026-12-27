import Module from "node:module";
import { pathToFileURL } from "node:url";

export const supportsModules = typeof Module.registerHooks === "function" || typeof Module.register === "function";

// QuickJS and older Node run async module hooks in a dedicated loader thread.
const sources = new Map();

export function initialize(entries) {
    for (const [url, code] of entries) sources.set(url, code);
}

export function load(url, context, nextLoad) {
    const code = sources.get(url);
    if (code === undefined || context.importAttributes?.type) return nextLoad(url, context);
    sources.delete(url);
    return { format: "module", source: code, shortCircuit: true };
}

let hooks;

export function installModules(specs) {
    const entries = specs.filter(spec => spec.code !== undefined && !spec.standalone)
        .map(({ path, code }) => [pathToFileURL(path).href, code]);
    if (!entries.length) return;
    if (typeof Module.registerHooks === "function") {
        hooks ??= Module.registerHooks({ load });
        initialize(entries);
    } else {
        Module.register(import.meta.url, { data: entries });
    }
}

export function closeModules() {
    hooks?.deregister();
    hooks = undefined;
    sources.clear();
}

// Import only when pi reaches the extension's original slot, never during discovery.
export function moduleFactory({ path, code, standalone }) {
    const url = pathToFileURL(path).href;
    if (standalone) {
        // Only the AST-validated function expression is compiled here. The object
        // gives anonymous factories their ES module name without invoking them.
        return Function('"use strict";return ({default:' + code + '\n}).default;\n//# sourceURL=' + url)();
    }
    return async pi => {
        const { default: factory } = await import(url);
        if (typeof factory !== "function") throw new TypeError("Invalid extension factory: " + path);
        return factory(pi);
    };
}
