// The caps tokens (parse, write, negotiate) and the link's use of them: what `hello` lists, the peer's parsed caps and `mods`, and a switch turned off mid-session.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { describe, expect, test } from "bun:test";
import { attach, channelVersion, formatCaps, hasChannel, hasFeature, Link, negotiate, parseCaps, PRIORITY, type SerialEmulator } from "../src/index.ts";
import { FrameParser, encodeMessage } from "../src/frame.ts";
import { Mux, field, writeBody, type Message } from "../src/message.ts";

describe("parseCaps", () => {
	test("a bare name is version 1, name.N is version N, name-feature is a feature", () => {
		const caps = parseCaps("clip,clip-html,audio,audio.2,audio-set");
		expect(caps.channels.get("clip")).toEqual([1]);
		expect(caps.channels.get("audio")).toEqual([1, 2]);
		expect([...caps.features]).toEqual(["clip-html", "audio-set"]);
		expect(hasChannel(caps, "audio", 2)).toBe(true);
		expect(hasChannel(caps, "clip", 2)).toBe(false);
		expect(hasChannel(caps, "file")).toBe(false);
		expect(hasFeature(caps, "clip-html")).toBe(true);
		expect(hasFeature(caps, "clip-png")).toBe(false);
	});

	test("tokens of no known shape are ignored", () => {
		const caps = parseCaps("clip,,Clip,clip.1,clip.100,clip.0,a-,-a,audio.2.3,x y,this-is-far-too-long-a-feature,future-thing");
		expect([...caps.channels.keys()]).toEqual(["clip"]);
		expect([...caps.features]).toEqual(["future-thing"]);
	});

	test("an array of tokens reads the same", () => {
		expect(parseCaps(["clip", "audio.2"]).channels.get("audio")).toEqual([2]);
	});
});

describe("formatCaps", () => {
	test("writes well-formed tokens once each, in order", () => {
		expect(formatCaps(["clip", "file", "clip", "Bad", "audio.2", "clip.1"])).toBe("clip,file,audio.2");
	});

	test("stops before the 256-byte limit", () => {
		const tokens = Array.from({ length: 40 }, (_, i) => "ch" + String.fromCharCode(97 + (i % 26)) + String.fromCharCode(97 + Math.floor(i / 26)) + "-feature");
		const out = formatCaps(tokens);
		expect(out.length).toBeLessThanOrEqual(256);
		expect(out.length).toBeGreaterThan(240);
		expect(parseCaps(out).features.size).toBe(out.split(",").length);
	});

	test("a list of exactly 256 bytes is kept whole, and the next token is left out", () => {
		const tokens = Array.from({ length: 15 }, (_, i) => String.fromCharCode(97 + i).repeat(16));
		tokens.push("z");
		expect(tokens.join(",").length).toBe(256);
		expect(formatCaps(tokens)).toBe(tokens.join(","));
		expect(formatCaps([...tokens, "y"])).toBe(tokens.join(","));
	});
});

describe("negotiate", () => {
	test("the highest common version wins; no common version is off", () => {
		const mine = parseCaps("audio,audio.2,audio.3,clip");
		expect(channelVersion(mine, parseCaps("audio,audio.2"), "audio")).toBe(2);
		expect(channelVersion(mine, parseCaps("audio"), "audio")).toBe(1);
		expect(channelVersion(mine, parseCaps("audio.3"), "audio")).toBe(3);
		expect(channelVersion(parseCaps("audio.2"), parseCaps("audio"), "audio")).toBe(0);
		expect(channelVersion(mine, parseCaps("clip"), "audio")).toBe(0);
	});

	test("a channel or feature on one side only is not shared; unknown tokens do no harm", () => {
		const shared = negotiate(parseCaps("clip,clip-html,audio,audio-set,mystery"), parseCaps("clip,audio,audio-set,other-x"));
		expect([...shared.channels]).toEqual([
			["clip", 1],
			["audio", 1],
		]);
		expect([...shared.features]).toEqual(["audio-set"]);
	});
});

describe("the priority order", () => {
	test("is the kit's", () => {
		expect([...PRIORITY]).toEqual(["ctl", "clip", "power", "pointer", "time", "display", "audio", "sys", "log", "file"]);
	});
});

class Guest {
	parser = new FrameParser();
	mux = new Mux();
	seen: Message[] = [];
	nextId = 0;
	constructor(private link: () => Link) {}
	take(bytes: Uint8Array): void {
		for (const e of this.parser.push(bytes)) {
			if (e.kind !== "packet") continue;
			const out = this.mux.push(e.channel, e.id, e.more, e.payload);
			if (out && "message" in out) this.seen.push(out.message);
		}
	}
	hello(caps: string, extra: [string, string | number][] = []): void {
		const body = writeBody("hello", [["proto", 1], ["role", "guest"], ["app", "HOSTLINK/0.2.0"], ["caps", caps], ["window", 4352], ...extra]);
		this.link().receive(encodeMessage("ctl", this.nextId++, body));
	}
	hellos(): string[] {
		return this.seen.filter((m) => m.op === "hello").map((m) => field(m, "caps")!);
	}
}

function rig(caps?: string[]): { link: Link; guest: Guest } {
	let link!: Link;
	const guest = new Guest(() => link);
	link = new Link({ write: (b) => guest.take(b), ...(caps ? { caps } : {}) });
	return { link, guest };
}

