import { workerBinary } from "../runtime/binary.mjs";
import { startWorker } from "../runtime/client.mjs";
import { closeModules, installModules, moduleFactory, moduleSupport } from "../runtime/modules.mjs";

let options;
let worker;
let failure;
const deferred = [];

async function prepare(paths) {
    if (!worker) worker = startWorker(await workerBinary(options.agentDir));
    return worker.call("prepare", { ...options, paths, modules: moduleSupport(options.mode) });
}

// pi calls this once per discovery pass, with only the paths still available to this loader.
export async function loadExtensions(paths, { agentDir, flags }) {
    options ??= {
        agentDir,
        mode: flags.compile ?? process.env.PI_COMPILE,
        bypass: flags["compile-bypass"] ?? process.env.PI_COMPILE_BYPASS,
    };
    if (failure || (!paths.length && worker)) return;
    if ((!paths.length || ["off", "false", "0"].includes(options.mode)) && !worker) {
        deferred.push(...paths);
        return;
    }
    try {
        const specs = await prepare(paths);
        await installModules(specs, agentDir);
        return new Map(specs.map(spec => [
            spec.path, spec.handlers ? factory(spec) : moduleFactory(spec),
        ]));
    } catch (error) {
        failure = error.message;
        worker?.close();
    }
}

// A caller can mutate a result. Keep the precomputed template private.
function copyResult(value) {
    if (!value || typeof value !== "object") return value;
    if (Array.isArray(value)) return value.map(copyResult);
    const copy = { ...value };
    for (const key of Object.keys(copy)) {
        if (typeof copy[key] === "object") copy[key] = copyResult(copy[key]);
    }
    return copy;
}

function factory(spec) {
    return pi => {
        spec.handlers.forEach(({ kind, inputs, constant, dispatch, ...definition }, handler) => {
            const cases = dispatch && new Map(dispatch.entries);
            const run = async (data, ctx) => {
                let output = constant;
                if (cases) {
                    const key = kind === "command" ? data : data[inputs[0]];
                    if (typeof key !== "string") throw new TypeError("Expected a string");
                    output = cases.has(key) ? cases.get(key) : dispatch.fallback;
                } else if (output === undefined) {
                    output = await worker.call("run", {
                        extension: spec.id, handler,
                        values: inputs.map(key => kind === "command" ? data : data[key]),
                    });
                }
                if (!output) return;
                for (const [method, ...args] of output.ui) ctx.ui[method](...args);
                return constant || cases ? copyResult(output.result) : output.result;
            };
            if (kind === "event") pi.on(definition.name, run);
            if (kind === "command") pi.registerCommand(definition.name, {
                description: definition.description ?? undefined, handler: run,
            });
            if (kind === "tool") pi.registerTool({
                ...definition, execute: (_id, params, _signal, _update, ctx) => run(params, ctx),
            });
        });
    };
}

export default function compile(pi) {
    pi.registerFlag("compile", { type: "string", description: "Compilation: on, full, native or off" });
    pi.registerFlag("compile-bypass", { type: "string", description: "Skip comma-separated filenames or paths" });
    pi.on("session_shutdown", () => {
        closeModules();
        return worker?.close();
    });
    pi.registerCommand("compile", {
        description: options && !failure ? "Manage extension compilation" : "Check compiler support",
        async handler(_, ctx) {
            if (!options) {
                ctx.ui.notify("Install as a user package on pi-rust with extension loader support.", "warning");
                return;
            }
            if (failure) {
                ctx.ui.notify("Compilation unavailable: " + failure, "warning");
                return;
            }
            if (!worker) await prepare(deferred);
            while (true) {
                const { title, choices } = await worker.call("menu");
                const selected = await ctx.ui.select(title, choices);
                const choice = choices.indexOf(selected);
                if (choice < 0) return;
                await worker.call("toggle", { choice });
                ctx.ui.notify("Saved. Run /reload to apply.", "info");
            }
        },
    });
}
