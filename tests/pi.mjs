// Run with pi-rust on PATH. The profile is offline and isolated from the user's extensions.
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { createProfile, startup } from "../scripts/profile.mjs";

for (const runtime of ["quickjs", "node"]) {
    test(`pi loads optimized TypeScript with the SDK on ${runtime}`, async t => {
        const profile = createProfile();
        t.after(profile.close);
        const entry = join(profile.files, "entry.ts");
        writeFileSync(join(profile.agent, "helper.ts"), "export const value: number = 42;");
        writeFileSync(join(profile.agent, "data.json"), '{"label":"json"}');
        writeFileSync(join(profile.files, "original.ts"), `
            import data from "../data.json";
            export default function install(pi) {
                pi.registerCommand("original", { description: data.label + typeof __filename, handler() {} });
            }
        `);
        writeFileSync(entry, `
            import { defineTool } from "@earendil-works/pi-coding-agent";
            import { value } from "../helper.ts";
            import data from "../data.json";
            function probe() { if (false) throw Error("unreachable"); return value; }
            export default async function install(pi: any) {
                const optimized = !probe.toString().includes("unreachable");
                const description = [optimized, await probe(), typeof defineTool, data.label, import.meta.url].join(" ");
                pi.registerCommand("state", { description, handler() {} });
            }
        `);
        for (const mode of ["off", "on", "on"]) {
            const { commands, stderr } = await startup(profile, "pi", runtime, mode);
            const actual = commands.find(c => c.name === "state")?.description;
            assert.equal(actual, `${mode === "on"} 42 function json ${pathToFileURL(entry).href}`, stderr);
            assert.equal(commands.find(c => c.name === "original")?.description, "jsonstring", stderr);
        }
    });
}
