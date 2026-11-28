// The kit's audio rules as pure functions: the taper between the page's slider and the guest's mixer, the echo rules of Keep in step, the
// badge's rule and the text of the Audio rows. No DOM, no card, no link: kit.js joins them, and harness/rules.test.ts holds them to their rules.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

/** A codec write within this long of the page's own `audio set` that matches it is that request coming back, not the visitor (PAGE-4). */
export const ECHO_MS = 500;
/** How far, in percent of the mixer's range, a codec level may differ from what was asked and still be that request: the codec steps 1.5 dB, 3.2 percent of 46.5. */
export const ECHO_TOLERANCE = 4;
/** The master volume's range in the codec: 31 steps of 1.5 dB. */
export const ATTENUATION_DB = 46.5;
/** The badge stays up this long after the card last played, so a short sound that ended is still explained. */
export const PLAYED_WITHIN_MS = 2000;

const clamp = (n, low, high) => Math.min(high, Math.max(low, n));

// ---- the taper ----

// The page's slider is perceptual (the speaker's gain is the square of it); ReactOS's AC'97 driver turns the mixer's 0 to 65,535 into one
// attenuation step of 1.5 dB per 2,114 of it (measured: docs/audio-probe.md), so a mixer percent is a number of decibels, not an amplitude.
// The same slider position must be the same number of decibels in both places, so the page converts: 40 log10(slider) is the gain's decibels.

/** The mixer percent that attenuates the guest as much as the page's speaker gain (the slider squared) would: 100 is 0 dB, 0 is the codec's -46.5 dB. */
export function sliderToMixer(slider) {
	if (!(slider > 0)) return 0;
	return clamp(Math.round(100 * (1 + (40 * Math.log10(clamp(slider, 0, 100) / 100)) / ATTENUATION_DB)), 0, 100);
}

/** The slider position a mixer percent stands for: the inverse of `sliderToMixer`. The bottom of the mixer is the slider's 0. */
export function mixerToSlider(mixer) {
	if (!(mixer > 0)) return 0;
	return clamp(Math.round(100 * Math.pow(10, ((clamp(mixer, 0, 100) / 100 - 1) * ATTENUATION_DB) / 40)), 0, 100);
}

/** What a codec master or PCM register says, as a percent of the mixer's range: its attenuation, 0 to 31 steps, counted from the loudest. */
export function codecMixerPercent(value) {
	return Math.round((100 * (31 - (value & 31))) / 31);
}

/** The speaker gain's setting: held at 1 while the guest follows the slider (two gains in series must never both follow it), else the slider's. */
export function speakerVolume(keepInStep, slider) {
	return keepInStep ? 1 : clamp(slider, 0, 100) / 100;
}

// ---- Keep in step ----

/** `lastSet` is the page's latest request, `{ mixer, mute, at }`, kept for the echo test. */
export function createStep() {
	return { on: false, lastSet: null };
}

/** The request for a slider position, with the state that remembers it. Off, or without a mixer to ask, nothing is sent. */
function ask(state, slider, now) {
	const mixer = sliderToMixer(slider);
	return { state: { ...state, lastSet: { mixer, at: now } }, set: { master: mixer }, slider: undefined };
}

/** The visitor moved the slider: with Keep in step on, the guest's master follows, once. */
export function sliderMoved(state, slider, now) {
	return state.on ? ask(state, slider, now) : { state, set: null, slider: undefined };
}

/** The visitor turned Keep in step on: the slider's position goes to the guest (the speaker's gain is held at 1 from now on). */
export function switchedOn(state, slider, now) {
	return ask({ ...state, on: true }, slider, now);
}

export function switchedOff(state) {
	return { state: { ...state, on: false, lastSet: null }, set: null, slider: undefined };
}

/**
 * The guest's `audio mixer`. `source=self` is the answer to the page's own request and is ignored; a change seen from the guest moves the slider
 * (with Keep in step on). It never asks for anything: a mixer is never answered with a `set`. `mixer` is the parsed message.
 */
export function mixerMessage(state, mixer, now) {
	void now;
	if (mixer.source === "self" || !state.on || mixer.master === undefined) return { state, set: null, slider: undefined };
	return { state, set: null, slider: mixerToSlider(mixer.master) };
}

/**
 * The guest wrote the codec's master register (a word, with the mute in bit 15). Within ECHO_MS of the page's own request, and equal to it,
 * it is that request coming back and changes nothing; otherwise it is the guest's own change and the slider follows (with Keep in step on).
 * Never asks for anything.
 */
