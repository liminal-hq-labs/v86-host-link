// The demo's audio glue: the sound card (Quill's built `ac97.js`, loaded at run time from the staged machine when it is there) and the host link
// meet here and nowhere else (PAGE-2). It draws the Audio rows and the Audio panel, keeps the guest's volume in step on request, shows the
// badge, plays the test sound and tells the guest what the page's output is. The rules are pure functions in rules.js.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { hasChannel, hasFeature, hostFields, parseCaps, parseDevices, parseMixer, parsePlayed, parseWatch, playFields, setFields, statsFields } from "/page/host-link.js";
import { badgeVisible, codecWrite, count, createStep, describeCard, describePc, hostOutput, mixerMessage, playTracker, sliderMoved, speakerVolume, switchedOff, switchedOn, unmuteRequest } from "./rules.js";

// Every visible string of the audio glue is here.
export const messages = {
	panel: "Audio",
	soundOn: "Sound on",
	soundOff: "Sound off",
	soundOnTitle: "Select to mute the sound.",
	soundOffTitle: "Select to turn the sound on.",
	volume: "Volume",
	badge: "Muted in the PC",
	badgeTitle: "The PC has muted its own sound. Select to unmute it.",
	badgeHint: "Muted in the PC. Open its Volume Control to unmute it.",
	step: "Keep in step with the PC's volume",
	stepNoHelper: "Needs the PC's helper with its audio module.",
	stepNoMixer: "The PC's sound driver has no volume control",
	stepOn: "The PC's volume follows the slider, and the slider follows the PC.",
	test: "Play a test sound",
	testNoHelper: "Needs the PC's helper with its audio module.",
	testing: "Playing a one-second tone in the PC…",
	testCounted: "The card counted {total}. The tone is one second at 22,050 Hz.",
	testFailed: "The PC could not play it.",
	testSilent: "The PC played it, but the card counted no frames.",
	rows: { audio: "Audio", pc: "PC sound" },
	terms: {
		waiting: "waiting for the machine",
		playing: "playing",
		idle: "idle",
		buffer: "buffer",
		frame: "frame",
		starved: "starved",
		output: "Output",
		underrun: "underrun",
		none: "none",
		pcVolume: "PC volume",
		master: "master",
		wave: "wave",
		muted: "muted",
		noPcAudio: "the helper has not said yet",
		noName: "a sound device",
		driver: "driver",
		out: "out",
		in: "in",
		emptyMixer: "its Volume Control is empty.",
		mixer: "mixer",
		noLevels: "no levels",
		line: "line",
	},
};
const t = messages;
const $ = (selector) => document.querySelector(selector);

const kit = {
	card: null,
	context: null,
	module: null,
	demo: null,
	prefs: { volume: 70, muted: false },
	step: createStep(),
	pc: { devices: null, mixer: null },
	codecLog: [],
	tracker: playTracker(),
	lastHost: null,
	test: null,
	lastTest: null,
	sinkBusy: false,
	sink: null,
	lastSink: 0,
	sent: {},
	// HL-30: the guest's sound card window (HLTRAY.EXE) says it is open with `audio watch`; the page then sends `audio stats`.
	watch: { open: false, openedAt: 0, lastStats: 0 },
	// Test only: what `audio host` says the microphone is, in place of `unavailable` (the demo has no microphone); the harness sets it.
	micTest: null,
};

// ---- the guest's sound card window (HL-30) ----

/** How long after its last `open` the page believes the window is still open, and the least time between two `audio stats`. */
const WATCH_HOLD_MS = 15000;
const STATS_EVERY_MS = 500;

// ---- the card ----

export async function loadCard() {
	try {
		return await import("/machine/lib/ac97.js");
	} catch {
		return null;
	}
}

