// The demo's system, log and power glue: the System and Log rows (asked and kept only while the panel is open), the switch for each channel group,
// and Shut down the PC with its confirmation and the ACPI watcher that says the machine is off. The link and the guest meet here and nowhere else
// (PAGE-2); the pure rules (which tokens a switch changes, the poll, the log buffer, the formatting) are exported and tested without a browser.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// The ACPI watcher follows Quill's power.js (SITE-40): v86 reports no power-off, but a guest that has finished shutting down writes the sleep-enable
// bit of the ACPI PM1a control register (port 0xB004), so the write is the proof.

import { hasChannel, hasFeature, logLevelFields, logWanted, memoryUsedPercent, parseCaps, parseLogLine, parsePowerEnding, parseSysInfo, powerRequest, sysGetDue, SYS_GET, SYS_GET_MS } from "/page/host-link.js";

// Every visible string of the system glue is here.
export const messages = {
	panel: "System and log",
	panelOpenHint: "Open to ask the PC about itself. Nothing is asked, and no log line is kept, while this is closed.",
	rows: { system: "System", log: "Log" },
	switches: "What the PC may share",
	switchesNote: "Turning one off sends a new hello, so the PC stops using that channel at once.",
	groups: { clip: "Clipboard", audio: "Audio", sys: "System and log", power: "Power" },
	groupNoAudio: "Audio (this page has no sound card)",
	power: "Power",
	shutdown: "Shut down the PC",
	shutdownConfirm: "Shut the PC down now? Programs in it may ask to save their work.",
	shutdownYes: "Shut down",
	shutdownNo: "Cancel",
	shutdownNeedsHelper: "Needs the PC's helper with its power module, and the Power switch on.",
	shutdownAsking: "Asking the PC to shut down…",
	shutdownRefused: "The PC refused to shut down.",
	shutdownNoAnswer: "The PC did not answer.",
	ending: { shutdown: "The PC says it is shutting down.", logoff: "The PC says it is logging off.", end: "The PC says its session is ending." },
	off: "The PC has powered off. Reload the page to start it again.",
	copy: "Copy the log",
	copied: "Copied {n} lines.",
	copyFailed: "Could not copy.",
	level: "Show",
	levels: { info: "everything", warn: "warnings and errors", error: "errors only" },
	empty: "Nothing yet.",
	closedNote: "Closed.",
	waiting: "Waiting for the PC…",
	noSys: "The PC's helper has no system module, or the System and log switch is off.",
	noLog: "No log yet.",
	noIdle: "no processor figure",
	idle: "idle {n} %",
	up: "up {time}",
	memory: "memory {free} of {total} MiB free",
	clock: "clock {clock}",
	zone: "UTC{offset}{name}",
	lines: "{n} lines",
};

const format = (text, values) => text.replace(/\{(\w+)\}/g, (_, key) => String(values[key]));

// ---- pure rules ----

export const GROUPS = [
	{ key: "clip", channels: ["clip"], defaults: [] },
	{ key: "audio", channels: ["audio"], defaults: [] },
	{ key: "sys", channels: ["sys", "log"], defaults: ["sys", "log"] },
	{ key: "power", channels: ["power"], defaults: ["power"] },
];

// The channel a `caps` token belongs to: `audio`, `audio.2` and `audio-set` are all `audio`.
export const channelOf = (token) => token.split(/[.-]/)[0];

// Which switches a page's `caps` start with: a group is on when its channel is listed. System and log and Power are on by default (PAGE-3, Quill SITE-124);
// Clipboard and Audio follow what the page already lists, so a page with no sound card has no audio switch to turn on.
export function initialSwitches(tokens) {
	const have = new Set(tokens.map(channelOf));
	return Object.fromEntries(GROUPS.map((group) => [group.key, group.defaults.length > 0 || group.channels.some((channel) => have.has(channel))]));
}

