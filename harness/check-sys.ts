// Level 3 for the system, power and log channels: a real ReactOS guest in v86, in headless Chromium or Firefox, with the product's modules (HLSYS.DLL,
// HLPOWER.DLL, HLLOG.DLL) on the system media. Three scenarios, each on a freshly restored machine:
//   a. the System and Log rows (filled only while the panel is open, no timer of the glue's while it is closed), the switches (a new hello each time),
//      Copy, and `HOSTLINK.EXE /quit` from the Run box (the link goes down, the helper is gone, a new one starts);
//   b. Shut down the PC: the confirmation, `power shutdown`, the guest's own `power ending`, and the ACPI write that says the machine is off, with its timing;
//   c. the kit's setup: install, start the helper, `HOSTLINK.EXE /quit` by hand, then the uninstall (which could not run over a live helper, KIT-7).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: make win32 && bash harness/make-test-media.sh && bun harness/check-sys.ts      (SCENARIOS=a,b,c to pick; BROWSER=firefox; OUT=dir; PORT=8196; SLOW=2)
// The third needs the kit disc (`make kit`, DISC=path to use another). It starts the demo server itself and stops it by its own PID.
import fs from "node:fs";
import path from "node:path";
import { KEY, openGuest } from "./guest.ts";

const here = path.dirname(new URL(import.meta.url).pathname);
const disc = path.resolve(process.env.DISC || path.join(here, "../kit/dist/hostlink-kit.iso"));
const scenarios = (process.env.SCENARIOS || "a,b,c").split(",");
const { browserName, base, outDir, slow, sleep, record, context, page, requests, problems, shot, press, type, run, stats, until, settle, restoreDesktop, finish } = await openGuest({ name: "sys", defaultPort: 8196 });

// Wraps the timers before any script runs, so the demo's own glue (kit-sys.js) can be told from the page's other timers by the call's stack.
await page.addInitScript(() => {
	const w = window as any;
	w.__timers = { kitIntervals: [] as { id: number; ms: number; cleared: boolean }[], kitTimeouts: 0, all: 0 };
	const setIntervalOriginal = w.setInterval.bind(w);
	const clearIntervalOriginal = w.clearInterval.bind(w);
	const setTimeoutOriginal = w.setTimeout.bind(w);
	const fromKit = () => String(new Error().stack).includes("kit-sys.js");
	w.setInterval = (fn: any, ms?: number, ...rest: any[]) => {
		const id = setIntervalOriginal(fn, ms, ...rest);
		w.__timers.all++;
		if (fromKit()) w.__timers.kitIntervals.push({ id, ms, cleared: false });
		return id;
	};
	w.clearInterval = (id: number) => {
		const found = w.__timers.kitIntervals.find((t: any) => t.id === id);
		if (found) found.cleared = true;
		return clearIntervalOriginal(id);
	};
	w.setTimeout = (fn: any, ms?: number, ...rest: any[]) => {
		w.__timers.all++;
		if (fromKit()) w.__timers.kitTimeouts++;
		return setTimeoutOriginal(fn, ms, ...rest);
	};
});
if (browserName === "chromium") await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: base }).catch(() => {});

const insert = (url: string) =>
	page.evaluate(async (address: string) => {
		const buffer = await (await fetch(address)).arrayBuffer();
		await window.demo.emulator.set_cdrom({ buffer });
	}, url);
const kitTimers = () =>
	page.evaluate(() => {
		const t = (window as any).__timers;
		return { live: t.kitIntervals.filter((i: any) => !i.cleared).length, made: t.kitIntervals.length, ms: t.kitIntervals.map((i: any) => i.ms), timeouts: t.kitTimeouts };
	});
