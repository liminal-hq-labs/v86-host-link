// The kit's audio rules (demo/rules.js): the taper, the echo rules of Keep in step, the badge, and 1,000 seeded random sequences of the
// visitor's, the guest's own and the card's changes that must never loop.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { describe, expect, test } from "bun:test";
import {
	ECHO_MS,
	badgeVisible,
	codecMixerPercent,
	codecWrite,
	createStep,
	hostOutput,
	mixerMessage,
	mixerToSlider,
	playTracker,
	sliderMoved,
	sliderToMixer,
	speakerVolume,
	switchedOff,
	switchedOn,
	unmuteRequest,
} from "../demo/rules.js";

const codec = (masterMuted: boolean, pcmMuted: boolean) => ({ master: { muted: masterMuted }, pcm: { muted: pcmMuted } });

describe("the taper", () => {
	test("the ends and the middle", () => {
		expect(sliderToMixer(100)).toBe(100);
		expect(sliderToMixer(0)).toBe(0);
		// 50 percent on the page's slider is a gain of 0.25: -12 dB, which is 74 percent of the codec's 46.5 dB.
		expect(sliderToMixer(50)).toBe(74);
		expect(mixerToSlider(100)).toBe(100);
		expect(mixerToSlider(0)).toBe(0);
	});

	test("it goes up with the slider and round-trips within a percent above the bottom", () => {
		let last = -1;
		for (let slider = 0; slider <= 100; slider++) {
			const mixer = sliderToMixer(slider);
			expect(mixer).toBeGreaterThanOrEqual(last);
			last = mixer;
			if (slider >= 10) expect(Math.abs(mixerToSlider(mixer) - slider)).toBeLessThanOrEqual(2);
		}
	});

	test("the codec's attenuation as a percent of the mixer's range", () => {
		expect(codecMixerPercent(0)).toBe(100);
		expect(codecMixerPercent(0x1f1f)).toBe(0);
		expect(codecMixerPercent(0x1010)).toBe(48);
		// The mute bit and the right channel do not change the level.
		expect(codecMixerPercent(0x8000)).toBe(100);
	});

	test("the speaker's gain is held at 1 while the guest follows the slider", () => {
		expect(speakerVolume(true, 30)).toBe(1);
		expect(speakerVolume(false, 30)).toBe(0.3);
		expect(speakerVolume(false, 140)).toBe(1);
	});
});

describe("Keep in step", () => {
	test("off, the slider asks for nothing and the guest's changes move nothing", () => {
		const state = createStep();
		expect(sliderMoved(state, 40, 0).set).toBeNull();
		expect(mixerMessage(state, { source: "user", master: 10, lines: 6 }, 0).slider).toBeUndefined();
		expect(codecWrite(state, 0x1010, 0).slider).toBeUndefined();
	});

	test("turning it on sends the slider's level; moving the slider sends again", () => {
		const on = switchedOn(createStep(), 50, 1000);
		expect(on.set).toEqual({ master: 74 });
		expect(on.state.on).toBe(true);
		expect(sliderMoved(on.state, 100, 1200).set).toEqual({ master: 100 });
		expect(switchedOff(on.state).state.on).toBe(false);
	});

	test("a mixer with source self is the page's own answer and is ignored; one from the guest moves the slider and never asks", () => {
		const { state } = switchedOn(createStep(), 50, 1000);
		expect(mixerMessage(state, { source: "self", master: 74, lines: 6 }, 1100)).toEqual({ state, set: null, slider: undefined });
		const user = mixerMessage(state, { source: "user", master: 100, lines: 6 }, 1100);
		expect(user.slider).toBe(100);
		expect(user.set).toBeNull();
	});

	test("a codec write that matches the page's last request within 500 ms is its echo; later, or different, it is the guest's", () => {
		const { state } = switchedOn(createStep(), 50, 1000);
		// 74 percent of the range is attenuation step 8 (0x0808).
		expect(codecWrite(state, 0x0808, 1000 + ECHO_MS).slider).toBeUndefined();
		expect(codecWrite(state, 0x0808, 1000 + ECHO_MS + 1).slider).toBe(mixerToSlider(codecMixerPercent(0x0808)));
		expect(codecWrite(state, 0x0000, 1100).slider).toBe(100);
		expect(codecWrite(state, 0x0808, 1100).set).toBeNull();
	});

	test("the mute bit alone, at the same level, is still an echo", () => {
		const { state } = switchedOn(createStep(), 50, 1000);
		expect(codecWrite(state, 0x8808, 1200).slider).toBeUndefined();
	});
});

