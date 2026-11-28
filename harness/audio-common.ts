// What the audio checks share: the demo server and a browser on a private port, the staged ReactOS desktop restored with the sound card
// attached, the test disc inserted and HOSTLINK.EXE started through the Run box, and a few helpers to drive the guest and read the page.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { chromium, firefox } from "playwright-core";
import type { Browser, Page } from "playwright-core";

export const here = path.dirname(new URL(import.meta.url).pathname);
export const browserName = process.env.BROWSER === "firefox" ? "firefox" : "chromium";
export const port = Number(process.env.PORT || 8190);
export const base = `http://127.0.0.1:${port}`;
export const slow = Number(process.env.SLOW || (browserName === "firefox" ? 2 : 1));
export const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms * slow));
// The staged machine whose `lib/ac97.js` has `codec()` (Quill's sound card with the Host Link Kit's telemetry).
export const machineDir = process.env.HL_MACHINE_DIR || path.join(os.homedir(), "source/worktrees/quill/kit-audio-telemetry/site/try-reactos");

export interface Rig {
	page: Page;
	browser: Browser;
	outDir: string;
	problems: string[];
	requests: string[];
	press(keys: number[][]): Promise<void>;
	type(text: string): Promise<void>;
	run(command: string): Promise<void>;
	until(what: string, test: (arg: any) => unknown, ms: number, arg?: unknown): Promise<number | null>;
	shot(name: string, target: "guest" | "panel", box?: { x: number; y: number; width: number; height: number }): Promise<void>;
	close(): Promise<void>;
}

export const KEY = { win: [0xe0, 0x5b], r: [0x13], enter: [0x1c], ctrl: [0x1d], a: [0x1e], c: [0x2e], v: [0x2f], up: [0xe0, 0x48], down: [0xe0, 0x50], tab: [0x0f] };

/** Starts the server and the browser, restores the desktop, inserts the disc and starts the helper. Resolves when the helper's hello is in. */
export async function boot(name: string): Promise<Rig & { helloMs: number | null }> {
	const outDir = path.resolve(process.env.OUT || path.join(here, "out", name + "-" + browserName));
	fs.mkdirSync(outDir, { recursive: true });
	const server = Bun.spawn(["bun", path.join(here, "../demo/serve.ts")], {
		env: { ...process.env, PORT: String(port), PID_FILE: path.join(outDir, "serve.pid"), HL_MACHINE_DIR: machineDir },
		stdout: "inherit",
		stderr: "inherit",
	});
	const browser = await (browserName === "firefox" ? firefox : chromium).launch(
		browserName === "firefox" ? { headless: true } : { executablePath: process.env.CHROMIUM || "/usr/bin/chromium", headless: true },
	);
	console.log(`${name}: ${browserName} ${browser.version()}, server pid ${server.pid}`);
	for (let tries = 0; tries < 50; tries++) {
		if ((await fetch(base + "/demo.js").catch(() => null))?.ok) break;
		await Bun.sleep(100);
	}
	const context = await browser.newContext({ viewport: { width: 1280, height: 1000 } });
	const page = await context.newPage();
	const problems: string[] = [];
	const requests: string[] = [];
	page.on("request", (request) => requests.push(request.url()));
	page.on("pageerror", (error) => problems.push(String(error)));
	page.on("console", (message) => message.type() === "error" && problems.push(message.text()));

	const press = (keys: number[][]) =>
		page.evaluate((list: number[][]) => {
			const e = (window as any).demo.emulator;
			for (const k of list) e.keyboard_send_scancodes(k);
			for (const k of list.slice().reverse()) e.keyboard_send_scancodes(k.map((x: number, i: number) => (k[0] === 0xe0 && i === 0 ? x : x | 0x80)));
		}, keys);
	const type = async (text: string) => {
		for (const ch of text) {
			await page.evaluate((c: string) => (window as any).demo.emulator.keyboard_send_text(c), ch);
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
	const until = async (what: string, test: (arg: any) => unknown, ms: number, arg?: unknown) => {
		const t0 = Date.now();
		try {
			await page.waitForFunction(test, arg, { timeout: ms * slow, polling: 100 });
		} catch (error) {
			console.log(`${name}: waiting for ${what} ended: ${String(error).split("\n")[0]}`);
			return null;
		}
		return Date.now() - t0;
	};
	const shot = async (file: string, target: "guest" | "panel", box?: { x: number; y: number; width: number; height: number }) => {
		const locator = page.locator(target === "guest" ? "[data-screen] canvas" : "aside");
		const out = path.join(outDir, file + ".png");
		if (box) {
			const at = (await locator.boundingBox())!;
			await page.screenshot({ path: out, clip: { x: at.x + box.x, y: at.y + box.y, width: box.width, height: box.height } });
		} else await locator.screenshot({ path: out });
	};
	const close = async () => {
		await context.close().catch(() => {});
		await browser.close().catch(() => {});
		server.kill();
		await server.exited;
	};

	await page.goto(base + "/?manifest=/machine/web-manifest.json");
	await until("running", () => Boolean((window as any).demo?.emulator?.is_running()), 120000);
	const desktopMs = await until(
		"desktop",
		() => {
			const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas");
			if (!c || c.width < 640) return false;
			const d = c.getContext("2d")!.getImageData(0, c.height - 26, c.width, 26).data;
			let hit = 0;
			for (let i = 0; i < d.length; i += 4) if (d[i] >= 8 && d[i] <= 40 && d[i + 2] >= d[i] + 3 && d[i + 2] <= 48 && d[i + 1] >= 8 && d[i + 1] <= 44) hit++;
			return hit / (d.length / 4) > 0.5;
		},
		120000,
	);
	if (desktopMs === null) {
		await close();
		throw new Error("no desktop");
	}
	await page.evaluate(() => (window as any).demo.unstick());
	await sleep(2000);
	await page.selectOption("[data-media]", "cdrom");
	await page.click("[data-insert]");
	await page.waitForFunction(() => /^Inserted/.test(document.querySelector("[data-media-note]")!.textContent || ""), null, { timeout: 30000 });
	await sleep(15000);
	await run("D:\\HOSTLINK.EXE");
	const helloMs = await until("hello", () => (window as any).demo.link.stats().state === "ready" && (window as any).demo.link.stats().peer !== null, 60000);
	return { page, browser, outDir, problems, requests, press, type, run, until, shot, close, helloMs };
}

/** Sends `audio probe` with fields and returns the helper's `probe` answer's fields (after `timeoutMs`, null). */
export async function ask(page: Page, fields: [string, string | number][], timeoutMs = 8000): Promise<Record<string, string> | null> {
	return page.evaluate(
		async ({ fields, timeoutMs }) => {
			const demo = (window as any).demo;
			const from = demo.log.length;
			const what = fields.find(([k]) => k === "what")![1];
			demo.link.send("audio", "probe", fields);
			const end = performance.now() + timeoutMs;
			while (performance.now() < end) {
				const found = demo.log.slice(from).find((m: any) => m.channel === "audio" && m.op === "probe" && m.fields.what === what);
				if (found) return found.fields;
				await new Promise((resolve) => setTimeout(resolve, 40));
			}
			return null;
		},
		{ fields, timeoutMs },
	);
}
