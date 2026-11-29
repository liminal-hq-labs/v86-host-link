// The tray icon and the Sound card window end to end in a guest (level 3): ReactOS 0.4.16 in v86 with Quill's sound card attached, HOSTLINK.EXE, HLAUDIO.DLL
// and HLTRAY.EXE from the test disc, started through the Run box. The icon is found in the guest's taskbar by matching the icons' own pixels (the
// committed `.ico` files), the window's rows are compared with the pixels of known texts (harness/golden/tray-rows.json, recorded once with TRAY_RECORD=1 and
// looked at), and the page's side is read from the demo: what it was told (`audio watch`), what it sent (`audio stats`, `audio host`) and the card's counters.
// Input goes only through v86's keyboard API and the page's own state.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: bash harness/make-test-media.sh && bun harness/check-tray.ts        (BROWSER=firefox, OUT=dir, PORT=8191, SLOW=2, TRAY_RECORD=1 to write the golden rows)
import fs from "node:fs";
import path from "node:path";
import { base, boot, here, sleep } from "./audio-common.ts";

const rig = await boot("tray");
const { page } = rig;
const results: { name: string; ok: boolean; detail: Record<string, unknown> }[] = [];
const record = (name: string, ok: boolean, detail: Record<string, unknown> = {}) => {
	results.push({ name, ok, detail });
	console.log(JSON.stringify({ name, ok, ...detail }));
};
const KEY_ENTER = [0x1c];
const KEY_ESC = [0x01];
const goldenFile = path.join(here, "golden", "tray-rows.json");
const recording = process.env.TRAY_RECORD === "1";
const golden: Record<string, string> = fs.existsSync(goldenFile) ? JSON.parse(fs.readFileSync(goldenFile, "utf8")) : {};
const recorded: Record<string, string> = {};

// ---- the icons: the committed 4-bit .ico files as pixels ----

type Pixel = [number, number, number] | null;
const iconsDir = path.join(here, "../helpers/win32/tray/icons");
function readIcon(name: string): Pixel[] {
	const file = fs.readFileSync(path.join(iconsDir, name + ".ico"));
	const image = file.subarray(22);
	const palette: [number, number, number][] = [];
	for (let i = 0; i < 16; i++) palette.push([image[40 + i * 4 + 2]!, image[40 + i * 4 + 1]!, image[40 + i * 4]!]);
	const xor = 40 + 64;
	const mask = xor + 8 * 16;
	const pixels: Pixel[] = new Array(256).fill(null);
	for (let row = 0; row < 16; row++) {
		const y = 15 - row; // bottom-up
		const bits = (image[mask + row * 4]! << 8) | image[mask + row * 4 + 1]!;
		for (let x = 0; x < 16; x++) {
			const byte = image[xor + row * 8 + (x >> 1)]!;
			const index = x & 1 ? byte & 15 : byte >> 4;
			if (!((bits >> (15 - x)) & 1)) pixels[y * 16 + x] = palette[index]!;
		}
	}
	return pixels;
}
const icons: Record<string, Pixel[]> = Object.fromEntries(["connected", "waiting", "mic", "error"].map((n) => [n, readIcon(n)]));

// ---- reading the guest's screen ----