export function codecWrite(state, value, now) {
	if (!state.on) return { state, set: null, slider: undefined };
	const level = codecMixerPercent(value);
	const last = state.lastSet;
	if (last && now - last.at <= ECHO_MS && Math.abs(level - last.mixer) <= ECHO_TOLERANCE) return { state, set: null, slider: undefined };
	return { state, set: null, slider: mixerToSlider(level) };
}

// ---- the badge ----

/** Whether the guest has muted what the card plays: its master volume or its PCM-out volume. */
export function pcMuted(codec) {
	return Boolean(codec) && (codec.master.muted || codec.pcm.muted);
}

/** The badge's rule: the guest's volume is muted while the card plays, or just played. */
export function badgeVisible(codec, recentlyPlayed) {
	return pcMuted(codec) && recentlyPlayed;
}

/**
 * Remembers when the card last played, from what it reports each time it is looked at: playing now, or more frames taken since the last look.
 * `recent(now)` is whether that was within PLAYED_WITHIN_MS.
 */
export function playTracker() {
	let lastFrames = null;
	let lastPlayed = -Infinity;
	return {
		observe(stats, now) {
			const frames = stats && stats.counters ? stats.counters.dmaFrames : null;
			if (stats && stats.playing) lastPlayed = now;
			else if (frames !== null && lastFrames !== null && frames > lastFrames) lastPlayed = now;
			lastFrames = frames;
		},
		recent: (now) => now - lastPlayed <= PLAYED_WITHIN_MS,
	};
}

/** The `audio set` that clears what the badge says: the master's mute, and the PCM-out's when the codec shows it muted too. */
export function unmuteRequest(codec) {
	return codec && codec.pcm.muted ? { mastermute: false, wavemute: false } : { mastermute: false };
}

// ---- the page's own output, as `audio host` says it ----

/** `output` for `audio host`: what the visitor hears. */
export function hostOutput(contextState, muted) {
	if (muted) return "muted";
	return contextState === "running" ? "on" : contextState === "suspended" ? "suspended" : "off";
}

// ---- text ----

const NUMBER = new Intl.NumberFormat("en-CA");
export const count = (n, noun) => NUMBER.format(n) + " " + noun + (n === 1 ? "" : "s");
const level = (line) => (line.left === line.right ? line.left + " percent" : line.left + " percent left, " + line.right + " percent right");

/** The card's half of the Audio row: what the guest chose, what the card took and what the output played. `sink` is `sinkStats()` or null. */
export function describeCard(stats, sink, codec, t) {
	if (!stats || !stats.registered || !stats.counters) return t.waiting;
	const c = stats.counters;
	const guest = NUMBER.format(stats.guestRate) + " Hz, " + (stats.playing ? t.playing : t.idle) + ". ";
	const taken = count(c.buffersDone, t.buffer) + ", " + count(c.dmaFrames, t.frame) + ", " + NUMBER.format(c.starvedFrames) + " " + t.starved + ". ";
	const out = sink ? t.output + ": " + count(sink.underrunEvents, t.underrun) + ". " : t.output + ": " + t.none + ". ";
	const volume = codec ? t.pcVolume + ": " + t.master + " " + level(codec.master) + (codec.master.muted ? " (" + t.muted + ")" : "") + ", " + t.wave + " " + level(codec.pcm) + (codec.pcm.muted ? " (" + t.muted + ")" : "") + "." : "";
	return guest + taken + out + volume;
}

/** The guest's half: its devices and mixer as the helper told them. */
export function describePc(devices, mixer, t) {
	if (!devices && !mixer) return t.noPcAudio;
	const named = devices ? (devices.outname || t.noName) + (devices.driver ? " (" + t.driver + " " + devices.driver + ")" : "") + ", " + devices.out + " " + t.out + ", " + devices.in + " " + t.in + ". " : "";
	if (!mixer) return named;
	if (mixer.lines === 0) return named + t.emptyMixer;
	const parts = [];
	if (mixer.master !== undefined) parts.push(t.master + " " + mixer.master + " percent" + (mixer.mastermute ? " (" + t.muted + ")" : ""));
	if (mixer.wave !== undefined) parts.push(t.wave + " " + mixer.wave + " percent" + (mixer.wavemute ? " (" + t.muted + ")" : ""));
	return named + t.mixer + ": " + (parts.join(", ") || t.noLevels) + ", " + count(mixer.lines, t.line) + ".";
}