// `tokens` with each group's channels set as the switches say: a group that is off loses every token of its channels (the bare name, versions and
// features); one that is on keeps what it has and gains its defaults when it has none.
export function capsFor(tokens, switches) {
	const out = [];
	for (const token of tokens) {
		const group = GROUPS.find((candidate) => candidate.channels.includes(channelOf(token)));
		if (!group || switches[group.key]) out.push(token);
	}
	for (const group of GROUPS) {
		if (!switches[group.key]) continue;
		for (const channel of group.defaults) if (!out.some((token) => channelOf(token) === channel)) out.push(channel);
	}
	return out;
}

// What the switches had removed, so turning one back on restores exactly the tokens (and their versions) the page began with.
export function switchBoard(initial) {
	const base = [...initial];
	const state = initialSwitches(base);
	return {
		switches: state,
		set(key, on) {
			state[key] = on;
			return this.tokens();
		},
		// The page's own list with this board applied: a group the board turned off loses its tokens, one turned on gets them back.
		tokens() {
			const all = [...base];
			for (const group of GROUPS) for (const channel of group.defaults) if (!all.some((token) => channelOf(token) === channel)) all.push(channel);
			return capsFor(all, state);
		},
	};
}

// A timer that asks once a second while it is open and not at all otherwise: `open` asks at once and starts the interval, `close` clears it.
export function createPoller(ask, timers = { setInterval: (...a) => setInterval(...a), clearInterval: (...a) => clearInterval(...a) }, every = SYS_GET_MS) {
	let handle = null;
	return {
		open() {
			if (handle !== null) return;
			ask();
			handle = timers.setInterval(ask, every);
		},
		close() {
			if (handle === null) return;
			timers.clearInterval(handle);
			handle = null;
		},
		get running() {
			return handle !== null;
		},
	};
}

// The last `max` lines, kept only while the panel is open: `close` forgets them.
export function createLogBuffer(max = 200) {
	let lines = [];
	let open = false;
	return {
		open() {
			open = true;
		},
		close() {
			open = false;
			lines = [];
		},
		push(line) {
			if (!open) return false;
			lines.push(line);
			if (lines.length > max) lines = lines.slice(lines.length - max);
			return true;
		},
		get lines() {
			return lines.slice();
		},
		text(wanted = "info") {
			return lines
				.filter((line) => logWanted(line, wanted))
				.map((line) => `${line.level.padEnd(5)} ${line.src || "-"}: ${line.text}`)
				.join("\n");
		},
	};
}

export function uptimeText(seconds) {
	const days = Math.floor(seconds / 86400);
	const hours = Math.floor((seconds % 86400) / 3600);
	const minutes = Math.floor((seconds % 3600) / 60);
	const parts = [];
	if (days) parts.push(`${days} d`);
	if (days || hours) parts.push(`${hours} h`);
	parts.push(`${days || hours ? String(minutes).padStart(2, "0") : minutes} min`);
	if (!days && !hours && !minutes) return `${seconds % 60} s`;
	return parts.join(" ");
}

// `bias` is minutes west of UTC, so UTC-5 is 300.
export function offsetText(bias) {
	if (bias === 0) return "±0";
	const sign = bias > 0 ? "−" : "+";
	const minutes = Math.abs(bias);
	const hours = Math.floor(minutes / 60);
	return sign + hours + (minutes % 60 ? ":" + String(minutes % 60).padStart(2, "0") : "");
}

// The words of the System row for one `sys info`, one line each.
export function systemLines(info) {
	const free = Math.round(info.memfree / 1024);
	const total = Math.round(info.memtotal / 1024);
	return {
		os: `${info.os}, ${info.app}`,
		uptime: format(messages.up, { time: uptimeText(info.uptime) }),
		memory: format(messages.memory, { free, total }),
		memoryUsed: memoryUsedPercent(info),
		idle: info.idle === undefined ? messages.noIdle : format(messages.idle, { n: info.idle }),
		clock: format(messages.clock, { clock: info.clock.replace("T", " ") }) + ", " + format(messages.zone, { offset: offsetText(info.bias), name: info.zone ? " " + info.zone : "" }),
	};
}