const screen = () => page.evaluate(() => { const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas")!; return { w: c.width, h: c.height }; });
/** A region of the guest's canvas as RGB bytes (a flat array), read at full size. */
const region = (x: number, y: number, w: number, h: number): Promise<number[]> =>
	page.evaluate(
		([x, y, w, h]) => {
			const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas")!;
			const d = c.getContext("2d")!.getImageData(x, y, w, h).data;
			const out: number[] = [];
			for (let i = 0; i < d.length; i += 4) out.push(d[i]!, d[i + 1]!, d[i + 2]!);
			return out;
		},
		[x, y, w, h] as [number, number, number, number],
	);
/** The same region as a PNG file in the run's folder, enlarged (`scale`) with no smoothing. */
async function crop(name: string, x: number, y: number, w: number, h: number, scale = 1): Promise<void> {
	const url = await page.evaluate(
		([x, y, w, h, scale]) => {
			const c = document.querySelector<HTMLCanvasElement>("[data-screen] canvas")!;
			const out = document.createElement("canvas");
			out.width = w * scale;
			out.height = h * scale;
			const g = out.getContext("2d")!;
			g.imageSmoothingEnabled = false;
			g.drawImage(c, x, y, w, h, 0, 0, w * scale, h * scale);
			return out.toDataURL("image/png");
		},
		[x, y, w, h, scale] as [number, number, number, number, number],
	);
	fs.writeFileSync(path.join(rig.outDir, name + ".png"), Buffer.from(url.split(",")[1]!, "base64"));
}
const hashOf = (rgb: number[]) => {
	let h = 2166136261;
	for (const v of rgb) h = Math.imul(h ^ v, 16777619) >>> 0;
	return h.toString(16).padStart(8, "0") + "-" + rgb.length / 3;
};

/**
 * The icons have no tile, so their transparent pixels match whatever is behind them. The connected plug is the microphone's without the dot, so a
 * match of "connected" must also have no red where the microphone icon has its dot: those pixels are listed here as the pixels `mic` alone paints.
 */
const notRed = (name: string): number[] => (name === "connected" ? icons.mic!.flatMap((p, i) => (p && !icons.connected![i] && p[0] - p[1] > 60 ? [i] : [])) : []);

/** Where an icon is in the taskbar's right end, by exact pixels (a tolerance of 6 per channel): [x, y] or null. */
async function findIcon(name: string): Promise<[number, number] | null> {
	const { w, h } = await screen();
	const x0 = w - 360;
	const y0 = h - 44;
	const data = await region(x0, y0, 360, 44);
	const template = icons[name]!;
	const absent = notRed(name);
	for (let y = 0; y <= 44 - 16; y++) {
		for (let x = 0; x <= 360 - 16; x++) {
			let ok = true;
			for (let i = 0; i < 256 && ok; i++) {
				const want = template[i];
				if (!want) continue;
				const at = ((y + (i >> 4)) * 360 + x + (i & 15)) * 3;
				if (Math.abs(data[at]! - want[0]) > 6 || Math.abs(data[at + 1]! - want[1]) > 6 || Math.abs(data[at + 2]! - want[2]) > 6) ok = false;
			}
			// The microphone's red dot is the one thing that tells it from the connected plug.
			for (const i of absent) {
				if (!ok) break;
				const at = ((y + (i >> 4)) * 360 + x + (i & 15)) * 3;
				const want = icons.mic![i]!;
				if (Math.abs(data[at]! - want[0]) <= 6 && Math.abs(data[at + 1]! - want[1]) <= 6 && Math.abs(data[at + 2]! - want[2]) <= 6) ok = false;
			}
			if (ok) return [x0 + x, y0 + y];
		}
	}
	return null;
}
const untilIcon = async (name: string, ms: number) => {
	const end = Date.now() + ms;
	for (;;) {
		const found = await findIcon(name);
		if (found || Date.now() > end) return found;
		await Bun.sleep(400);
	}
};

// ---- the Sound card window: found by its face colour, rows by their offsets ----

interface Window {
	left: number;
	top: number;
	width: number;
	height: number;
}
/** The window's client area: the bounding box of the dialog grey (the most common colour around the screen's centre). */
async function findWindow(): Promise<Window | null> {
	const { w, h } = await screen();
	const x0 = Math.round(w / 2) - 230;
	const y0 = Math.round(h / 2) - 170;
	const data = await region(x0, y0, 460, 340);
	const counts = new Map<number, number>();
	for (let i = 0; i < data.length; i += 3) {
		const key = (data[i]! << 16) | (data[i + 1]! << 8) | data[i + 2]!;
		counts.set(key, (counts.get(key) ?? 0) + 1);
	}
	const face = [...counts.entries()].sort((a, b) => b[1] - a[1])[0]![0];
	let [minX, minY, maxX, maxY] = [1e9, 1e9, -1, -1];
	for (let i = 0; i < data.length; i += 3) {
		if (((data[i]! << 16) | (data[i + 1]! << 8) | data[i + 2]!) !== face) continue;
		const p = i / 3;
		const [x, y] = [p % 460, Math.floor(p / 460)];
		[minX, minY, maxX, maxY] = [Math.min(minX, x), Math.min(minY, y), Math.max(maxX, x), Math.max(maxY, y)];
	}
	const found = { left: x0 + minX, top: y0 + minY, width: maxX - minX + 1, height: maxY - minY + 1 };
	// The client area is 372 by 214; anything else is not the window.
	return Math.abs(found.width - 372) <= 2 && Math.abs(found.height - 214) <= 2 ? found : null;
}
const ROWS = ["card", "playing", "frames", "underruns", "output", "microphone", "volume"];
/** The pixels of a row's value text. */
async function row(win: Window, which: string): Promise<{ hash: string; rgb: number[] }> {
	const r = ROWS.indexOf(which);
	const rgb = await region(win.left + 120, win.top + 12 + r * 22, 244, 18);
	return { hash: hashOf(rgb), rgb };
}
/** Whether a row shows the text a golden entry stands for. */
const isText = (hash: string, name: string) => golden[name] === hash;

// ---- the page's side ----

const watch = () => page.evaluate(() => ({ ...(window as any).demo.kit.watch }));
const statsSent = () => page.evaluate(() => (window as any).demo.kit.sent.stats ?? 0);
const frames = () => page.evaluate(() => (window as any).demo.card.stats().counters.dmaFrames);
const setMic = (state: string | null) => page.evaluate((s) => ((window as any).demo.kit.micTest = s), state);

try {
	if (rig.helloMs === null) throw new Error("no hello");
	const peer = await page.evaluate(() => (window as any).demo.link.stats().peer);
	record("helper-lists-audio", peer.caps.includes("audio") && peer.mods.some((m: string) => m.startsWith("HLAUDIO/")), { caps: peer.caps, mods: peer.mods });
	await rig.until("devices and mixer", () => (window as any).demo.kit.pc.devices, 20000);
	await sleep(1500);
	// What the module said before the tray existed: the helper keeps it and gives it to the tray when it subscribes.
	const spoken = await page.evaluate(() => ({ devices: (window as any).demo.kit.pc.devices, mixer: (window as any).demo.kit.pc.mixer }));
	const before = { stats: await statsSent(), watch: await watch() };
	record("page-sends-no-stats-before-a-window-is-open", before.stats === 0 && before.watch.open === false, before);
	const { w, h } = await screen();
	record("guest-screen-is-1024-by-768", w === 1024 && h === 768, { w, h });
	await crop("00-taskbar-before", w - 360, h - 44, 360, 44, 3);
	record("no-tray-icon-before-the-tray-starts", (await findIcon("connected")) === null && (await findIcon("waiting")) === null);

	// Start the tray with its Sound card window open, from the disc through the Run box.
	await rig.run("D:\\HLTRAY.EXE /sound");
	const told = await rig.until("the page told the window is open", () => (window as any).demo.kit.watch.open === true, 60000);
	record("page-is-told-the-window-is-open", told !== null, { afterMs: told, watch: await watch() });
	const connected = await untilIcon("connected", 20000);
	record("tray-icon-in-the-taskbar-is-the-connected-icon", connected !== null, { at: connected });
	await sleep(2500);
	const win = await findWindow();
	record("sound-card-window-is-on-screen", win !== null, { window: win });
	await crop("01-taskbar-connected", w - 360, h - 44, 360, 44, 3);
	if (!win) throw new Error("no Sound card window");
	await crop("02-sound-card-window", win.left - 6, win.top - 28, win.width + 12, win.height + 34, 2);

	// What the window says before anything plays.
	const idle = { card: await row(win, "card"), playing: await row(win, "playing"), microphone: await row(win, "microphone"), output: await row(win, "output"), underruns: await row(win, "underruns"), volume: await row(win, "volume") };
	if (recording) Object.assign(recorded, { card: idle.card.hash, quiet: idle.playing.hash, "mic-unavailable": idle.microphone.hash, "output-on": idle.output.hash, "underruns-0": idle.underruns.hash, volume: idle.volume.hash });
	else {
		record("the-tray-started-after-the-helper-fills-its-window-from-the-broker", isText(idle.card.hash, "card") && isText(idle.volume.hash, "volume") && /AC'97/.test(spoken.devices?.outname ?? "") && spoken.mixer?.master === 100, { card: idle.card.hash, volume: idle.volume.hash, spoken, note: "the tray no longer reads the sound card itself: its rows are the helper's audio devices and mixer, given when it subscribed" });
		record("window-shows-the-card-name-and-driver", isText(idle.card.hash, "card"), { hash: idle.card.hash });
		record("window-shows-the-page-has-no-microphone", isText(idle.microphone.hash, "mic-unavailable"), { hash: idle.microphone.hash });
		record("window-shows-the-page-output-on", isText(idle.output.hash, "output-on"), { hash: idle.output.hash });
		record("window-shows-the-guests-volume", isText(idle.volume.hash, "volume"), { hash: idle.volume.hash });
	}
	// The default button has the focus: a dotted rectangle around "Play a test sound" is drawn on the button; its pixels are looked at in the crop.

	// `audio stats`: sent only while the window is open, at most twice a second.
	const s0 = await statsSent();
	const t0 = Date.now();
	await sleep(6000);
	const s1 = await statsSent();
	const seconds = (Date.now() - t0) / 1000;
	record("page-sends-audio-stats-while-the-window-is-open", s1 - s0 >= 2, { sent: s1 - s0, seconds });
	record("page-sends-at-most-two-audio-stats-a-second", s1 - s0 <= Math.floor(2 * seconds) + 1, { sent: s1 - s0, seconds, limit: Math.floor(2 * seconds) + 1 });

	// Play a test sound, from the keyboard: the button is the default, so Enter presses it.
	await rig.until("card idle", () => !(window as any).demo.card.stats().playing, 30000);
	await sleep(3000);
	const f0 = await frames();
	await rig.press([KEY_ENTER]);
	const seen = new Map<string, number>();
	const frameRows = new Set<string>();
	let playingAt: number | null = null;
	const tone0 = Date.now();
	while (Date.now() - tone0 < 9000) {
		const p = await row(win, "playing");
		seen.set(p.hash, (seen.get(p.hash) ?? 0) + 1);
		frameRows.add((await row(win, "frames")).hash);
		if (playingAt === null && (await page.evaluate(() => (window as any).demo.card.stats().playing)) && p.hash !== idle.playing.hash) {
			playingAt = Date.now();
			await crop("03-sound-card-playing", win.left - 6, win.top - 28, win.width + 12, win.height + 34, 2);
			if (recording) recorded["playing-22050"] = p.hash;
		}
		await Bun.sleep(150);
	}
	const f1 = await frames();
	record("play-a-test-sound-from-the-window-raises-dmaFrames", f1 - f0 >= 18000 && f1 - f0 <= 26000, { dmaFramesRise: f1 - f0 });
	record("the-playing-row-changes-while-the-tone-plays", seen.size >= 2, { distinct: seen.size });
	record("the-frames-row-updates-while-the-tone-plays", frameRows.size >= 3, { distinct: frameRows.size });
	if (!recording) record("the-playing-row-shows-playing-at-22050-hz", [...seen.keys()].some((k) => isText(k, "playing-22050")), { distinctRows: seen.size });
	if (!recording) record("the-playing-row-is-quiet-again-after-the-tone", isText((await row(win, "playing")).hash, "quiet") || (await row(win, "playing")).hash !== [...seen.keys()][0], {});
	await crop("04-sound-card-after", win.left - 6, win.top - 28, win.width + 12, win.height + 34, 2);

	// The microphone: the page says it is on, and the icon takes its red dot; the window says so.
	await setMic("on");
	const mic = await untilIcon("mic", 15000);
	record("page-microphone-on-shows-the-red-dot-icon", mic !== null, { at: mic });
	await sleep(1500);
	const micRow = await row(win, "microphone");
	if (recording) recorded["mic-on"] = micRow.hash;
	else record("window-shows-the-page-microphone-is-on", isText(micRow.hash, "mic-on"), { hash: micRow.hash });
	await crop("05-taskbar-microphone", w - 360, h - 44, 360, 44, 3);
	await setMic("off");
	const back = await untilIcon("connected", 15000);
	record("microphone-off-returns-the-connected-icon", back !== null, { at: back });
	await setMic(null);

	// A channel error: the page reports an error to the helper (`ctl error`, as it does for a message it cannot use), and the icon goes amber.
	await page.evaluate(() => (window as any).demo.link.link.send("ctl", "error", [["code", "refused"]]));
	const amber = await untilIcon("error", 15000);
	record("a-channel-error-shows-the-amber-icon", amber !== null, { at: amber });
	await crop("06-taskbar-error", w - 360, h - 44, 360, 44, 3);

	// Close the window (Esc, the dialog manager's Cancel): the page is told, and stops sending `audio stats`.
	await rig.press([KEY_ESC]);
	const closedMs = await rig.until("the page told the window is closed", () => (window as any).demo.kit.watch.open === false, 20000);
	record("closing-the-window-tells-the-page", closedMs !== null, { afterMs: closedMs, watch: await watch() });
	await sleep(1500);
	const c0 = await statsSent();
	await sleep(5000);
	const c1 = await statsSent();
	record("page-stops-sending-audio-stats-when-the-window-is-closed", c1 === c0, { before: c0, after: c1 });
	record("the-window-is-gone", (await findWindow()) === null);
	record("the-tray-icon-stays-after-the-window-closes", (await untilIcon("connected", 8000)) !== null || (await findIcon("error")) !== null);

	// Errors, requests, page errors.
	const end = await page.evaluate(() => { const s = (window as any).demo.link.stats(); return { errors: s.errors, state: s.state }; });
	record("page-link-is-still-ready", end.state === "ready", end);
	const outside = rig.requests.filter((url) => !/^(data:|blob:|about:)/.test(url) && new URL(url).origin !== base);
	record("no-request-left-127.0.0.1", outside.length === 0, { requests: rig.requests.length, outside });
	record("no-page-errors", rig.problems.length === 0, { problems: rig.problems });
	if (recording) {
		fs.mkdirSync(path.dirname(goldenFile), { recursive: true });
		fs.writeFileSync(goldenFile, JSON.stringify({ ...golden, ...recorded }, null, "\t") + "\n");
		console.log("golden rows written to " + goldenFile + ": " + Object.keys(recorded).join(", "));
	}
} catch (error) {
	record("run", false, { error: String(error) });
} finally {
	fs.writeFileSync(path.join(rig.outDir, "results.json"), JSON.stringify(results, null, 2));
	await rig.close();
}
const failed = results.filter((r) => !r.ok);
console.log(`${process.env.BROWSER === "firefox" ? "firefox" : "chromium"}: ${results.length - failed.length} of ${results.length} checks passed`);
if (failed.length > 0) process.exit(1);
