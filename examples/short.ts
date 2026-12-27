import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function (pi: ExtensionAPI) {
    pi.on("input", (event) => {
        if (event.source === "extension") return { action: "continue" };
        if (event.text.startsWith("?")) {
            return { action: "transform", text: `Answer in two sentences: ${event.text}` };
        }
    });

    pi.registerCommand("greet", {
        description: "Show a greeting",
        handler(args, ctx) {
            ctx.ui.notify(`Hello, ${args}!`, "info");
        },
    });
}
