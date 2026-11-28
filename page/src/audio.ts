// The `audio` channel's messages (SPEC.md, "Audio"): the page's three requests as the fields to send, and the guest's three reports as typed
// values. Message shapes only: nothing here knows the sound card, the mixer or the volume's taper (PAGE-2).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { field, fieldNumber, type Message } from "./message.ts";

/** Fields to hand to `send("audio", op, fields)`. */
export type Fields = [string, string | number][];

/** The sounds `audio play` names: the tone the helper makes itself, or one of the guest's own. */
export const SOUNDS = ["test", "asterisk", "exclamation", "hand"] as const;
export type Sound = (typeof SOUNDS)[number];

export type HostOutput = "on" | "off" | "suspended" | "muted";
export type HostMic = "off" | "on" | "denied" | "unavailable";

/** What the guest says about its sound devices: counts, and the first device's name and the driver's version when it has one. */
export interface Devices {
	out: number;
	in: number;
	mixers: number;
	outname?: string;
	inname?: string;
	driver?: string;
}

/** Where the guest's mixer stands, in percent on the page's perceptual scale. `lines` is how many lines the mixer has (0: an empty one). */
export interface Mixer {
	master?: number;
	wave?: number;
	mic?: number;
	rec?: number;
	mastermute?: boolean;
	wavemute?: boolean;
	micmute?: boolean;
	lines: number;
	/** `user`: a change seen from the guest; `self`: the guest's own answer to a request from the page. */
	source: "user" | "self";
}

/** Whether the guest's sound card window is open, as `audio watch` says. */
export type Watch = "open" | "closed";

export interface Played {
	sound: string;
	ok: boolean;
}

/** `audio set`: the guest's master volume (percent) and/or mute. Leave a key out to leave it alone. Needs the peer's `audio-set`. */
export function setFields(change: { master?: number; mastermute?: boolean }): Fields {
	const fields: Fields = [];
	if (change.master !== undefined) fields.push(["master", Math.min(100, Math.max(0, Math.round(change.master)))]);
	if (change.mastermute !== undefined) fields.push(["mastermute", change.mastermute ? 1 : 0]);
	return fields;
}

/** `audio play`. Needs the peer's `audio-play`. */
export function playFields(sound: Sound): Fields {
	return [["sound", sound]];
}

/** `audio host`: what the page's output, microphone and volume are, for the guest's own tools to show. */
export function hostFields(host: { output: HostOutput; mic: HostMic; volume: number }): Fields {
	return [
		["output", host.output],
		["mic", host.mic],
		["volume", Math.min(100, Math.max(0, Math.round(host.volume)))],
	];
}

/** `audio stats`: the frames the page has played, its underruns and its rate; `pitch` when it measured the tone. Send only while the guest's sound card window is open. */
export function statsFields(stats: { frames: number; underruns: number; rate: number; pitch?: number }): Fields {
	const fields: Fields = [
		["frames", stats.frames],
		["underruns", stats.underruns],
		["rate", stats.rate],
	];
	if (stats.pitch !== undefined) fields.push(["pitch", stats.pitch]);
	return fields;
}

const percent = (message: Message, key: string): number | undefined => {
	const n = fieldNumber(message, key);
	return n === undefined ? undefined : Math.min(100, n);
};

const flag = (message: Message, key: string): boolean | undefined => {
	const value = field(message, key);
	return value === "1" ? true : value === "0" ? false : undefined;
};

/** Reads `audio devices`, or null when a count is missing. */
export function parseDevices(message: Message): Devices | null {
	if (message.channel !== "audio" || message.op !== "devices") return null;
	const out = fieldNumber(message, "out");
	const input = fieldNumber(message, "in");
	const mixers = fieldNumber(message, "mixers");
	if (out === undefined || input === undefined || mixers === undefined) return null;
	const devices: Devices = { out, in: input, mixers };
	for (const key of ["outname", "inname", "driver"] as const) {
		const value = field(message, key);
		if (value !== undefined) devices[key] = value;
	}
	return devices;
}

/** Reads `audio mixer`, or null when `source` is neither `user` nor `self`. A missing `lines` reads as 0: a mixer that names no line has none. */
export function parseMixer(message: Message): Mixer | null {
	if (message.channel !== "audio" || message.op !== "mixer") return null;
	const source = field(message, "source");
	if (source !== "user" && source !== "self") return null;
	const mixer: Mixer = { lines: fieldNumber(message, "lines") ?? 0, source };
	for (const key of ["master", "wave", "mic", "rec"] as const) {
		const value = percent(message, key);
		if (value !== undefined) mixer[key] = value;
	}
	for (const key of ["mastermute", "wavemute", "micmute"] as const) {
		const value = flag(message, key);
		if (value !== undefined) mixer[key] = value;
	}
	return mixer;
}

/** Reads `audio played`. */
export function parsePlayed(message: Message): Played | null {
	if (message.channel !== "audio" || message.op !== "played") return null;
	const sound = field(message, "sound");
	const ok = flag(message, "ok");
	return sound === undefined || ok === undefined ? null : { sound, ok };
}

/** Reads `audio watch`: `open` or `closed`, or null for anything else. */
export function parseWatch(message: Message): Watch | null {
	if (message.channel !== "audio" || message.op !== "watch") return null;
	const state = field(message, "state");
	return state === "open" || state === "closed" ? state : null;
}
