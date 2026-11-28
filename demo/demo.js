// The demo page: restores a v86 machine from a manifest, attaches the host link and shows what the link is doing. It makes no request
// outside its own origin. The harness reaches the machine and the link through `window.demo`.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { attach } from "/page/host-link.js";
// kit: begin
import * as kit from "./kit.js";
// kit: end
// sys: begin
import * as sys from "./kit-sys.js";
// sys: end

// Every visible string is here.
const messages = {
	title: "v86 Host Link demo",
	intro: "A Windows guest in v86 with the host link on its first serial port. Insert the disc, then start HOSTLINK.EXE from the Run box (Win+R).",
	diagnostics: "Diagnostics",
	clipboard: "Clipboard",
	media: "Removable media",
	textLabel: "Text",
	send: "Send to the PC clipboard",
	read: "Read the PC clipboard",
	mediaLabel: "Medium",
	insert: "Insert disc",
	eject: "Eject",
	kindDisc: "CD-ROM (HOSTLINK.ISO)",
	kindFloppy: "Floppy disk (HOSTLINK.IMG)",
	loading: "Loading the machine…",
	running: "Running. Select the screen to give it the keyboard.",
	failed: "Could not start: ",
	rows: { link: "Link", helper: "Helper", traffic: "Traffic", credit: "Credit", errors: "Errors", offer: "Offer" },
	state: { waiting: "waiting for the helper", quiet: "waiting for the guest to speak first", ready: "up", stalled: "up, waiting for credit", version: "a different version, so the link is off", closed: "off" },
	none: "none",
	noHelper: "no helper yet",
	noOffer: "no copy in the guest yet",
	offerOf: "the guest copied: ",
	sending: "Sending…",
	sent: "The PC has the text.",
	notSent: "The PC did not answer.",
	noLink: "The link is not up.",
	nothingToRead: "Copy something in the PC first.",
	reading: "Asking the PC…",
	got: "Read from the PC: ",
	inserting: "Inserting…",
	inserted: "Inserted: ",
	ejected: "Ejected.",
	insertFailed: "Could not insert: ",
};

const MEDIA = { cdrom: { label: messages.kindDisc, url: "/media/HOSTLINK.ISO" }, fda: { label: messages.kindFloppy, url: "/media/HOSTLINK.IMG" } };
const query = new URLSearchParams(location.search);
const $ = (selector) => document.querySelector(selector);
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const timing = { loadedAt: performance.now(), runningAt: null, helloAt: null };
const log = [];
const demo = { emulator: null, link: null, log, timing, messages, offer: null, lastRead: null };
window.demo = demo;

for (const node of document.querySelectorAll("[data-text]")) node.textContent = messages[node.dataset.text];
const status = (text) => ($("[data-status]").textContent = text);
const note = (selector, text) => ($(selector).textContent = text);
const rowNodes = {};
for (const [key, title] of Object.entries(messages.rows)) {
	const dt = document.createElement("dt");
	dt.textContent = title;
	const dd = document.createElement("dd");
	dd.dataset.row = key;
	rowNodes[key] = dd;
	$("[data-rows]").append(dt, dd);
}
for (const [key, medium] of Object.entries(MEDIA)) $("[data-media]").add(new Option(medium.label, key));

function codes(counts) {
	const entries = Object.entries(counts);
	return entries.length ? entries.map(([code, n]) => code + " " + n).join(", ") : messages.none;
}

function render() {
	// kit: begin
	kit.render();
	// kit: end
	// sys: begin
	sys.render();
	// sys: end
	const link = demo.link;
	if (!link) return;
	const s = link.stats();
	if (s.state === "ready" && timing.helloAt === null) timing.helloAt = performance.now();
	const state = s.state === "waiting" && s.bytesOut === 0 ? "quiet" : s.state;
	rowNodes.link.dataset.state = s.state;
	rowNodes.link.textContent = messages.state[state] + (s.peer ? ", " + s.peer.app : "");
	rowNodes.helper.textContent = s.peer ? s.peer.app + ", protocol " + s.peer.proto + ", caps " + (s.peer.caps.join(" ") || messages.none) : messages.noHelper;
	rowNodes.traffic.textContent = "in " + s.bytesIn + " bytes, " + s.messagesIn + " messages; out " + s.bytesOut + " bytes, " + s.messagesOut + " messages";
	rowNodes.credit.textContent = s.credit.available + " of " + s.credit.window + " bytes free, " + s.queued + " packets queued";
	const bad = Object.keys(s.errors).length + Object.keys(s.peerErrors).length > 0;
	rowNodes.errors.dataset.bad = String(bad);
	rowNodes.errors.textContent = "here " + codes(s.errors) + "; from the helper " + codes(s.peerErrors);
	rowNodes.offer.textContent = demo.offer ? messages.offerOf + Object.entries(demo.offer.fields).filter(([k]) => k !== "seq" && k !== "source").map(([k, v]) => k + " " + v).join(", ") : messages.noOffer;
}

// ---- the machine ----

// A state saved with COM1's interrupt still raised (Quill's staged desktop is one) never reads what the page sends, so the helper
// would hear nothing. This clears the emulated port's pending interrupts, through v86's internals (tied to the pinned 0.5.473).
function unstick() {
	const cpu = demo.emulator.v86.cpu;
	const uart = cpu.devices.uart0;
	uart.ints = 0;
	uart.iir = 1;
	cpu.device_lower_irq(uart.irq);
}
demo.unstick = unstick;

