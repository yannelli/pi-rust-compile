// A temporary Git-install layout with a checksum pin for the locally built worker.
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export function localInstall(agent) {
    const root = fileURLToPath(new URL("../", import.meta.url));
    const pkg = join(agent, "git/github.com/yannelli/pi-rust-compile");
    const ext = process.platform === "win32" ? ".exe" : "";
    const platform = process.platform + "-" + process.arch;
    const bytes = readFileSync(join(root, "target/release/pi-rust-compile" + ext));
    const sha = createHash("sha256").update(bytes).digest("hex");
    const binary = join(agent, "cache/pi-rust-compile", sha, "pi-rust-compile-" + platform + ext);
    mkdirSync(dirname(binary), { recursive: true });
    writeFileSync(binary, bytes, { mode: 0o700 });
    for (const folder of ["extensions", "runtime"]) {
        cpSync(join(root, folder), join(pkg, folder), { recursive: true });
    }
    writeFileSync(join(pkg, "runtime/builds.mjs"),
        `export const version = "test"; export const builds = { "${platform}": "${sha}" };\n`);
    writeFileSync(join(agent, "settings.json"), JSON.stringify({ packages: ["git:yannelli/pi-rust-compile"] }));
    return { binary, pkg, loader: join(pkg, "extensions/compile.loader.js") };
}