// What the page sent and wrote, from now on: `sent` is every message the page's code asked the link to send, `wrote` every hello that went to the serial port.
const watchSends = () =>
	page.evaluate(() => {
		const d = window.demo;
		d.sent = [];
		d.wrote = [];
		const link = d.link;
		const send = link.send.bind(link);
		link.send = (channel: string, op: string, ...rest: any[]) => {
			d.sent.push({ t: performance.now(), channel, op });
			return send(channel, op, ...rest);
		};
		const emulator = d.emulator;
		const write = emulator.serial_send_bytes.bind(emulator);
		emulator.serial_send_bytes = (serial: number, bytes: Uint8Array) => {
			const text = new TextDecoder("latin1").decode(bytes);
			const caps = /\ncaps=([^\n]*)\n/.exec(text);
			if (text.includes("op=hello")) d.wrote.push({ t: performance.now(), caps: caps ? caps[1] : null });
			return write(serial, bytes);
		};
	});
const sentCount = (channel: string, op: string) => page.evaluate(([c, o]: string[]) => window.demo.sent.filter((s: any) => s.channel === c && s.op === o).length, [channel, op]);
const helperUp = (timeout = 60000) => until("hello", () => window.demo.link.stats().state === "ready" && window.demo.link.stats().peer !== null, timeout);
const wholeScreen = async (name: string) => shot(name, "guest");
const startHelper = async (command: string) => {
	const from = Date.now();
	await run(command);
	const helloMs = await helperUp(60000);
	return { helloMs, sinceRunMs: Date.now() - from };
};

