/**
 * flick agent hook for pi.
 *
 * When a run settles, write the last assistant reply to
 * ~/.cache/flick/agents/<rex block>.json, for flick's agent picker. Does
 * nothing outside a Rex terminal. No network, no Rex calls.
 *
 * Installed by `flick agent install pi [--host HOST]`.
 */

import { mkdirSync, renameSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function (pi: ExtensionAPI) {
	const block = process.env.REX_BLOCK;
	if (!block) return;
	const dir = join(homedir(), ".cache", "flick", "agents");
	const file = join(dir, `${block.replace(/^block:/, "")}.json`);

	pi.on("agent_settled", async (event, ctx) => {
		if (event.aborted) return; // Escape: the user is right there.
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
	});
}