// Whether the Shut down the PC button can be used: the link is up, the page lists `power` and the PC has the module with `power-shutdown`.
export function canShutDown(stats, pageCaps) {
	if (!stats || stats.state !== "ready" || !stats.peer) return false;
	const peer = parseCaps(stats.peer.caps);
	const page = parseCaps(pageCaps);
	return hasChannel(peer, "power") && hasChannel(page, "power") && hasFeature(peer, "power-shutdown");
}

// ---- the ACPI watcher (Quill's power.js) ----

const PM1A_CONTROL = 0xb004;
const SLP_EN = 0x2000;

// Calls `onOff(reason)` once, with "acpi" (the guest wrote the sleep-enable bit) or "stopped" (the emulator was stopped). Returns a function that
// puts the port handlers back. It reaches into v86's cpu, which this page pins (0.5.473); when the ports are not there only "stopped" is reported.
export function watchPower(emulator, onOff) {
	let live = true;
	let told = false;
	let ran = false;
	const restore = [];
	const tell = (reason) => {
		if (!live || told) return;
		told = true;
		// Out of the emulator's own loop, which is the caller of a port write.
		setTimeout(() => live && onOff(reason), 0);
	};
	emulator.add_listener("emulator-started", () => (ran = true));
	emulator.add_listener("emulator-stopped", () => ran && tell("stopped"));
	let wrapped = false;
	const wrapPorts = () => {
		if (wrapped || !live) return;
		try {
			const ports = emulator.v86.cpu.io.ports;
			const wrap = (port, width, bit) => {
				const slot = ports[port];
				const original = slot && slot[width];
				if (typeof original !== "function") return;
				slot[width] = function (value) {
					if (value & bit) tell("acpi");
					return original.apply(this, arguments);
				};
				restore.push(() => (slot[width] = original));
			};
			wrap(PM1A_CONTROL, "write16", SLP_EN);
			wrap(PM1A_CONTROL, "write32", SLP_EN);
			wrap(PM1A_CONTROL + 1, "write8", SLP_EN >> 8);
			wrapped = true;
		} catch {
			// Another build of v86: the stop event alone still works.
		}
	};
	emulator.add_listener("emulator-started", wrapPorts);
	wrapPorts();
	return () => {
		live = false;
		for (const undo of restore) undo();
	};
}

// ---- the page's part ----

const $ = (selector) => document.querySelector(selector);
const sys = {
	demo: null,
	board: null,
	log: createLogBuffer(200),
	open: false,
	level: "info",
	info: null,
	infoAt: null,
	lastAsked: null,
	asked: 0,
	pendingShutdown: null,
	off: null,
	poller: null,
};

function say(selector, text) {
	const node = $(selector);
	if (node) node.textContent = text;
}

// One `sys get`, and only while the panel is open. The interval keeps the cadence; the guard keeps a panel opened and closed in a hurry to the same
// one request a second (a tenth of a second of timer jitter is allowed).
function ask() {
	const link = sys.demo?.link;
	if (!link || !sys.open) return;
	const now = performance.now();
	if (!sysGetDue(sys.lastAsked, now + 100)) return;
	const negotiated = link.link.negotiated();
	if (link.stats().state !== "ready" || !negotiated || !negotiated.channels.has("sys")) {
		renderSystem();
		return;
	}
	sys.lastAsked = now;
	sys.asked++;
	link.send(...SYS_GET);
}

function renderSystem() {
	const node = $("[data-sys-system]");
	if (!node) return;
	if (!sys.open) {
		node.replaceChildren();
		return;
	}
	if (!sys.info) {
		const stats = sys.demo?.link?.stats();
		node.replaceChildren(Object.assign(document.createElement("span"), { textContent: stats?.peer ? messages.noSys : messages.waiting }));
		return;
	}
	const lines = systemLines(sys.info);
	const spans = Object.entries({ os: lines.os, uptime: lines.uptime, memory: lines.memory, idle: lines.idle, clock: lines.clock }).map(([key, text]) => {
		const span = document.createElement("span");
		span.dataset.sysField = key;
		span.textContent = text;
		return span;
	});
	node.replaceChildren(...spans);
}

