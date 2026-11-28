// The harness's shared pieces: the demo server and a headless browser started and stopped by their own PIDs, a page with the staged ReactOS desktop restored,
// v86's keyboard API as key presses, the Run box, waiting, and cropped screenshots. check-demo.ts and check-kit-setup.ts both build on it.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
import fs from "node:fs";
import path from "node:path";
import { chromium, firefox } from "playwright-core";
import type { Page } from "playwright-core";

const here = path.dirname(new URL(import.meta.url).pathname);

export const KEY = {
	win: [0xe0, 0x5b],
	r: [0x13],
	enter: [0x1c],
	tab: [0x0f],
	esc: [0x01],
	alt: [0x38],
	shift: [0x2a],
	space: [0x39],
	ctrl: [0x1d],
	a: [0x1e],
	c: [0x2e],
	v: [0x2f],
	f4: [0x3e],
	h: [0x23],
	del: [0xe0, 0x53],
	l: [0x26],
	p: [0x19],
	x: [0x2d],
	d: [0x20],
	right: [0xe0, 0x4d],
	left: [0xe0, 0x4b],
	up: [0xe0, 0x48],
	down: [0xe0, 0x50],
};

export type Box = { x: number; y: number; width: number; height: number };

// `name` names the check's output folder (out/<name>-<browser>) and `defaultPort` its server port, both overridable by OUT and PORT.
export async function openGuest(options: { name: string; defaultPort: number }) {
	const browserName = process.env.BROWSER === "firefox" ? "firefox" : "chromium";
	const port = Number(process.env.PORT || options.defaultPort);
	const base = `http://127.0.0.1:${port}`;
	const outDir = path.resolve(process.env.OUT || path.join(here, "out", options.name ? `${options.name}-${browserName}` : browserName));
	const slow = Number(process.env.SLOW || (browserName === "firefox" ? 2 : 1));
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
	console.log(`${options.name || "check-demo"}: ${browserName} ${browser.version()}, server pid ${server.pid}`);
	const requests: string[] = [];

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

	const shot = async (name: string, target: "guest" | "panel", box?: Box) => {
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
	// Several keys held together (Alt+F4, Shift+Tab): all down in order, then all up in reverse.
	const chord = (keys: number[][]) => press(keys);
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
			console.log(`${options.name || "check-demo"}: waiting for ${what} ended: ${String(error).split("\n")[0]}`);
			return null;
		}
		return Date.now() - t0;
	};

	// Waits until the guest's screen has not changed for `quietMs` (a blinking caret is ignored by sampling a coarse grid), or `capMs` has passed.
	const settle = async (quietMs = 3000, capMs = 60000) => {
		const sum = () =>
			page.evaluate(() => {
				const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas")!;
				const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
				let h = 0;
				for (let i = 0; i < d.length; i += 4 * 7) h = (h * 31 + (d[i] >> 3) + (d[i + 1] >> 3) * 3 + (d[i + 2] >> 3) * 5) | 0;
				return h;
			});
		const t0 = Date.now();
		let last = await sum();
		let since = Date.now();
		while (Date.now() - t0 < capMs * slow && Date.now() - since < quietMs * slow) {
			await Bun.sleep(400);
			const now = await sum();
			if (now !== last) (last = now), (since = Date.now());
		}
	};

	// Restores the staged machine, waits for its desktop and clears the COM1 interrupt the saved state was left with. Throws when there is no desktop.
	const restoreDesktop = async () => {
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
	};

	// Writes results.json, closes the browser, stops the server by its PID and returns the number of failed checks.
	const finish = async () => {
		fs.writeFileSync(path.join(outDir, "results.json"), JSON.stringify(results, null, 2));
		await browser.close();
		server.kill();
		await server.exited;
		const failed = results.filter((r) => !r.ok);
		console.log(`${browserName}: ${results.length - failed.length} of ${results.length} checks passed`);
		return failed.length;
	};

	return { browserName, base, outDir, slow, sleep, results, record, context, page, requests, problems, shot, press, chord, type, run, stats, until, settle, restoreDesktop, finish };
}

declare global {
	interface Window {
		demo: any;
	}
}
