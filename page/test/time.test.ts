// The `time set` message: the fields for a moment, in the zones a visitor might be in.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

import { describe, expect, test } from "bun:test";
import { browserZone, createTimeAskLimiter, isTimeAsk, setRtcToLocal, TIME_ASK_MIN_MS, TIME_SET_MS, timeSetFields } from "../src/index.ts";

const instant = new Date(Date.UTC(2026, 11, 4, 17, 14, 0, 40));

describe("time set", () => {
	test("sends the wall time, the same instant in UTC and the zone's name", () => {
		const fields = Object.fromEntries(timeSetFields(instant, "America/Toronto"));
		expect(fields.utc).toBe(1796404440040);
		expect(fields.zone).toBe("America/Toronto");
		expect(String(fields.local)).toMatch(/^2026-12-0[3-5]T[0-9]{2}:[0-9]{2}:[0-9]{2}\.040$/);
	});

	test("reads the wall time with the zone of the process, whatever it is", () => {
		// The process's offset at that instant is what `local` minus `utc` must give.
		const fields = Object.fromEntries(timeSetFields(instant, null));
		const asUtc = Date.parse(`${fields.local}Z`);
		expect(asUtc - Number(fields.utc)).toBe(-instant.getTimezoneOffset() * 60_000 + 0);
	});

	test("leaves the zone out when the browser gave none, or a name the guest would refuse", () => {
		expect(timeSetFields(instant, null).map(([key]) => key)).toEqual(["local", "utc"]);
		expect(timeSetFields(instant, "Zürich").map(([key]) => key)).toEqual(["local", "utc"]);
		expect(timeSetFields(instant, "").map(([key]) => key)).toEqual(["local", "utc"]);
	});

	test("pads the year, the month and the milliseconds", () => {
		const early = new Date(2026, 0, 2, 3, 4, 5, 6);
		expect(Object.fromEntries(timeSetFields(early, null)).local).toBe("2026-01-02T03:04:05.006");
	});

	test("the repeat interval is fifteen minutes and the browser names a zone", () => {
		expect(TIME_SET_MS).toBe(900_000);
		expect(browserZone()).toBeTypeOf("string");
	});
});

describe("the machine's clock", () => {
	const machine = () => ({ v86: { cpu: { devices: { rtc: { rtc_time: 5, last_update: 5 } } } } });

	test("is moved to the wall time of the visitor, which v86 reads as UTC", () => {
		const emulator = machine();
		expect(setRtcToLocal(emulator, instant)).toBe(true);
		const rtc = emulator.v86.cpu.devices.rtc;
		expect(rtc.last_update).toBe(instant.getTime());
		// v86 reads the fields with the UTC getters, so they must equal the local getters of the same instant.
		const read = new Date(rtc.rtc_time);
		expect([read.getUTCFullYear(), read.getUTCMonth(), read.getUTCDate(), read.getUTCHours(), read.getUTCMinutes(), read.getUTCSeconds()]).toEqual([
			instant.getFullYear(),
			instant.getMonth(),
			instant.getDate(),
			instant.getHours(),
			instant.getMinutes(),
			instant.getSeconds(),
		]);
	});

	test("is left alone, and said so, on a machine that has none", () => {
		expect(setRtcToLocal(null, instant)).toBe(false);
		expect(setRtcToLocal({}, instant)).toBe(false);
		expect(setRtcToLocal({ v86: { cpu: { devices: {} } } }, instant)).toBe(false);
	});
});

describe("time ask", () => {
	test("is the time channel's ask and nothing else", () => {
		expect(isTimeAsk({ channel: "time", op: "ask" })).toBe(true);
		expect(isTimeAsk({ channel: "time", op: "set" })).toBe(false);
		expect(isTimeAsk({ channel: "sys", op: "ask" })).toBe(false);
	});

	test("is answered at most once in two seconds, and a dropped ask does not move the window", () => {
		expect(TIME_ASK_MIN_MS).toBe(2000);
		const allow = createTimeAskLimiter();
		expect(allow(10_000)).toBe(true);
		expect(allow(10_001)).toBe(false);
		expect(allow(11_999)).toBe(false);
		expect(allow(12_000)).toBe(true);
		expect(allow(13_000)).toBe(false);
		expect(allow(14_000)).toBe(true);
	});

	test("answers the first ask whatever the clock says", () => {
		expect(createTimeAskLimiter()(0)).toBe(true);
		expect(createTimeAskLimiter()()).toBe(true);
	});
});
