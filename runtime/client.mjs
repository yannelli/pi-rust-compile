import { spawn } from "node:child_process";
import { StringDecoder } from "node:string_decoder";

// One worker per runner. Handlers send just their declared inputs, never an event or context.
export function startWorker(binary) {
    const child = spawn(binary, ["--worker"], { stdio: ["pipe", "pipe", "ignore"] });
    const exited = new Promise(resolve => child.once("close", () => resolve()));
    const pending = new Map();
    const decoder = new StringDecoder("utf8");
    let buffer = "";
    let failed;
    let id = 0;

    function close(error = new Error("Compiler stopped")) {
        if (failed) return;
        failed = error;
        for (const request of pending.values()) {
            clearTimeout(request.timer);
            request.reject(error);
        }
        pending.clear();
        child.stdin.end();
    }

    child.on("error", close);
    child.on("exit", () => close());
    child.stdin.on("error", close);
    child.stdout.on("error", close);
    child.stdout.on("data", chunk => {
        buffer += typeof chunk === "string" ? chunk : decoder.write(chunk);
        let end;
        while ((end = buffer.indexOf("\n")) >= 0) {
            const line = buffer.slice(0, end);
            buffer = buffer.slice(end + 1);
            try {
                const reply = JSON.parse(line);
                const request = pending.get(reply.id);
                if (!request) continue;
                pending.delete(reply.id);
                clearTimeout(request.timer);
                if (reply.error) request.reject(new Error(reply.error));
                else request.resolve(reply.result);
            } catch (error) {
                close(error);
                return;
            }
        }
    });

    function call(op, params = {}) {
        if (failed) return Promise.reject(failed);
        return new Promise((resolve, reject) => {
            const line = JSON.stringify({ id: ++id, op, ...params });
            const timer = setTimeout(() => {
                close(new Error("Compiler timed out"));
                child.kill();
            }, 10000);
            pending.set(id, { resolve, reject, timer });
            child.stdin.write(line + "\n");
        });
    }
    return {
        call,
        async close() {
            close();
            const timer = setTimeout(() => child.kill(), 2000);
            try {
                await exited;
            } finally {
                clearTimeout(timer);
            }
        },
    };
}