function renderLog() {
	const node = $("[data-sys-log]");
	if (!node) return;
	node.textContent = sys.open ? sys.log.text(sys.level) || messages.noLog : "";
	node.scrollTop = node.scrollHeight;
	say("[data-sys-count]", sys.open ? format(messages.lines, { n: sys.log.lines.length }) : "");
}

function renderPower() {
	const link = sys.demo?.link;
	const stats = link?.stats();
	const usable = !sys.off && canShutDown(stats, link?.link.caps ?? "");
	const button = $("[data-sys-shutdown]");
	if (!button) return;
	button.disabled = !usable;
	say("[data-sys-power-hint]", usable || sys.off || sys.pendingShutdown ? "" : messages.shutdownNeedsHelper);
}

export function render() {
	renderPower();
}

function setOpen(open) {
	if (sys.open === open) return;
	sys.open = open;
	if (open) {
		sys.log.open();
		sys.poller.open();
	} else {
		sys.poller.close();
		sys.log.close();
		sys.info = null;
	}
	renderSystem();
	renderLog();
}

function applyCaps() {
	const link = sys.demo.link;
	link.setCaps(sys.board.tokens());
	renderPower();
	if (sys.open) {
		renderSystem();
		ask();
	}
}

// Called for every message from the guest.
export function onMessage(m) {
	if (m.channel === "sys") {
		const info = parseSysInfo(m);
		if (info && sys.open) {
			sys.info = info;
			sys.infoAt = performance.now();
			renderSystem();
		}
	} else if (m.channel === "log") {
		const line = parseLogLine(m);
		if (line && sys.log.push(line)) renderLog();
	} else if (m.channel === "power") {
		const ending = parsePowerEnding(m);
		if (ending) {
			say("[data-sys-power-note]", messages.ending[ending.kind]);
			sys.demo.sys.ending = { kind: ending.kind, at: performance.now() };
			if (sys.pendingShutdown) sys.pendingShutdown.answered = "ending";
		}
	} else if (m.channel === "ctl" && m.op === "error" && sys.pendingShutdown && Number(m.fields.id) === sys.pendingShutdown.id) {
		sys.pendingShutdown.answered = m.fields.code;
		say("[data-sys-power-note]", messages.shutdownRefused);
	}
}

function confirmShutdown(show) {
	$("[data-sys-confirm]").hidden = !show;
	$("[data-sys-shutdown]").hidden = show;
	if (show) $("[data-sys-yes]").focus();
}

function shutDown() {
	const link = sys.demo.link;
	confirmShutdown(false);
	if (!canShutDown(link.stats(), link.link.caps)) return;
	const id = link.send(...powerRequest("shutdown"));
	sys.pendingShutdown = { id, at: performance.now(), answered: null };
	sys.demo.sys.shutdownAt = Date.now();
	say("[data-sys-power-note]", messages.shutdownAsking);
	nudge(0);
	setTimeout(() => {
		if (sys.pendingShutdown && sys.pendingShutdown.answered === null && !sys.off) say("[data-sys-power-note]", messages.shutdownNoAnswer);
	}, 15000);
}

// ReactOS in v86 accepts `ExitWindowsEx` and then does nothing until a byte arrives on COM1 (measured: with the panel closed and the page quiet it waited
// for minutes; one byte from the page started the shutdown within seconds). Any message does it, so while the PC is shutting down the page sends a harmless
// one (`ctl resume` for the file channel, which the helper ignores) every two seconds, up to eight times, until the machine is off.
function nudge(count) {
	if (count >= 8) return;
	setTimeout(() => {
		if (sys.off) return;
		sys.demo.link.send("ctl", "resume", [["channel", "file"]]);
		nudge(count + 1);
	}, 2000);
}

function poweredOff(reason) {
	sys.off = { reason, at: Date.now() };
	sys.demo.sys.off = sys.off;
	say("[data-sys-power-note]", messages.off);
	renderPower();
	// The guest spins in its ACPI loop; the machine is off, so stop it rather than leave it burning a core.
	try {
		sys.demo.emulator.stop();
	} catch {
		// Already stopped.
	}
}

