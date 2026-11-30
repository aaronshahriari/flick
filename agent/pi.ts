/**
 * flick agent hook for pi.
 *
 * Off by default. Alt+T (or /flick) turns flick on for the current session:
 * from then on, when a run settles, the last assistant reply goes to
 * ~/.cache/flick/agents/<rex block>.json and the watcher opens flick's agent
 * picker on it. Turning it off deletes that file, so the watcher ignores the
 * session again. The choice is saved in the session, so /resume keeps it.
 * FLICK_NOTIFY=1 turns it on for every session.
 *
 * Does nothing outside a Rex terminal. No network, no Rex calls.
 *
 * Installed by `flick agent install pi [--host HOST]`.
 */

import { mkdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";

const ENTRY = "flick-notify";

export default function (pi: ExtensionAPI) {
	const block = process.env.REX_BLOCK;
	if (!block) return;
	const dir = join(homedir(), ".cache", "flick", "agents");
	const file = join(dir, `${block.replace(/^block:/, "")}.json`);
	const fallback = process.env.FLICK_NOTIFY === "1";
	let on = fallback;

	// The last value saved on this branch, else FLICK_NOTIFY.
	const restore = (ctx: ExtensionContext) => {
		on = fallback;
		for (const e of ctx.sessionManager.getBranch() as any[]) {
			if (e?.type === "custom" && e.customType === ENTRY) on = !!e.data?.on;
		}
	};

	const write = (ctx: ExtensionContext) => {
		const sm = ctx.sessionManager;
		let markdown = "";
		const branch = sm.getBranch() as any[];
		for (let i = branch.length - 1; i >= 0 && !markdown; i--) {
			const m = branch[i]?.type === "message" ? branch[i].message : undefined;
			if (m?.role !== "assistant") continue;
			const c = m.content;
			markdown = (typeof c === "string" ? c : c.filter((b: any) => b.type === "text").map((b: any) => b.text).join("\n\n")).trim();
		}
		const data = {
			harness: "pi",
			cwd: sm.getCwd(),
			name: sm.getSessionName() ?? null,
			session_file: sm.getSessionFile() ?? null,
			markdown,
			at: Date.now(),
		};
		try {
			mkdirSync(dir, { recursive: true });
			writeFileSync(`${file}.tmp`, JSON.stringify(data));
			renameSync(`${file}.tmp`, file);
		} catch {
			// Never break pi over a cache file.
		}
	};

	const clear = () => {
		try {
			rmSync(file, { force: true });
		} catch {}
	};

	// Write now too, so a permission prompt or question pops up before the
	// first run settles.
	const apply = (ctx: ExtensionContext) => {
		if (on) write(ctx);
		else clear();
		if (ctx.hasUI) ctx.ui.setStatus("flick", on ? "flick" : undefined);
	};

	const toggle = (ctx: ExtensionContext) => {
		on = !on;
		pi.appendEntry(ENTRY, { on });
		apply(ctx);
		if (ctx.hasUI) ctx.ui.notify(on ? "flick: on for this session" : "flick: off", "info");
	};

	pi.on("session_start", async (_event, ctx) => {
		restore(ctx);
		apply(ctx);
	});
	pi.on("session_tree", async (_event, ctx) => {
		restore(ctx);
		apply(ctx);
	});
	pi.on("session_shutdown", async () => clear());

	pi.registerShortcut("alt+t", {
		description: "Toggle flick popups for this session",
		handler: async (ctx) => toggle(ctx),
	});
	pi.registerCommand("flick", {
		description: "Toggle flick popups for this session (on, off, or no argument)",
		handler: async (args, ctx) => {
			const want = args.trim();
			if ((want === "on" && on) || (want === "off" && !on)) {
				ctx.ui.notify(`flick: already ${want}`, "info");
				return;
			}
			toggle(ctx);
		},
	});

	pi.on("agent_settled", async (event, ctx) => {
		if (!on || event.aborted) return; // Escape: the user is right there.
		write(ctx);
	});
}
