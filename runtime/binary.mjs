import { execFileSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { builds, version } from "./builds.mjs";

const digest = bytes => createHash("sha256").update(bytes).digest("hex");

function cachedDigest(path) {
    // QuickJS converts hash inputs to Latin-1. Keep the whole executable off that bridge.
    if (process.versions.quickjs && process.platform !== "win32" && existsSync("/usr/bin/openssl")) {
        return execFileSync("/usr/bin/openssl", ["dgst", "-sha256", "-binary", path], {
            timeout: 2000, stdio: ["ignore", "pipe", "ignore"],
        }).toString("hex");
    }
    return digest(readFileSync(path));
}

export async function workerBinary(agentDir) {
    const platform = process.platform + "-" + process.arch;
    const sha = builds[platform];
    if (!sha) throw new Error("No compiler release for " + platform);
    const name = "pi-rust-compile-" + platform + (process.platform === "win32" ? ".exe" : "");
    const directory = join(agentDir, "cache", "pi-rust-compile", sha);
    const binary = join(directory, name);
    if (existsSync(binary) && cachedDigest(binary) === sha) return binary;
    if (process.env.PI_OFFLINE) throw new Error("Compiler not cached. Start pi online once.");
    const url = `https://github.com/yannelli/pi-rust-compile/releases/download/v${version}/${name}`;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 10000);
    let bytes;
    try {
        const response = await fetch(url, { signal: controller.signal });
        if (!response.ok) throw new Error("Compiler download failed: " + response.status);
        bytes = new Uint8Array(await response.arrayBuffer());
    } finally {
        clearTimeout(timer);
    }
    if (digest(bytes) !== sha) throw new Error("Compiler checksum mismatch");
    mkdirSync(directory, { recursive: true, mode: 0o700 });
    const tmp = binary + "." + randomUUID();
    writeFileSync(tmp, bytes, { flag: "wx", mode: 0o700 });
    try {
        chmodSync(tmp, 0o700);
        renameSync(tmp, binary);
    } finally {
        rmSync(tmp, { force: true });
    }
    return binary;
}
