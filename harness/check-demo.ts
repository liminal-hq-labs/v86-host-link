// The demo's end-to-end check: a real ReactOS guest in v86, in headless Chromium or Firefox, from this repository's own builds. It restores
// a staged desktop (no helper on its disk), inserts the test disc, starts HOSTLINK.EXE through the Run box, and checks the link both ways
// with Notepad as the guest's application. Input goes only through v86's keyboard API; pixels come from the page's own screenshots.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: bash harness/make-test-media.sh && bun harness/check-demo.ts        (BROWSER=firefox for Firefox; OUT=dir; PORT=8181; SLOW=2 doubles the waits)
// It starts the demo server itself (demo/serve.ts) and stops it by its own PID. HL_MACHINE_DIR names the staged machine; MEDIA=cdrom or fda.
import fs from "node:fs";
import path from "node:path";
import { chromium, firefox } from "playwright-core";
import type { Page } from "playwright-core";

const here = path.dirname(new URL(import.meta.url).pathname);
const browserName = process.env.BROWSER === "firefox" ? "firefox" : "chromium";
const port = Number(process.env.PORT || 8181);
const base = `http://127.0.0.1:${port}`;
const outDir = path.resolve(process.env.OUT || path.join(here, "out", browserName));
const slow = Number(process.env.SLOW || (browserName === "firefox" ? 2 : 1));
const media = process.env.MEDIA === "fda" ? "fda" : "cdrom";
const driveLetter = media === "fda" ? "A" : "D";
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms * slow));
fs.mkdirSync(outDir, { recursive: true });

const results: { name: string; ok: boolean; detail: Record<string, unknown> }[] = [];
const record = (name: string, ok: boolean, detail: Record<string, unknown> = {}) => {
	results.push({ name, ok, detail });
	console.log(JSON.stringify({ name, ok, ...detail }));
};

const server = Bun.spawn(["bun", path.join(here, "../demo/serve.ts")], {
	env: { ...process.env, PORT: String(port), PID_FILE: path.join(outDir, "serve.pid") },
	stdout: "inherit",
	stderr: "inherit",
});
const browser = await (browserName === "firefox" ? firefox : chromium).launch(browserName === "firefox" ? { headless: true } : { executablePath: process.env.CHROMIUM || "/usr/bin/chromium", headless: true });
console.log(`check-demo: ${browserName} ${browser.version()}, server pid ${server.pid}`);
const requests: string[] = [];
const sample = "Hello from the page: 123 ABC";

