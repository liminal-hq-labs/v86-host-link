// The `caps` tokens of `hello` (SPEC.md, "Capabilities"): channels at a version and features, parsed, written and negotiated.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { VALUE_MAX } from "./message.ts";

/** What a side lists: each channel's listed versions (a bare name is 1, `name.N` is N) and its feature tokens (`clip-html`). */
export interface Caps {
	channels: Map<string, number[]>;
	features: Set<string>;
}

/** What two sides share: each channel at the highest common version, and the features both list. */
export interface Negotiated {
	channels: Map<string, number>;
	features: Set<string>;
}

const TOKEN = /^([a-z]{1,16})(?:\.([2-9]|[1-9]\d)|-([a-z\d]{1,16}))?$/;

/** Reads a `caps` value. A token that is not one of the three shapes, or one this side does not know, is ignored by the callers. */
export function parseCaps(value: string | readonly string[]): Caps {
	const caps: Caps = { channels: new Map(), features: new Set() };
	for (const token of typeof value === "string" ? value.split(",") : value) {
		const m = TOKEN.exec(token);
		if (!m) continue;
		if (m[3]) caps.features.add(token);
		else {
			const versions = caps.channels.get(m[1]!) ?? [];
			versions.push(m[2] ? +m[2] : 1);
			caps.channels.set(m[1]!, versions);
		}
	}
	return caps;
}

/** Writes tokens as a `caps` value: the well-formed ones, once each, as many as fit the 256-byte value limit. */
export function formatCaps(tokens: Iterable<string>): string {
	let out = "";
	for (const token of new Set(tokens)) {
		if (!TOKEN.test(token)) continue;
		const next = out ? out + "," + token : token;
		if (next.length > VALUE_MAX) break;
		out = next;
	}
	return out;
}

/** Whether the channel is listed, at this version (1 unless named). */
export function hasChannel(caps: Caps, name: string, version = 1): boolean {
	return !!caps.channels.get(name)?.includes(version);
}

/** The highest version both sides list for the channel; 0 when there is none, which means the channel is off. */
export function channelVersion(mine: Caps, theirs: Caps, name: string): number {
	const other = theirs.channels.get(name) ?? [];
	return Math.max(0, ...(mine.channels.get(name) ?? []).filter((v) => other.includes(v)));
}

/** Whether a feature token (`audio-set`) is listed. */
export function hasFeature(caps: Caps, token: string): boolean {
	return caps.features.has(token);
}

/** What both sides may use: every channel with a common version, and every feature both list. */
export function negotiate(mine: Caps, theirs: Caps): Negotiated {
	const channels = new Map<string, number>();
	for (const name of mine.channels.keys()) {
		const v = channelVersion(mine, theirs, name);
		if (v) channels.set(name, v);
	}
	return { channels, features: new Set([...mine.features].filter((f) => theirs.features.has(f))) };
}