describe("the badge", () => {
	test("it shows when the guest has muted master or PCM out and the card played lately", () => {
		expect(badgeVisible(codec(true, false), true)).toBe(true);
		expect(badgeVisible(codec(false, true), true)).toBe(true);
		expect(badgeVisible(codec(false, false), true)).toBe(false);
		expect(badgeVisible(codec(true, false), false)).toBe(false);
		expect(badgeVisible(null, true)).toBe(false);
	});

	test("the played tracker sees frames that rose between two looks", () => {
		const tracker = playTracker();
		tracker.observe({ playing: false, counters: { dmaFrames: 0 } }, 0);
		expect(tracker.recent(100)).toBe(false);
		tracker.observe({ playing: false, counters: { dmaFrames: 500 } }, 1000);
		expect(tracker.recent(2500)).toBe(true);
		expect(tracker.recent(3100)).toBe(false);
	});

	test("the button unmutes the master, and the PCM out when it is muted too", () => {
		expect(unmuteRequest(codec(true, false))).toEqual({ mastermute: false });
		expect(unmuteRequest(codec(true, true))).toEqual({ mastermute: false, wavemute: false });
	});
});

describe("audio host", () => {
	test("output is what the visitor hears", () => {
		expect(hostOutput("running", false)).toBe("on");
		expect(hostOutput("running", true)).toBe("muted");
		expect(hostOutput("suspended", false)).toBe("suspended");
		expect(hostOutput("closed", false)).toBe("off");
	});
});

// A seeded generator, so a failing sequence can be replayed.
function mulberry32(seed: number): () => number {
	return () => {
		seed = (seed + 0x6d2b79f5) | 0;
		let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

/** The 5-bit attenuation the AC'97 driver writes for a mixer percent (ReactOS: linear in steps, measured in docs/audio-probe.md). */
const attenuation = (percent: number) => Math.round(31 * (1 - percent / 100));

describe("1,000 seeded sequences of the visitor's, the guest's and the card's changes", () => {
	test("Keep in step never loops, never asks in answer to the guest, and leaves mute to the visitor", () => {
		for (let seed = 1; seed <= 1000; seed++) {
			const random = mulberry32(seed);
			let now = 0;
			let state = createStep();
			let slider = 70;
			let speakerMuted = false; // the visitor's, and nobody else's
			let guestMixer = 100; // the guest's master as a percent of its range
			let sends = 0;
			let visitorMoves = 0;
			// What the guest has yet to say: the module's mixer message and the codec's register write, with the time each is due.
			let due: { at: number; kind: "mixer" | "codec"; source: "user" | "self"; level: number }[] = [];
			const apply = (result: { state: any; set: { master: number } | null; slider: number | undefined }) => {
				state = result.state;
				if (result.slider !== undefined) slider = result.slider;
				if (result.set) {
					sends++;
					guestMixer = result.set.master;
					due.push({ at: now + Math.floor(random() * 200), kind: "codec", source: "self", level: guestMixer });
					due.push({ at: now + Math.floor(random() * 300), kind: "mixer", source: "self", level: guestMixer });
				}
			};
			for (let step = 0; step < 60; step++) {
				now += Math.floor(random() * 400);
				const action = random();
				if (action < 0.3) {
					slider = Math.floor(random() * 101);
					visitorMoves++;
					apply(sliderMoved(state, slider, now));
				} else if (action < 0.4) {
					visitorMoves++;
					apply(state.on ? switchedOff(state) : switchedOn(state, slider, now));
				} else if (action < 0.5) {
					speakerMuted = !speakerMuted;
				} else if (action < 0.8) {
					// The guest's own volume control moves: a codec write soon, a mixer message a little later (or never, for a driver with no callback).
					guestMixer = Math.floor(random() * 101);
					due.push({ at: now + 10 + Math.floor(random() * 50), kind: "codec", source: "user", level: guestMixer });
					if (random() < 0.8) due.push({ at: now + Math.floor(random() * 400), kind: "mixer", source: "user", level: guestMixer });
				}
				due.sort((a, b) => a.at - b.at);
				while (due.length && due[0]!.at <= now) {
					const event = due.shift()!;
					const before = { sends, speakerMuted };
					if (event.kind === "codec") apply(codecWrite(state, (attenuation(event.level) << 8) | attenuation(event.level), event.at));
					else apply(mixerMessage(state, { source: event.source, master: event.level, lines: 6 }, event.at));
					// A message from the guest never makes the page ask, and never touches the speaker's mute.
					expect(sends).toBe(before.sends);
					expect(speakerMuted).toBe(before.speakerMuted);
				}
			}
			// Everything the guest still has to say is said: the page asks for nothing more.
			const asked = sends;
			for (const event of due.sort((a, b) => a.at - b.at)) {
				if (event.kind === "codec") apply(codecWrite(state, (attenuation(event.level) << 8) | attenuation(event.level), event.at));
				else apply(mixerMessage(state, { source: event.source, master: event.level, lines: 6 }, event.at));
			}
			expect(sends).toBe(asked);
			// A request goes out only for the visitor's own move of the slider or of the switch.
			expect(sends).toBeLessThanOrEqual(visitorMoves);
		}
	});
});