/** Adds the card to the machine that has not started yet. `module` is what `loadCard` gave. */
export function attachCard(demo, manifest, module) {
	kit.demo = demo;
	demo.kit = kit;
	if (!module) return null;
	try {
		kit.context = typeof AudioContext === "function" ? new AudioContext({ sampleRate: 48000, latencyHint: "interactive" }) : null;
	} catch {
		kit.context = null;
	}
	kit.card = module.attachAc97(demo.emulator, {
		state: manifest.audio || null,
		volume: kit.prefs.volume / 100,
		context: kit.context,
		onCodec: (register, value) => {
			kit.codecLog.push({ t: Math.round(performance.now()), register, value });
			if (register === 0x02) applyStep(codecWrite(kit.step, value, performance.now()));
		},
	});
	demo.card = kit.card;
	if (kit.context) kit.context.addEventListener("statechange", () => (kit.lastHost = null));
	$("[data-kit]").hidden = false;
	for (const node of document.querySelectorAll("[data-kit-text]")) node.textContent = t[node.dataset.kitText];
	for (const [key, title] of Object.entries(t.rows)) {
		const dt = document.createElement("dt");
		dt.textContent = title;
		const dd = document.createElement("dd");
		dd.dataset.row = key;
		kit[key + "Row"] = dd;
		$("[data-rows]").append(dt, dd);
	}
	$("[data-kit-sound]").addEventListener("click", onSound);
	$("[data-kit-volume]").addEventListener("input", onSlider);
	$("[data-kit-step]").addEventListener("change", onStep);
	$("[data-kit-badge]").addEventListener("click", onBadge);
	$("[data-kit-test]").addEventListener("click", onTest);
	return kit.card;
}

// ---- the link ----

/** What the helper listed (`audio`, `audio-set`, `audio-play`) and whether the page lists `audio` too. */
function peer() {
	const link = kit.demo.link;
	const s = link && link.stats();
	if (!s || s.state !== "ready" || !s.peer) return null;
	const caps = parseCaps(s.peer.caps);
	if (!hasChannel(caps, "audio") || !parseCaps(link.link.caps).channels.has("audio")) return null;
	return { set: hasFeature(caps, "audio-set"), play: hasFeature(caps, "audio-play") };
}

export function onMessage(m) {
	if (m.channel !== "audio") return;
	if (m.op === "devices") kit.pc.devices = parseDevices(m);
	else if (m.op === "mixer") {
		const mixer = parseMixer(m);
		if (!mixer) return;
		kit.pc.mixer = mixer;
		applyStep(mixerMessage(kit.step, mixer, performance.now()));
	} else if (m.op === "watch") {
		const state = parseWatch(m);
		if (state === null) return;
		const now = performance.now();
		kit.watch.open = state === "open";
		if (kit.watch.open) kit.watch.openedAt = now;
		// Every `watch` asks for the page's `audio host`; a window that has just opened gets its first `audio stats` at once.
		kit.lastHost = null;
		if (kit.watch.open) kit.watch.lastStats = 0;
	} else if (m.op === "played") {
		const played = parsePlayed(m);
		if (played && kit.test && played.sound === "test") {
			kit.test.played = played.ok;
			if (!played.ok) finishTest(t.testFailed);
		}
	}
}

function send(op, fields) {
	if (!peer()) return null;
	kit.sent[op] = (kit.sent[op] || 0) + 1;
	return kit.demo.link.send("audio", op, fields);
}

// ---- the slider, Keep in step and the speaker ----

const slider = () => Number($("[data-kit-volume]").value);

function applyStep(result) {
	kit.step = result.state;
	if (result.slider !== undefined) {
		$("[data-kit-volume]").value = String(result.slider);
		kit.prefs.volume = result.slider;
	}
	if (result.set) send("set", setFields(result.set));
	if (result.slider !== undefined) applySpeaker();
}

function applySpeaker() {
	if (!kit.card) return;
	kit.card.setVolume(speakerVolume(kit.step.on, kit.prefs.volume));
	kit.card.setMuted(kit.prefs.muted);
}

function onSlider() {
	kit.prefs.volume = slider();
	applySpeaker();
	applyStep(sliderMoved(kit.step, kit.prefs.volume, performance.now()));
	kit.lastHost = null;
}

function onStep(event) {
	applyStep(event.target.checked ? switchedOn(kit.step, kit.prefs.volume, performance.now()) : switchedOff(kit.step));
	applySpeaker();
}

async function onSound() {
	const running = kit.context && kit.context.state === "running";
	kit.prefs.muted = running ? !kit.prefs.muted : false;
	applySpeaker();
	if (kit.card && !kit.prefs.muted) await kit.card.resume();
	kit.lastHost = null;
}

// ---- the badge and the test sound ----

function onBadge() {
	const codec = kit.card && kit.card.codec && kit.card.codec();
	if (peer() && peer().set) send("set", setFields(unmuteRequest(codec)));
}

function onTest() {
	if (!peer() || !peer().play) return;
	const before = kit.card.stats().counters.dmaFrames;
	const now = performance.now();
	kit.test = { before, last: before, stableSince: now, startedAt: now, played: null };
	kit.lastTest = null;
	$("[data-kit-test-note]").textContent = t.testing;
	send("play", playFields("test"));
}