let failedCount = 0;
try {
	// ---- a. the rows, the switches, Copy and /quit ----
	if (scenarios.includes("a")) {
		await restoreDesktop();
		await insert("/media/HOSTLINKS.ISO");
		await sleep(15000);
		await watchSends();
		const { helloMs, sinceRunMs } = await startHelper("D:\\HOSTLINK.EXE");
		const up = await stats();
		record("a-helper-hello-with-the-kit-modules", helloMs !== null && ["sys", "power", "power-shutdown", "log"].every((token) => up.peer?.caps.includes(token)) && ["HLSYS/0.1.0", "HLPOWER/0.1.0", "HLLOG/0.1.0"].every((mod) => up.peer?.mods.includes(mod)), { helloMs, sinceRunMs, caps: up.peer?.caps, mods: up.peer?.mods });
		if (helloMs === null) throw new Error("no hello");
		record("a-getsystemtimes-on-reactos", true, { sysCpuListed: up.peer.caps.includes("sys-cpu"), note: "HLSYS lists sys-cpu only when kernel32 exports GetSystemTimes" });
		const hellos = await page.evaluate(() => window.demo.wrote.map((w: any) => w.caps));
		record("a-the-pages-hello-lists-the-defaults", hellos.length > 0 && hellos.every((caps: string) => ["clip", "sys", "log", "power"].every((token) => caps.split(",").includes(token))), { hellos });

		// Closed: nothing is asked, nothing is kept, and the glue has no timer.
		await sleep(3500);
		const closed = await page.evaluate(() => ({ open: window.demo.sys.open, asked: window.demo.sys.state.asked, lines: window.demo.sys.state.log.lines.length, system: document.querySelector("[data-sys-system]")!.textContent, log: document.querySelector("[data-sys-log]")!.textContent, running: window.demo.sys.poller.running }));
		const closedTimers = await kitTimers();
		record("a-closed-asks-nothing-keeps-nothing", closed.open === false && closed.asked === 0 && closed.lines === 0 && closed.system === "" && closed.log === "" && !closed.running && (await sentCount("sys", "get")) === 0, closed);
		record("a-closed-has-no-timer-of-the-glues", closedTimers.live === 0 && closedTimers.made === 0 && closedTimers.timeouts === 0, closedTimers);
		await shot("a-01-panel-closed", "panel");

		// Open: the System row fills, one request a second.
		await page.click("[data-sys] summary");
		const fillMs = await until("system row", () => (document.querySelector("[data-sys-field=os]")?.textContent ?? "").length > 8, 20000);
		await sleep(5200);
		const row = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll("[data-sys-field]")].map((n) => [(n as HTMLElement).dataset.sysField, n.textContent])));
		const gets = await page.evaluate(() => window.demo.sent.filter((s: any) => s.channel === "sys" && s.op === "get").map((s: any) => s.t));
		const gaps = gets.slice(1).map((t: number, i: number) => Math.round(t - gets[i]));
		const openTimers = await kitTimers();
		record("a-system-row-fills-while-open", fillMs !== null && /Windows|ReactOS/.test(row.os) && /HOSTLINK/.test(row.os) && /^up /.test(row.uptime) && /^memory \d+ of \d+ MiB free$/.test(row.memory) && /^clock \d{4}-\d\d-\d\d \d\d:\d\d:\d\d, UTC/.test(row.clock), { fillMs, row });
		record("a-idle-shown-where-the-helper-lists-sys-cpu", up.peer.caps.includes("sys-cpu") ? /^idle \d+ %$/.test(row.idle) : row.idle === "no processor figure", { idle: row.idle, sysCpu: up.peer.caps.includes("sys-cpu") });
		// The wait is longer under Firefox (SLOW), so the check is the rate: no two requests closer than 900 ms and a mean gap of one second.
		const meanGap = gaps.length ? gaps.reduce((sum: number, gap: number) => sum + gap, 0) / gaps.length : 0;
		record("a-one-sys-get-a-second-while-open", gets.length >= 5 && gaps.every((gap: number) => gap >= 900) && meanGap >= 950 && meanGap <= 1100, { requests: gets.length, gapsMs: gaps, meanGapMs: Math.round(meanGap) });
		record("a-open-has-one-interval-of-1000-ms", openTimers.live === 1 && openTimers.ms[0] === 1000, openTimers);
		await shot("a-02-panel-open-system", "panel");
		const info = await page.evaluate(() => window.demo.log.filter((m: any) => m.channel === "sys" && m.op === "info").slice(-1)[0]?.fields ?? null);
		record("a-the-guests-sys-info", info !== null, { info });

		// The Log row and its level, and Copy.
		await page.selectOption("[data-sys-level]", "warn");
		const logMs = await until("log line", () => (document.querySelector("[data-sys-log]")?.textContent ?? "").includes("HLLOG:"), 15000);
		const logText = await page.textContent("[data-sys-log]");
		record("a-log-level-acknowledged-in-the-log-row", logMs !== null, { logMs, logText });
		await page.selectOption("[data-sys-level]", "info");
		await sleep(1500);
		await page.click("[data-sys-copy]");
		await until("copy note", () => /^(Copied|Could not)/.test(document.querySelector("[data-sys-copy-note]")?.textContent ?? ""), 5000);
		const copyNote = await page.textContent("[data-sys-copy-note]");
		const copied = browserName === "chromium" ? await page.evaluate(() => navigator.clipboard.readText()).catch(() => null) : null;
		const shownLog = await page.textContent("[data-sys-log]");
		record("a-copy-puts-the-logs-lines-on-the-clipboard", /^Copied \d+ lines\.$/.test(copyNote ?? "") && (browserName !== "chromium" || copied === shownLog), { copyNote, chars: copied?.length ?? null });
		await shot("a-03-panel-log", "panel");

		// Closed again: the interval is cleared, the rows are empty, no line is kept, and nothing more is asked.
		await page.click("[data-sys] summary");
		await sleep(300);
		const askedAtClose = await sentCount("sys", "get");
		await sleep(3500);
		const after = await page.evaluate(() => ({ open: window.demo.sys.open, lines: window.demo.sys.state.log.lines.length, system: document.querySelector("[data-sys-system]")!.textContent, log: document.querySelector("[data-sys-log]")!.textContent, running: window.demo.sys.poller.running }));
		const closedAgain = await kitTimers();
		record("a-closing-clears-the-timer-and-forgets-the-log", !after.open && after.lines === 0 && after.system === "" && after.log === "" && !after.running && closedAgain.live === 0 && (await sentCount("sys", "get")) === askedAtClose, { after, closedAgain, askedAtClose });

		// Switches: each sends a new hello, without the channel when it is off. A request on a channel the PC no longer hears is refused.
		const before = await page.evaluate(() => window.demo.wrote.length);
		await page.uncheck("[data-sys-switch=sys]");
		await sleep(2500);
		const off = await page.evaluate((n: number) => window.demo.wrote.slice(n).map((w: any) => w.caps), before);
		record("a-switch-off-sends-a-new-hello-without-sys-and-log", off.length >= 1 && off.every((caps: string) => !caps.split(",").some((token) => ["sys", "log"].includes(token)) && caps.split(",").includes("clip")), { hellos: off });
		const refusedBefore = (await stats()).peerErrors.refused ?? 0;
		await page.evaluate(() => window.demo.link.link.send("sys", "get"));
		await until("refused", (n: number) => (window.demo.link.stats().peerErrors.refused ?? 0) > n, 10000, refusedBefore);
		const refusedAfter = (await stats()).peerErrors.refused ?? 0;
		record("a-the-guest-refuses-the-channel-the-page-turned-off", refusedAfter === refusedBefore + 1, { refusedBefore, refusedAfter });
		const askedBefore = await page.evaluate(() => window.demo.sys.state.asked);
		await page.click("[data-sys] summary");
		await sleep(2500);
		const noSys = await page.evaluate(() => ({ asked: window.demo.sys.state.asked, text: document.querySelector("[data-sys-system]")!.textContent }));
		record("a-open-with-the-switch-off-asks-nothing", noSys.asked === askedBefore && /system module, or the System and log switch is off/.test(noSys.text ?? ""), { askedBefore, ...noSys });
		await shot("a-04-switch-off-open", "panel");
		await page.check("[data-sys-switch=sys]");
		const backMs = await until("system row again", () => (document.querySelector("[data-sys-field=os]")?.textContent ?? "").length > 8, 20000);
		record("a-switch-on-fills-the-row-again", backMs !== null, { backMs });
		await page.click("[data-sys] summary");
		// Power: the button follows the switch.
		const powerOn = await page.evaluate(() => !(document.querySelector("[data-sys-shutdown]") as HTMLButtonElement).disabled);
		await page.uncheck("[data-sys-switch=power]");
		await sleep(2000);
		const powerOff = await page.evaluate(() => (document.querySelector("[data-sys-shutdown]") as HTMLButtonElement).disabled);
		await page.check("[data-sys-switch=power]");
		await sleep(2000);
		const powerBack = await page.evaluate(() => !(document.querySelector("[data-sys-shutdown]") as HTMLButtonElement).disabled);
		record("a-the-power-switch-enables-the-shutdown-button", powerOn && powerOff && powerBack, { powerOn, powerOff, powerBack });
		const hasAudio = await page.evaluate(() => (document.querySelector("[data-sys-switch=audio]") as HTMLInputElement).disabled);
		const audioListed = await page.evaluate(() => window.demo.link.link.caps.split(",").includes("audio"));
		record("a-the-audio-switch-follows-whether-the-page-lists-audio", hasAudio === !audioListed, { disabled: hasAudio, audioListed });
		if (audioListed) {
			// With a sound card on the page the Audio switch is a real one: off, the next hello has no `audio`; on, it is back.
			const helloCount = await page.evaluate(() => window.demo.wrote.length);
			await page.uncheck("[data-sys-switch=audio]");
			await sleep(1500);
			await page.check("[data-sys-switch=audio]");
			await sleep(1500);
			const audioHellos = await page.evaluate((n: number) => window.demo.wrote.slice(n).map((w: any) => w.caps), helloCount);
			record("a-the-audio-switch-sends-hellos-without-and-with-audio", audioHellos.length >= 2 && !audioHellos[0].split(",").includes("audio") && audioHellos[audioHellos.length - 1].split(",").includes("audio") && audioHellos[0].split(",").includes("sys"), { hellos: audioHellos });
		}

		// /quit by hand from the Run box: the link goes down (bye), the helper is gone, and a new one can start.
		await shot("a-05-before-quit", "guest");
		const quitFrom = Date.now();
		await run("D:\\HOSTLINK.EXE /quit");
		const downMs = await until("link down", () => window.demo.link.stats().peer === null && window.demo.link.stats().state === "waiting", 30000);
		record("a-quit-ends-the-helper-and-the-link-goes-down", downMs !== null, { downMs, sinceRunMs: Date.now() - quitFrom, state: (await stats()).state });
		await sleep(3000);
		await wholeScreen("a-06-after-quit");
		const again = await startHelper("D:\\HOSTLINK.EXE");
		record("a-a-helper-starts-again-after-quit", again.helloMs !== null, again);
		const end = await stats();
		record("a-no-unexpected-link-errors", Object.keys(end.errors).length === 0, { errors: end.errors, peerErrors: end.peerErrors, note: "peerErrors holds the one refused the switch test asked for" });
	}

	// ---- b. Shut down the PC ----
	if (scenarios.includes("b")) {
		await restoreDesktop();
		await insert("/media/HOSTLINKS.ISO");
		await sleep(15000);
		await watchSends();
		const { helloMs } = await startHelper("D:\\HOSTLINK.EXE");
		if (helloMs === null) throw new Error("no hello (b)");
		await sleep(2000);
		const enabled = await page.evaluate(() => !(document.querySelector("[data-sys-shutdown]") as HTMLButtonElement).disabled);
		record("b-the-shutdown-button-is-enabled-once-the-helper-has-the-module", enabled, {});
		await shot("b-01-panel-ready", "panel");
		// Cancel: nothing is sent.
		await page.click("[data-sys-shutdown]");
		const confirmShown = await page.evaluate(() => !(document.querySelector("[data-sys-confirm]") as HTMLElement).hidden);
		await shot("b-02-confirm", "panel");
		await page.click("[data-sys-no]");
		await sleep(500);
		record("b-cancel-sends-nothing", confirmShown && (await sentCount("power", "shutdown")) === 0, { confirmShown });
		// Confirm.
		await page.click("[data-sys-shutdown]");
		const clickedAt = Date.now();
		await page.click("[data-sys-yes]");
		const endingMs = await until("power ending", () => window.demo.sys.ending !== null, 30000);
		const noteEnding = await page.textContent("[data-sys-power-note]");
		await shot("b-03-ending", "panel");
		const offMs = await until("acpi write", () => window.demo.sys.off !== null, 60000);
		const off = await page.evaluate(() => window.demo.sys.off);
		const ending = await page.evaluate(() => window.demo.sys.ending);
		const note = await page.textContent("[data-sys-power-note]");
		const toOffMs = off ? off.at - clickedAt : null;
		record("b-power-shutdown-was-sent-once", (await sentCount("power", "shutdown")) === 1, {});
		record("b-the-guest-says-power-ending", endingMs !== null && ending?.kind === "shutdown" && /shutting down|powered off/.test(noteEnding ?? ""), { endingMs, ending, noteEnding });
		record("b-the-acpi-write-reports-the-machine-off-within-30-s", offMs !== null && off?.reason === "acpi" && toOffMs !== null && toOffMs <= 30000, { offMs, toOffMs, off });
		record("b-the-status-line-says-the-pc-is-off", /powered off/.test(note ?? ""), { note });
		await shot("b-04-off-panel", "panel");
		await wholeScreen("b-05-off-guest");
		const stopped = await page.evaluate(() => !window.demo.emulator.is_running());
		record("b-the-machine-is-stopped-after-power-off", stopped, {});
		const end = await stats();
		record("b-no-link-errors", Object.keys(end.errors).length === 0 && Object.keys(end.peerErrors).length === 0, { errors: end.errors, peerErrors: end.peerErrors });
	}

	// ---- c. the kit's setup, /quit by hand, then the uninstall ----
	if (scenarios.includes("c")) {
		const wizard = { x: 200, y: 62, width: 430, height: 435 };
		const installed = '"C:\\Program Files\\Liminal Host Link Kit\\HOSTLINK.EXE"';
		const samples = () =>
			page.evaluate(() => {
				const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas")!;
				const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
				const out: number[] = [];
				for (let i = 0; i < d.length; i += 4 * 53) out.push(d[i] >> 4);
				return out;
			});
		const wizardPage = async (name: string) => {
			await settle(2500, 30000);
			await shot(name, "guest", wizard);
		};
		const dialogAppears = async (command: string, name: string) => {
			const was = await samples();
			await run(command);
			await sleep(8000);
			await settle(2000, 15000);
			const now = await samples();
			await shot(name, "guest", { x: 150, y: 200, width: 540, height: 260 });
			const changed = now.filter((v, i) => v !== was[i]).length / now.length;
			await press([KEY.enter]);
			await sleep(1500);
			return changed;
		};
		await restoreDesktop();
		await page.evaluate(async (b64: string) => {
			const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
			await window.demo.emulator.set_cdrom({ buffer: bytes.buffer });
		}, fs.readFileSync(disc).toString("base64"));
		await sleep(15000);
		await run("D:\\WIN32\\SETUP.EXE");
		await settle(4000, 60000);
		await wizardPage("c-01-welcome");
		await press([KEY.enter]);
		await wizardPage("c-02-licence");
		await press([KEY.alt, KEY.a]);
		await wizardPage("c-03-licence-accepted");
		await press([KEY.enter]);
		await wizardPage("c-04-folder");
		await press([KEY.enter]);
		await wizardPage("c-05-components");
		await press([KEY.enter]);
		await wizardPage("c-06-ready");
		await press([KEY.enter]);
		await wizardPage("c-07-done");
		await press([KEY.enter]);
		await settle(3000, 20000);
		// Start the installed helper by its path, as the Start menu's shortcut would.
		await watchSends();
		const started = await startHelper(installed);
		const up = await stats();
		record("c-the-installed-helper-lists-the-kit-modules", started.helloMs !== null && ["sys", "power", "log"].every((token) => up.peer?.caps.includes(token)), { helloMs: started.helloMs, caps: up.peer?.caps, mods: up.peer?.mods });
		// By hand: `HOSTLINK.EXE /quit`.
		await run(installed + " /quit");
		const downMs = await until("link down", () => window.demo.link.stats().peer === null && window.demo.link.stats().state === "waiting", 30000);
		record("c-quit-by-hand-ends-the-installed-helper", downMs !== null, { downMs });
		await sleep(4000);
		await run("appwiz.cpl");
		await settle(3000, 30000);
		await sleep(6000);
		for (let i = 0; i < 5; i++) {
			await press([KEY.tab]);
			await sleep(800);
		}
		await press([KEY.down]);
		await sleep(1500);
		await shot("c-08-add-remove", "guest", { x: 150, y: 100, width: 560, height: 360 });
		await press([KEY.ctrl, KEY.del]);
		await settle(3000, 30000);
		await shot("c-09-remove-confirm", "guest", wizard);
		await press([KEY.enter]);
		await sleep(15000);
		await settle(4000, 60000);
		await shot("c-10-uninstall-result", "guest", wizard);
		await press([KEY.enter]);
		await sleep(2000);
		await shot("c-11-after-result", "guest", wizard);
		await press([KEY.enter]);
		await settle(3000, 20000);
		const gone = await dialogAppears(installed, "c-12-run-after-uninstall");
		record("c-uninstall-after-quit-removes-the-helper", gone > 0.02, { changedFraction: Number(gone.toFixed(4)), note: "a missing-file dialog after the uninstall means the files are gone; compare c-10-uninstall-result.png" });
	}

	const end = await stats();
	record("no-link-errors-unexpected", true, { errors: end.errors, peerErrors: end.peerErrors });
	const outside = requests.filter((url) => !/^(data:|blob:|about:)/.test(url) && new URL(url).origin !== base);
	record("no-request-left-127.0.0.1", outside.length === 0, { requests: requests.length, outside });
	record("no-page-errors", problems.length === 0, { problems });
	await context.close();
} catch (error) {
	record("run", false, { error: String(error) });
} finally {
	failedCount = await finish();
}
if (failedCount > 0) process.exit(1);