// Copies the lines the Log row shows.
async function copyLog() {
	const text = sys.log.text(sys.level);
	try {
		await navigator.clipboard.writeText(text);
		say("[data-sys-copy-note]", format(messages.copied, { n: text ? text.split("\n").length : 0 }));
	} catch {
		say("[data-sys-copy-note]", messages.copyFailed);
	}
}

// Draws the parts of the page this glue owns and joins them to the link. `demo` is `window.demo`, with its link already attached.
export function attach(demo) {
	sys.demo = demo;
	sys.board = switchBoard(demo.link.link.caps.split(",").filter(Boolean));
	sys.poller = createPoller(ask);
	demo.sys = {
		state: sys,
		get open() {
			return sys.open;
		},
		setOpen,
		poller: sys.poller,
		board: sys.board,
		shutDown,
		ending: null,
		off: null,
		shutdownAt: null,
		copyLog,
	};
	for (const node of document.querySelectorAll("[data-sys-text]")) node.textContent = messages[node.dataset.sysText];
	const rows = document.querySelector("[data-sys-rows]");
	for (const [key, title] of Object.entries(messages.rows)) {
		const dt = document.createElement("dt");
		dt.textContent = title;
		const dd = document.createElement("dd");
		dd.dataset.row = key;
		dd.dataset.sysRow = key;
		if (key === "system") dd.dataset.sysSystem = "";
		else dd.dataset.sysLogRow = "";
		rows.append(dt, dd);
	}
	// The Log row holds the lines, the level and the Copy button.
	const logRow = rows.querySelector("[data-sys-log-row]");
	const pre = document.createElement("pre");
	pre.dataset.sysLog = "";
	pre.tabIndex = 0;
	const level = document.createElement("select");
	level.dataset.sysLevel = "";
	level.setAttribute("aria-label", messages.level);
	for (const [key, text] of Object.entries(messages.levels)) level.add(new Option(text, key));
	const copy = document.createElement("button");
	copy.type = "button";
	copy.dataset.sysCopy = "";
	copy.textContent = messages.copy;
	const count = Object.assign(document.createElement("span"), { className: "note" });
	count.dataset.sysCount = "";
	const copyNote = Object.assign(document.createElement("span"), { className: "note" });
	copyNote.dataset.sysCopyNote = "";
	copyNote.setAttribute("role", "status");
	const tools = Object.assign(document.createElement("div"), { className: "buttons" });
	tools.append(level, copy, count, copyNote);
	logRow.append(pre, tools);
	level.addEventListener("change", () => {
		sys.level = level.value;
		// The least severe line the page wants: the guest's modules keep their own lines to it, and the page filters the rest.
		sys.demo.link.send("log", "level", logLevelFields(level.value));
		renderLog();
	});
	copy.addEventListener("click", copyLog);

	const switches = $("[data-sys-switches]");
	for (const group of GROUPS) {
		const label = document.createElement("label");
		label.className = "switch";
		const box = document.createElement("input");
		box.type = "checkbox";
		box.dataset.sysSwitch = group.key;
		box.checked = sys.board.switches[group.key];
		const absent = group.key === "audio" && !box.checked;
		box.disabled = absent;
		const text = document.createElement("span");
		text.textContent = absent ? messages.groupNoAudio : messages.groups[group.key];
		label.append(box, text);
		switches.append(label);
		box.addEventListener("change", () => {
			sys.board.set(group.key, box.checked);
			applyCaps();
		});
	}
	// The defaults are the page's first `hello`: nothing is sent yet in a cold boot, where the link holds it until the guest has spoken.
	demo.link.setCaps(sys.board.tokens());

	const details = $("[data-sys]");
	details.addEventListener("toggle", () => setOpen(details.open));
	setOpen(details.open);
	$("[data-sys-shutdown]").addEventListener("click", () => confirmShutdown(true));
	$("[data-sys-yes]").addEventListener("click", shutDown);
	$("[data-sys-no]").addEventListener("click", () => confirmShutdown(false));
	confirmShutdown(false);
	watchPower(demo.emulator, poweredOff);
	renderPower();
}