function finishTest(text) {
	if (!kit.test) return;
	kit.lastTest = { ...kit.test, text };
	kit.test = null;
	$("[data-kit-test-note]").textContent = text;
}

/** Counts the test tone at the card: the frames it took from the guest's `play` until it stood still for a second and a half. */
function watchTest(now) {
	const test = kit.test;
	if (!test) return;
	const frames = kit.card.stats().counters.dmaFrames;
	if (frames !== test.last) {
		test.last = frames;
		test.stableSince = now;
	}
	test.total = frames - test.before;
	if ((test.played && now - test.stableSince > 1500) || now - test.startedAt > 40000) {
		finishTest(test.total > 0 ? t.testCounted.replace("{total}", count(test.total, t.terms.frame)) : t.testSilent);
	}
}

// ---- drawing ----

export function render() {
	const card = kit.card;
	if (!card) return;
	const now = performance.now();
	const stats = card.stats();
	const codec = card.codec ? card.codec() : null;
	kit.tracker.observe(stats, now);
	// Audio row: the card, from its own counters; the sink's numbers come back later and are kept for the next drawing.
	if (now - kit.lastSink > 500 && !kit.sinkBusy) {
		kit.sinkBusy = true;
		kit.lastSink = now;
		card.sinkStats().then((sink) => (kit.sink = sink), () => {}).finally(() => (kit.sinkBusy = false));
	}
	kit.audioRow.textContent = describeCard(stats, kit.sink, codec, t.terms);
	kit.pcRow.textContent = describePc(kit.pc.devices, kit.pc.mixer, t.terms);
	const helper = peer();
	const on = kit.context && kit.context.state === "running" && !kit.prefs.muted;
	const soundButton = $("[data-kit-sound]");
	soundButton.textContent = on ? t.soundOn : t.soundOff;
	soundButton.title = on ? t.soundOnTitle : t.soundOffTitle;
	soundButton.setAttribute("aria-pressed", String(Boolean(on)));
	// The badge: a button when the helper can set the volume, a hint when it cannot.
	const show = badgeVisible(codec, kit.tracker.recent(now));
	const badge = $("[data-kit-badge]");
	const hint = $("[data-kit-hint]");
	badge.hidden = !(show && helper && helper.set);
	badge.textContent = t.badge;
	badge.title = t.badgeTitle;
	hint.hidden = !(show && !(helper && helper.set));
	hint.textContent = t.badgeHint;
	// Keep in step: greyed with the reason when there is nothing to keep in step with.
	const mixer = kit.pc.mixer;
	const usable = Boolean(helper && helper.set && mixer && mixer.lines > 0);
	const stepBox = $("[data-kit-step]");
	stepBox.disabled = !usable;
	if (!usable && kit.step.on) applyStep(switchedOff(kit.step)), (stepBox.checked = false);
	$("[data-kit-step-note]").textContent = usable ? (kit.step.on ? t.stepOn : "") : helper && helper.set ? (mixer ? t.stepNoMixer : "") : t.stepNoHelper;
	$("[data-kit-test]").disabled = !(helper && helper.play);
	if (!kit.test && !kit.lastTest) $("[data-kit-test-note]").textContent = helper && helper.play ? "" : t.testNoHelper;
	watchTest(now);
	// audio host: the page's output, microphone and volume, sent when they change (this demo has no microphone).
	if (helper) {
		const host = { output: hostOutput(kit.context ? kit.context.state : "closed", kit.prefs.muted), mic: kit.micTest || "unavailable", volume: kit.prefs.volume };
		const text = JSON.stringify(host);
		if (text !== kit.lastHost) {
			kit.lastHost = text;
			send("host", hostFields(host));
		}
	} else kit.lastHost = null;
	sendStats(now, stats);
}

/** `audio stats`, at most twice a second and only while the guest's sound card window is open (HL-30); it stops 15 s after the last `open`. */
function sendStats(now, stats) {
	const watch = kit.watch;
	if (watch.open && now - watch.openedAt > WATCH_HOLD_MS) watch.open = false;
	if (!watch.open || !peer() || now - watch.lastStats < STATS_EVERY_MS || !stats.counters) return;
	watch.lastStats = now;
	send("stats", statsFields({ frames: stats.counters.dmaFrames, underruns: kit.sink ? kit.sink.underrunEvents : 0, rate: stats.guestRate }));
}
