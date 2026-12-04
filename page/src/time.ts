// The message of the `time` channel (SPEC.md, "Channels and messages"): what the page sends so the guest shows the visitor's own time. Message shape only:
// nothing here knows a timer, a tab or a guest (PAGE-2).
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT

/** How often the page repeats `time set` while the link is up, in milliseconds: a daylight saving change or a guest clock that drifted is put right within it. */
export const TIME_SET_MS = 15 * 60 * 1000;

/** The length of the window in which the page answers one ask, in milliseconds: an ask inside it is answered once, when the window ends. */
export const TIME_ASK_MIN_MS = 2000;

/** Whether a message from the guest is `time ask`: the guest wants a fresh `time set` now (a tool's button, or a tool that started after the last one). */
export function isTimeAsk(message: { channel: string; op: string }): boolean {
	return message.channel === "time" && message.op === "ask";
}

/**
 * A rate limit for answering asks: the returned function takes the current time in milliseconds (`Date.now()` by default) and says when to answer this ask.
 * `0` is now (no answer went out within `minMs`). A number above 0 is the milliseconds to wait: the ask came inside the window, so one answer is due when it
 * ends, and it is the last ask's, because the answer is made then, with the time then. `null` means an answer is already due, so this ask needs nothing more.
 * The caller sets the timer; the limiter keeps none.
 */
export function createTimeAskLimiter(minMs: number = TIME_ASK_MIN_MS): (now?: number) => number | null {
	// When the last answer went out, or is due to go out.
	let answeredAt = Number.NEGATIVE_INFINITY;
	let waiting = false;
	return (now: number = Date.now()) => {
		if (waiting && now < answeredAt) return null;
		waiting = false;
		if (now - answeredAt >= minMs) {
			answeredAt = now;
			return 0;
		}
		answeredAt += minMs;
		waiting = true;
		return answeredAt - now;
	};
}

const pad = (n: number, width: number): string => String(n).padStart(width, "0");

/** The browser's IANA time zone name (`America/Toronto`), or undefined when it does not say. */
export function browserZone(): string | undefined {
	try {
		return Intl.DateTimeFormat().resolvedOptions().timeZone || undefined;
	} catch {
		return undefined;
	}
}

/**
 * The fields of `time set` for the moment `now`: `local` is the visitor's wall time (`YYYY-MM-DDTHH:MM:SS.mmm`, read with the browser's own zone and daylight
 * saving rule), `utc` the same instant in milliseconds since 1970, and `zone` the IANA name (the browser's by default, `null` for none) for the guest's log. The guest takes its bias from the difference of
 * the first two, so it is right in a zone with a half-hour offset and on either side of a daylight saving change.
 */
export function timeSetFields(now: Date = new Date(), zone: string | null | undefined = browserZone()): [string, string | number][] {
	const local = `${pad(now.getFullYear(), 4)}-${pad(now.getMonth() + 1, 2)}-${pad(now.getDate(), 2)}T${pad(now.getHours(), 2)}:${pad(now.getMinutes(), 2)}:${pad(now.getSeconds(), 2)}.${pad(now.getMilliseconds(), 3)}`;
	const fields: [string, string | number][] = [
		["local", local],
		["utc", now.getTime()],
	];
	// The IANA name is ASCII; anything else the browser might say is left out rather than sent for the guest to refuse.
	if (typeof zone === "string" && /^[\x21-\x7e]{1,40}$/.test(zone)) fields.push(["zone", zone]);
	return fields;
}

/** The part of a v86 machine's real-time clock that `setRtcToLocal` writes. v86 keeps the clock as milliseconds since 1970 and reads its fields as UTC. */
interface RtcDevice {
	rtc_time: number;
	last_update: number;
}

/**
 * Makes the machine's real-time clock read the visitor's wall time. ReactOS (like Windows 9x) takes the RTC for local time, so a clock that reads UTC shows UTC
 * whatever zone the guest is in; v86 has no option for this, so the clock's own counter is moved by the browser's offset. Returns false when the machine has
 * no clock to move (a different emulator, or one that has changed). Call it before `time set`, which makes the guest read the clock again.
 */
export function setRtcToLocal(emulator: unknown, now: Date = new Date()): boolean {
	const rtc = (emulator as { v86?: { cpu?: { devices?: { rtc?: RtcDevice } } } } | null)?.v86?.cpu?.devices?.rtc;
	if (!rtc || typeof rtc.rtc_time !== "number" || typeof rtc.last_update !== "number") return false;
	const at = now.getTime();
	rtc.rtc_time = at - now.getTimezoneOffset() * 60_000;
	rtc.last_update = at;
	return true;
}
