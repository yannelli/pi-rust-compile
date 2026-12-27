// Hosts with compiler support replace this entry before import.
export default function (pi) {
    pi.registerCommand("compile", {
        description: "Check native compiler support",
        handler: async (_, ctx) => {
            ctx.ui.notify("Native compilation needs a pi-rust build with compiler support. Extensions are unchanged.", "warning");
        },
    });
}