async function start() {
	status(messages.loading);
	const manifestUrl = new URL(query.get("manifest") || "/machine/web-manifest.json", location.href);
	if (manifestUrl.origin !== location.origin) throw new Error("the manifest must be on this origin");
	const manifest = await (await fetch(manifestUrl)).json();
	const partsUrl = new URL(manifest.parts + ".img.zst", manifestUrl);
	const parts = await (await fetch(new URL("manifest.json", partsUrl))).json();
	const { V86 } = await import("/v86/libv86.mjs");
	// kit: begin
	const cardModule = await kit.loadCard();
	// kit: end
	const emulator = new V86({
		wasm_path: "/v86/v86.wasm",
		bios: { url: "/v86/bios/seabios.bin" },
		vga_bios: { url: "/v86/bios/vgabios.bin" },
		memory_size: Number(query.get("ram") || 256) * 1048576,
		vga_memory_size: 8 * 1048576,
		screen: { container: $("[data-screen]") },
		hda: { url: partsUrl.href, async: true, size: parts.size, fixed_chunk_size: parts.chunk || manifest.chunk, use_parts: true },
		initial_state: { url: new URL(manifest.state, manifestUrl).href },
		acpi: true,
		autostart: true,
		disable_speaker: true,
	});
	demo.emulator = emulator;
	// kit: begin
	kit.attachCard(demo, manifest, cardModule);
	// kit: end
	// A restored machine has no helper until one is started, so the page waits for the guest to speak first ("cold").
	// kit: begin
	const caps = ["clip", "file", "time", "display", "audio"];
	// kit: end
	demo.link = attach(emulator, { mode: query.get("mode") || "cold", caps });
	// sys: begin
	// The System and log and Power switches add their tokens to the list above, and the Audio and Clipboard switches take them away (PAGE-3).
	sys.attach(demo);
	// sys: end
	demo.link.on("message", (m) => {
		// kit: begin
		kit.onMessage(m);
		// kit: end
		// sys: begin
		sys.onMessage(m);
		// sys: end
		const entry = { t: Math.round(performance.now()), channel: m.channel, op: m.op, fields: Object.fromEntries(m.fields), len: m.data.length, data: m.data };
		log.push(entry);
		if (log.length > 300) log.shift();
		if (m.channel === "clip" && m.op === "offer") demo.offer = entry;
		render();
	});
	emulator.add_listener("emulator-started", () => {
		timing.runningAt = performance.now();
		status(messages.running);
		if (query.has("unstick")) unstick();
	});
	setInterval(render, 250);
}

// ---- the clipboard ----

let seq = 100;
const waitFor = (test, ms) =>
	new Promise((resolve) => {
		const from = log.length;
		const end = performance.now() + ms;
		const poll = () => {
			const found = log.slice(Math.max(0, from - 1)).find(test);
			if (found) resolve(found);
			else if (performance.now() > end) resolve(null);
			else setTimeout(poll, 40);
		};
		poll();
	});

async function sendText() {
	const link = demo.link;
	if (!link || link.stats().state !== "ready") return note("[data-clip-note]", messages.noLink);
	note("[data-clip-note]", messages.sending);
	const bytes = encoder.encode($("[data-clip-text]").value);
	const n = ++seq;
	const reply = waitFor((m) => m.channel === "clip" && (m.op === "ok" || m.op === "refused") && m.fields.seq === String(n), 15000);
	link.send("clip", "set", [["seq", n], ["formats", "text"]]);
	link.send("clip", "part", [["seq", n], ["fmt", "text"]], bytes);
	const got = await reply;
	note("[data-clip-note]", got && got.op === "ok" ? messages.sent : messages.notSent);
}

async function readText() {
	const link = demo.link;
	if (!link || link.stats().state !== "ready") return note("[data-clip-note]", messages.noLink);
	if (!demo.offer || demo.offer.fields.text === undefined) return note("[data-clip-note]", messages.nothingToRead);
	note("[data-clip-note]", messages.reading);
	const want = demo.offer.fields.seq;
	const reply = waitFor((m) => m.channel === "clip" && m.op === "data" && m.fields.fmt === "text" && m.fields.seq === want, 15000);
	link.send("clip", "get", [["seq", want], ["fmt", "text"]]);
	const got = await reply;
	if (!got) return note("[data-clip-note]", messages.notSent);
	demo.lastRead = decoder.decode(got.data);
	$("[data-clip-text]").value = demo.lastRead;
	note("[data-clip-note]", messages.got + got.len + " bytes");
}

// ---- the media ----

async function insert() {
	const kind = $("[data-media]").value;
	const medium = MEDIA[kind];
	note("[data-media-note]", messages.inserting);
	try {
		const response = await fetch(medium.url);
		if (!response.ok) throw new Error(response.status + " " + medium.url);
		const buffer = await response.arrayBuffer();
		await (kind === "cdrom" ? demo.emulator.set_cdrom({ buffer }) : demo.emulator.set_fda({ buffer }));
		note("[data-media-note]", messages.inserted + medium.label);
	} catch (error) {
		note("[data-media-note]", messages.insertFailed + error.message);
	}
}

function eject() {
	if (!demo.emulator) return;
	demo.emulator.eject_cdrom();
	demo.emulator.eject_fda();
	note("[data-media-note]", messages.ejected);
}

$("[data-send]").addEventListener("click", sendText);
$("[data-read]").addEventListener("click", readText);
$("[data-insert]").addEventListener("click", insert);
$("[data-eject]").addEventListener("click", eject);
demo.insert = insert;
demo.ready = start().catch((error) => {
	status(messages.failed + error.message);
	throw error;
});