describe("hello lists what the page turns on", () => {
	test("by default the four channels of the first helpers", () => {
		const { link, guest } = rig();
		link.start();
		expect(guest.hellos()).toEqual(["clip,file,time,display"]);
	});

	test("an option names the tokens, and bad ones are dropped", () => {
		const { link, guest } = rig(["clip", "clip-html", "audio", "audio-set", "BAD", "power"]);
		link.start();
		expect(guest.hellos()).toEqual(["clip,clip-html,audio,audio-set,power"]);
	});

	test("attach passes the option through", () => {
		const sent: Uint8Array[] = [];
		const emulator: SerialEmulator = { add_listener() {}, remove_listener() {}, serial_send_bytes: (_, data) => void sent.push(data) };
		const host = attach(emulator, { caps: ["clip", "sys"], tickMs: 0 });
		const seen: Message[] = [];
		const parser = new FrameParser();
		const mux = new Mux();
		for (const bytes of sent) for (const e of parser.push(bytes)) if (e.kind === "packet") {
			const out = mux.push(e.channel, e.id, e.more, e.payload);
			if (out && "message" in out) seen.push(out.message);
		}
		expect(field(seen[0]!, "caps")).toBe("clip,sys");
		host.detach();
	});
});

describe("the peer's caps", () => {
	test("stats shows them parsed, with the modules", () => {
		const { link, guest } = rig(["clip", "audio", "audio-set"]);
		link.start();
		guest.hello("clip,audio,audio.2,audio-set,audio-play,wat", [["mods", "HLAUDIO/0.1.0,HLSYS/0.1.0"]]);
		const peer = link.stats().peer!;
		expect(peer.caps).toEqual(["clip", "audio", "audio.2", "audio-set", "audio-play", "wat"]);
		expect(peer.mods).toEqual(["HLAUDIO/0.1.0", "HLSYS/0.1.0"]);
		expect(channelVersion(parseCaps(link.caps), peer.parsed, "audio")).toBe(1);
		expect(hasFeature(peer.parsed, "audio-play")).toBe(true);
		const shared = link.negotiated()!;
		expect([...shared.channels]).toEqual([
			["clip", 1],
			["audio", 1],
		]);
		expect([...shared.features]).toEqual(["audio-set"]);
	});

	test("a helper that lists no mods has an empty list", () => {
		const { link, guest } = rig();
		link.start();
		guest.hello("clip");
		expect(link.stats().peer!.mods).toEqual([]);
		expect(link.negotiated()!.channels.get("clip")).toBe(1);
	});

	test("nothing is negotiated before the helper has spoken", () => {
		const { link } = rig();
		link.start();
		expect(link.negotiated()).toBeNull();
	});
});

describe("changing caps at run time", () => {
	test("a channel turned off sends a new hello without it, and the helper's answer is the answer", () => {
		const { link, guest } = rig(["clip", "audio", "power"]);
		link.start();
		guest.hello("clip,audio,power");
		expect(guest.hellos()).toEqual(["clip,audio,power"]);
		link.setCaps(["clip", "power"]);
		expect(guest.hellos()).toEqual(["clip,audio,power", "clip,power"]);
		guest.hello("clip,power");
		// The answer is not answered again.
		expect(guest.hellos().length).toBe(2);
		expect([...link.negotiated()!.channels.keys()]).toEqual(["clip", "power"]);
		expect(link.state).toBe("ready");
	});

	test("before start, or after stop, nothing is sent; the new list goes in the next hello", () => {
		const { link, guest } = rig();
		link.setCaps(["clip"]);
		expect(guest.hellos()).toEqual([]);
		link.start();
		expect(guest.hellos()).toEqual(["clip"]);
		link.stop();
		link.setCaps(["file"]);
		expect(guest.hellos()).toEqual(["clip"]);
	});

	test("while a cold boot's hello is held, nothing is sent", () => {
		const { link, guest } = rig();
		link.start({ hold: true });
		link.setCaps(["clip", "time"]);
		expect(guest.hellos()).toEqual([]);
		guest.hello("clip");
		expect(guest.hellos()).toEqual(["clip,time"]);
	});

	test("a channel for which a `refused` error comes back is counted like any peer error", () => {
		const { link, guest } = rig(["clip", "power"]);
		link.start();
		guest.hello("clip,power");
		link.receive(encodeMessage("ctl", 50, writeBody("error", [["code", "refused"], ["id", 3]])));
		expect(link.stats().peerErrors).toEqual({ refused: 1 });
	});
});

describe("a channel the page did not list", () => {
	function sendFromGuest(guest: Guest, link: Link, channel: "audio" | "power", op: string): void {
		link.receive(encodeMessage(channel, guest.nextId++, writeBody(op, [["kind", "end"]])));
	}

	test("is declined with refused and not handed to the glue", () => {
		const { link, guest } = rig(["clip", "power"]);
		const heard: string[] = [];
		link.on("message", (m) => heard.push(m.channel + " " + m.op));
		link.start();
		guest.hello("clip,audio,power");
		sendFromGuest(guest, link, "audio", "mixer");
		sendFromGuest(guest, link, "power", "ending");
		expect(heard).toEqual(["power ending"]);
		const errors = guest.seen.filter((m) => m.op === "error");
		expect(errors.map((m) => field(m, "code"))).toEqual(["refused"]);
	});

	test("and once the visitor turns the channel on it is heard", () => {
		const { link, guest } = rig(["clip"]);
		const heard: string[] = [];
		link.on("message", (m) => heard.push(m.channel));
		link.start();
		guest.hello("clip,audio");
		sendFromGuest(guest, link, "audio", "mixer");
		link.setCaps(["clip", "audio"]);
		guest.hello("clip,audio");
		sendFromGuest(guest, link, "audio", "mixer");
		expect(heard).toEqual(["audio"]);
	});
});
