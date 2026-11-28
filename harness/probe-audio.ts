// The audio probe: on the staged ReactOS desktop with the sound card attached, the probe build of HLAUDIO.DLL (`audio probe`) says what the
// guest's mixer and wave drivers answer, and the page watches the card's codec registers. The answers go to docs/audio-probe.md.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: HLAUDIO_DLL=helpers/win32/dist/test/HLAUDIOP.DLL bash harness/make-test-media.sh && bun harness/probe-audio.ts      (BROWSER=firefox, OUT=dir)
import fs from "node:fs";
import path from "node:path";
import { ask, boot, sleep } from "./audio-common.ts";

const rig = await boot("probe");
const { page } = rig;
const report: Record<string, any> = {};
const save = () => fs.writeFileSync(path.join(rig.outDir, "probe.json"), JSON.stringify(report, null, 2));
const codec = () => page.evaluate(() => (window as any).demo.card?.codec?.() ?? null);
const codecEvents = (from: number) => page.evaluate((n: number) => (window as any).demo.kit.codecLog.slice(n), from);
const codecCount = () => page.evaluate(() => (window as any).demo.kit.codecLog.length);
const audioLog = (from: number) => page.evaluate((n: number) => (window as any).demo.log.slice(n).filter((m: any) => m.channel === "audio").map((m: any) => ({ op: m.op, ...m.fields })), from);
const logCount = () => page.evaluate(() => (window as any).demo.log.length);
try {
	if (rig.helloMs === null) throw new Error("no hello");
	const peer = await page.evaluate(() => (window as any).demo.link.stats().peer);
	report.peer = { app: peer.app, caps: peer.caps, mods: peer.mods };
	await page.evaluate(() => (window as any).demo.link.setCaps(["clip", "file", "time", "display", "audio", "log"]));
	await sleep(3000);
	report.card = { codec: await codec(), stats: await page.evaluate(() => (window as any).demo.card.stats()) };
	report.fromLink = await audioLog(0);
	report.caps = await ask(page, [["what", "caps"]]);
	report.wave = await ask(page, [["what", "wave"]]);
	report.callbacks0 = await ask(page, [["what", "callbacks"]]);

	// The product's own `audio set`: the master volume and mute in percent, and what the codec and the mixer do.
	const sets: any[] = [];
	for (const fields of [[["master", 50]], [["master", 100]], [["master", 25]], [["mastermute", 1]], [["mastermute", 0]], [["master", 0]], [["master", 100]]] as [string, number][][]) {
		const c0 = await codecCount();
		const l0 = await logCount();
		await page.evaluate((f) => (window as any).demo.link.send("audio", "set", f), fields);
		await sleep(1500);
		sets.push({ fields, codec: await codec(), onCodec: await codecEvents(c0), messages: await audioLog(l0) });
	}
	report.sets = sets;
	report.callbacks1 = await ask(page, [["what", "callbacks"]]);
	save();

	// The controls the module found at start (ids and ranges), and the wave line's volume and mute against the codec's PCM-out register.
	const slots: any[] = [];
	for (const [slot, kind] of [[0, 0], [0, 1], [1, 0], [1, 1]]) slots.push({ slot, kind, ...(await ask(page, [["what", "slot"], ["slot", slot], ["kind", kind]])) });
	report.slots = slots;
	const seen: any[] = [];
	for (let index = 0; index < 24; index++) {
		const row = await ask(page, [["what", "seen"], ["index", index]]);
		if (!row || row.comp === undefined) break;
		seen.push({ ...row, name: String.fromCharCode(...[0, 8, 16, 24].map((b) => (Number(row.name4) >>> b) & 255)) });
	}
	report.seen = seen;
	report.slots2 = [];
	for (const [slot, kind] of [[0, 0], [0, 1], [1, 0], [1, 1]]) report.slots2.push({ slot, kind, ...(await ask(page, [["what", "slot"], ["slot", slot], ["kind", kind]])) });
	const wave: any[] = [];
	for (const [kind, value] of [[0, 0], [0, 32768], [0, 65535], [1, 1], [1, 0]]) {
		const c0 = await codecCount();
		const answer = await ask(page, [["what", "slot"], ["slot", 1], ["kind", kind], ["value", value]]);
		await sleep(1500);
		wave.push({ kind, value, answer, codec: await codec(), onCodec: await codecEvents(c0) });
	}
	report.waveWrites = wave;
	report.callbacks2 = await ask(page, [["what", "callbacks"]]);
	save();

	// Another client's write: the master volume through a second mixer handle. Does the first handle's window get told, and does the helper say so?
	const others: any[] = [];
	for (const value of [32768, 65535]) {
		const c0 = await codecCount();
		const l0 = await logCount();
		const cb0 = await ask(page, [["what", "callbacks"]]);
		const answer = await ask(page, [["what", "other"], ["value", value]]);
		await sleep(2500);
		others.push({ value, answer, callbacksBefore: cb0, callbacksAfter: await ask(page, [["what", "callbacks"]]), onCodec: await codecEvents(c0), messages: await audioLog(l0) });
	}
	report.others = others;
	save();

	// The wave line's own controls (found by their ids in the lines listing: "Wave Volume" 19, "Wave Mute" 20) against the codec's PCM-out register.
	const waveLine: any[] = [];
	for (const [id, chan, value] of [[19, 2, 0], [19, 2, 32768], [19, 2, 65535], [20, 1, 1], [20, 1, 0], [19, 2, 48623]]) {
		const c0 = await codecCount();
		const answer = await ask(page, [["what", "write"], ["arg", id], ["chan", chan], ["value", value]]);
		await sleep(1500);
		waveLine.push({ id, value, answer, pcm: (await codec()).pcm, onCodec: await codecEvents(c0) });
	}
	report.waveLineWrites = waveLine;
	save();

	// Play the test tone: the page counts the card's frames; then the guest's own sounds.
	const plays: any[] = [];
	for (const sound of ["test", "asterisk", "exclamation", "hand"]) {
		const before = await page.evaluate(() => (window as any).demo.card.stats());
		const l0 = await logCount();
		await page.evaluate((name) => (window as any).demo.link.send("audio", "play", [["sound", name]]), sound);
		await sleep(3500);
		const after = await page.evaluate(() => (window as any).demo.card.stats());
		plays.push({ sound, messages: await audioLog(l0), framesBefore: before.counters.dmaFrames, framesAfter: after.counters.dmaFrames, buffers: after.counters.buffersDone - before.counters.buffersDone, starved: after.counters.starvedFrames - before.counters.starvedFrames, guestRate: after.guestRate, playingAfter: after.playing, drained: after.drainedFrames - before.drainedFrames, output: after.output });
		save();
	}
	report.plays = plays;
	const tries: any[] = [];
	for (const [v, rate, ch] of [[1, 22050, 2], [3, 22050, 2], [3, 44100, 2], [3, 48000, 2], [3, 22050, 1], [4, 22050, 2], [2, 22050, 2]]) {
		const before = await page.evaluate(() => (window as any).demo.card.stats());
		const answer = await ask(page, [["what", "playtry"], ["v", v], ["rate", rate], ["ch", ch]], 15000);
		await sleep(2000);
		const after = await page.evaluate(() => (window as any).demo.card.stats());
		tries.push({ v, rate, ch, answer, frames: after.counters.dmaFrames - before.counters.dmaFrames, guestRate: after.guestRate });
		save();
	}
	report.tries = tries;
	report.playCodec = await codec();

	// The lines the mixer lists.
	const lines: any[] = [];
	for (let dest = 0; dest < 8; dest++) {
		const line = await ask(page, [["what", "dest"], ["dest", dest]]);
		if (!line || line.rc !== "0") break;
		lines.push({ ...line, kind: "dest" });
		for (let source = 0; source < Number(line.conns); source++) {
			const s = await ask(page, [["what", "source"], ["dest", dest], ["arg", source]]);
			if (s) lines.push({ ...s, kind: "source", asked: source });
		}
	}
	report.lines = lines;
	save();
	report.rescan = await ask(page, [["what", "rescan"]], 15000);
	report.callbacksAfterRescan = await ask(page, [["what", "callbacks"]], 5000);
	save();
	// The controls, last: a call that hangs the helper ends the run.
	const controls: any[] = [];
	for (const line of lines) {
		const n = Number(line.controls);
		for (let index = 0; index < n; index++) {
			const c = await ask(page, [["what", "control"], ["arg", line.id], ["n", n], ["chan", line.channels], ["index", index]]);
			if (!c) {
				controls.push({ lineName: line.name, lost: index });
				report.controls = controls;
				report.callbacksAfterLost = await ask(page, [["what", "callbacks"]], 5000);
				throw new Error("lost a control answer");
			}
			const v = c.id !== undefined ? await ask(page, [["what", "value"], ["arg", c.id], ["chan", c.chan]]) : null;
			controls.push({ lineName: line.name, ...c, value: v ? v.value : "lost" });
			save();
		}
	}
	report.controls = controls;
} catch (error) {
	report.error = String(error);
} finally {
	report.stats = await page.evaluate(() => { const s = (window as any).demo.link.stats(); return { state: s.state, errors: s.errors, peerErrors: s.peerErrors, packetsIn: s.packetsIn }; }).catch(() => null);
	report.helperLog = await page.evaluate(() => (window as any).demo.log.filter((m: any) => m.channel === "log" || m.op === "error").map((m: any) => ({ op: m.op, ...m.fields, text: new TextDecoder().decode(m.data) }))).catch(() => null);
	await rig.shot("probe-end", "guest").catch(() => {});
	save();
	await rig.close();
}
