import { realpathSync } from "node:fs";
import { join } from "node:path";
import Module from "node:module";
import { pathToFileURL } from "node:url";

export function moduleSupport(mode) {
    if (typeof Module.registerHooks === "function") return true;
    if (typeof Module.register !== "function") return false;
    // Async hooks move every dependency in the session through a loader thread.
    return mode === "full" ? true : "standalone";
}

// QuickJS and older Node run async module hooks in a dedicated loader thread.
const sources = new Map();

export function initialize(entries) {
    for (const [url, code] of entries) sources.set(url, code);
}

// QuickJS's hook resolver requires an explicit JSON type, unlike pi's normal loader.
export async function resolve(specifier, context, nextResolve) {
    const result = await nextResolve(specifier, context);
    if (process.versions.quickjs && result.format === "json"
        && !result.importAttributes && context.importAttributes.type === undefined) {
        return { ...result, importAttributes: { ...context.importAttributes, type: "json" } };
    }
    return result;
}

export function load(url, context, nextLoad) {
    const code = sources.get(url);
    if (code === undefined || context.importAttributes?.type) return nextLoad(url, context);
    sources.delete(url);
    return { format: "module", source: code, shortCircuit: true };
}

let hooks;

export async function installModules(specs, agentDir) {
    const bundles = specs.filter(spec => spec.bundle).map(spec => spec.bundle);
    if (bundles.length && process.versions.quickjs) {
        // pi prefetches unclaimed files only. Compile our generated modules on
        // the same QuickJS workers without executing factories out of order.
        try {
            const { default: host } = await import("pi:host");
            host.call("ext.sync", "prefetch", bundles);
        } catch {
            // Older hosts still compile at import time.
        }
    } else if (bundles.length) {
        Module.enableCompileCache?.(join(agentDir, "cache", "pi-rust-compile", "v8"));
    }
    const entries = specs.filter(spec => spec.code !== undefined && !spec.standalone)
        // Node resolves symlinks before calling load(), including macOS /var -> /private/var.
        .map(({ path, code }) => [pathToFileURL(realpathSync(path)).href, code]);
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
export function moduleFactory({ path, code, standalone, bundle }) {
    const url = pathToFileURL(bundle ?? path).href;
    if (standalone) {
        // The worker emits only function declarations and a return of the factory.
        return Function('"use strict";' + code + '\n//# sourceURL=' + url)();
    }
    return async pi => {
        const { default: factory } = await import(url);
        if (typeof factory !== "function") throw new TypeError("Invalid extension factory: " + path);
        return factory(pi);
    };
}