try {
	for (let tries = 0; tries < 50; tries++) {
		if ((await fetch(base + "/demo.js").catch(() => null))?.ok) break;
		await Bun.sleep(100);
	}
	const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
	const page: Page = await context.newPage();
	const problems: string[] = [];
	page.on("request", (request) => requests.push(request.url()));
	page.on("pageerror", (error) => problems.push(String(error)));
	page.on("console", (message) => message.type() === "error" && problems.push(message.text()));

	const shot = async (name: string, target: "guest" | "panel", box?: { x: number; y: number; width: number; height: number }) => {
		const locator = page.locator(target === "guest" ? "[data-screen] canvas" : "aside");
		const file = path.join(outDir, name + ".png");
		if (box) {
			const at = (await locator.boundingBox())!;
			await page.screenshot({ path: file, clip: { x: at.x + box.x, y: at.y + box.y, width: box.width, height: box.height } });
		} else await locator.screenshot({ path: file });
	};
	const press = (keys: number[][]) =>
		page.evaluate((list: number[][]) => {
			const e = window.demo.emulator;
			for (const k of list) e.keyboard_send_scancodes(k);
			// An extended key (0xe0 prefix) releases with its second byte's high bit set.
			for (const k of list.slice().reverse()) e.keyboard_send_scancodes(k.map((x: number, i: number) => (k[0] === 0xe0 && i === 0 ? x : x | 0x80)));
		}, keys);
	const KEY = { win: [0xe0, 0x5b], r: [0x13], enter: [0x1c], ctrl: [0x1d], a: [0x1e], c: [0x2e], v: [0x2f] };
	const type = async (text: string) => {
		for (const ch of text) {
			await page.evaluate((c: string) => window.demo.emulator.keyboard_send_text(c), ch);
			await sleep(110);
		}
	};
	const run = async (command: string) => {
		await press([KEY.win, KEY.r]);
		await sleep(3000);
		await type(command);
		await sleep(400);
		await press([KEY.enter]);
	};
	const stats = () => page.evaluate(() => window.demo.link.stats());
	const until = async (what: string, test: (arg: any) => unknown, ms: number, arg?: unknown) => {
		const t0 = Date.now();
		try {
			await page.waitForFunction(test, arg, { timeout: ms * slow, polling: 100 });
		} catch (error) {
			console.log(`check-demo: waiting for ${what} ended: ${String(error).split("\n")[0]}`);
			return null;
		}
		return Date.now() - t0;
	};

	// 1. Restore the machine and wait for the desktop.
	const t0 = Date.now();
	await page.goto(base + "/?manifest=/machine/web-manifest.json");
	const startedMs = await until("running", () => Boolean(window.demo?.emulator?.is_running()), 120000);
	// The desktop: the bottom rows of the canvas are the dark taskbar gradient (Quill's heuristic), and the canvas is a full-size screen.
	const desktopScore = () => {
		const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas");
		if (!c || c.width < 640) return false;
		const d = c.getContext("2d")!.getImageData(0, c.height - 26, c.width, 26).data;
		let hit = 0;
		for (let i = 0; i < d.length; i += 4) if (d[i] >= 8 && d[i] <= 40 && d[i + 2] >= d[i] + 3 && d[i + 2] <= 48 && d[i + 1] >= 8 && d[i + 1] <= 44) hit++;
		return hit / (d.length / 4) > 0.5;
	};
	const desktopMs = await until("desktop", desktopScore, 120000);
	record("restore-desktop", startedMs !== null && desktopMs !== null, { startedMs, desktopMs, totalMs: Date.now() - t0 });
	if (desktopMs === null) throw new Error("no desktop");
	// The staged desktop was saved with COM1's interrupt raised; clear it (demo.unstick) before anything is sent.
	await page.evaluate(() => window.demo.unstick());
	await sleep(2000);
	await shot("01-restored", "guest");

	// 2. A cold link: the page has sent nothing, because the guest has not spoken.
	const cold = await stats();
	record("page-silent-before-guest-speaks", cold.bytesOut === 0 && cold.state === "waiting" && cold.peer === null, { state: cold.state, bytesOut: cold.bytesOut });

	// 3. Insert the disc through the page's own button and start the helper from the Run box.
	await page.selectOption("[data-media]", media);
	await page.click("[data-insert]");
	await page.waitForFunction(() => /^Inserted/.test(document.querySelector("[data-media-note]")!.textContent || ""), null, { timeout: 30000 });
	await sleep(15000);
	const helloFrom = Date.now();
	await run(`${driveLetter}:\\HOSTLINK.EXE`);
	await shot("02-run-box", "guest", { x: 0, y: 360, width: 300, height: 260 });
	const helloMs = await until("hello", () => window.demo.link.stats().state === "ready" && window.demo.link.stats().peer !== null, 60000);
	const up = await stats();
	await page.waitForFunction(() => /^up, HOSTLINK\//.test(document.querySelector("[data-row=link]")?.textContent ?? ""), null, { timeout: 5000 }).catch(() => {});
	const linkRow = await page.textContent("[data-row=link]");
	record("helper-hello", helloMs !== null && /^HOSTLINK\//.test(up.peer?.app ?? "") && up.peer.caps.includes("clip") && /^up, HOSTLINK\//.test(linkRow ?? ""), { helloMs, sinceRunMs: Date.now() - helloFrom, app: up.peer?.app, caps: up.peer?.caps, linkRow, drive: driveLetter + ":", media });
	if (helloMs === null) throw new Error("no hello");
	await shot("03-panel-up", "panel");
	await shot("04-guest-helper-started", "guest");

	// The guest's serial driver can lose the page's answering hello, so the helper says hello again each second until a page has answered
	// (SPEC.md "Hello"); the page's own 5 s retry is no longer what ends the wait. Two helper hellos at least have arrived once it is settled
	// (the first, and the answer to the page's hello), within 2.5 s.
	await sleep(2500);
	const settled = await stats();
	record("helper-hello-settled", settled.packetsIn >= 2, { packetsIn: settled.packetsIn, bytesIn: settled.bytesIn, helloMs: settled.helloMs });

	// 3b. The helper's module: HLTEST.DLL beside it on the disc is loaded, so `hello` lists its channel and file. With `sys` listed by the
	// page, the module answers `sys get`.
	if (media === "cdrom") {
		// The helper keeps its own log lines (a module it refused, and why) until a page that lists `log` says hello.
		await page.evaluate(() => window.demo.link.setCaps(["clip", "file", "time", "display", "log"]));
		await sleep(2000);
		const lines = await page.evaluate(() => window.demo.log.filter((m: any) => m.channel === "log").map((m: any) => new TextDecoder().decode(m.data)));
		record("helper-log-lines", true, { lines });
		record("helper-lists-its-module", settled.peer.caps.includes("sys") && settled.peer.caps.includes("sys-cpu") && settled.peer.mods.includes("HLTEST/0.1.0"), { caps: settled.peer.caps, mods: settled.peer.mods });
		await page.evaluate(() => window.demo.link.setCaps(["clip", "file", "time", "display", "sys"]));
		await sleep(1500);
		const logBefore = await page.evaluate(() => window.demo.log.length);
		await page.evaluate(() => window.demo.link.send("sys", "get"));
		const sysMs = await until("sys info", (n: number) => window.demo.log.slice(n).some((m: any) => m.channel === "sys" && m.op === "info"), 15000, logBefore);
		const info = await page.evaluate((n: number) => window.demo.log.slice(n).find((m: any) => m.channel === "sys" && m.op === "info")?.fields ?? null, logBefore);
		record("module-answers-sys-get", sysMs !== null && info?.os === "HLTEST" && info?.app === "HLTEST/0.1.0", { sysMs, info });
	}

	// 4. Page to guest: the text box and its button, then Notepad's paste shows what the PC clipboard now holds.
	await page.fill("[data-clip-text]", sample);
	await page.click("[data-send]");
	await page.waitForFunction(() => /^The PC has the text/.test(document.querySelector("[data-clip-note]")!.textContent || ""), null, { timeout: 20000 * slow }).then(
		() => record("send-to-pc-clipboard-ok", true, { note: "the helper answered ok" }),
		async () => record("send-to-pc-clipboard-ok", false, { note: await page.textContent("[data-clip-note]") }),
	);
	await run("notepad");
	await sleep(8000);
	await press([KEY.ctrl, KEY.v]);
	await sleep(2500);
	await shot("05-guest-notepad-pasted", "guest");

	// 5. Guest to page: Notepad's text is selected and copied; the helper's offer arrives, and Read fetches the data into the box.
	const offersBefore = await page.evaluate(() => window.demo.log.filter((m: any) => m.op === "offer").length);
	await press([KEY.ctrl, KEY.a]);
	await sleep(400);
	await press([KEY.ctrl, KEY.c]);
	const offerMs = await until("offer", (n: number) => window.demo.log.filter((m: any) => m.op === "offer").length > n, 15000, offersBefore);
	const offer = await page.evaluate(() => window.demo.offer?.fields ?? null);
	record("guest-copy-offer-arrives", offerMs !== null && Number(offer?.text) === sample.length, { offerMs, offer });
	await page.fill("[data-clip-text]", "");
	await page.click("[data-read]");
	const readMs = await until("read", () => window.demo.lastRead !== null, 15000);
	const got = await page.inputValue("[data-clip-text]");
	record("guest-copy-data-arrives-exact", got === sample, { readMs, got, sent: sample });
	await shot("06-panel-clipboard", "panel");

	// 6. A rich copy from HLCLIP.EXE (the helper's test program): the offer lists rtf and text.
	const rtfBefore = await page.evaluate(() => window.demo.log.length);
	await run(`${driveLetter}:\\HLCLIP.EXE rtf`);
	const rtfMs = await until("rtf", (n: number) => window.demo.log.slice(n).some((m: any) => m.op === "offer" && m.fields.rtf !== undefined), 20000, rtfBefore);
	record("hlclip-rtf-offer", rtfMs !== null, { rtfMs });

	// 7. Errors: none either way. Requests: none left this origin.
	const end = await stats();
	record("no-link-errors", Object.keys(end.errors).length === 0 && Object.keys(end.peerErrors).length === 0, { errors: end.errors, peerErrors: end.peerErrors, bytesIn: end.bytesIn, bytesOut: end.bytesOut, messagesIn: end.messagesIn, messagesOut: end.messagesOut, state: end.state });
	const outside = requests.filter((url) => !/^(data:|blob:|about:)/.test(url) && new URL(url).origin !== base);
	record("no-request-left-127.0.0.1", outside.length === 0, { requests: requests.length, outside });
	record("no-page-errors", problems.length === 0, { problems });
	await shot("07-panel-final", "panel");
	fs.writeFileSync(path.join(outDir, "requests.txt"), requests.map((url) => url.replace(base, "")).join("\n") + "\n");
	await context.close();
} catch (error) {
	record("run", false, { error: String(error) });
} finally {
	fs.writeFileSync(path.join(outDir, "results.json"), JSON.stringify(results, null, 2));
	await browser.close();
	server.kill();
	await server.exited;
}
const failed = results.filter((r) => !r.ok);
console.log(`${browserName}: ${results.length - failed.length} of ${results.length} checks passed`);
if (failed.length > 0) process.exit(1);

declare global {
	interface Window {
		demo: any;
	}
}
