// The demo's end-to-end check: a real ReactOS guest in v86, in headless Chromium or Firefox, from this repository's own builds. It restores
// a staged desktop (no helper on its disk), inserts the test disc, starts HOSTLINK.EXE through the Run box, and checks the link both ways
// with Notepad as the guest's application. Input goes only through v86's keyboard API; pixels come from the page's own screenshots.
//
// (c) Copyright 2026 Liminal HQ, Scott Morris
// SPDX-License-Identifier: Apache-2.0 OR MIT
//
// usage: bash harness/make-test-media.sh && bun harness/check-demo.ts        (BROWSER=firefox for Firefox; OUT=dir; PORT=8181; SLOW=2 doubles the waits)
// It starts the demo server itself (demo/serve.ts) and stops it by its own PID. HL_MACHINE_DIR names the staged machine; MEDIA=cdrom or fda.
import fs from "node:fs";
import path from "node:path";
import { KEY, openGuest } from "./guest.ts";

const media = process.env.MEDIA === "fda" ? "fda" : "cdrom";
const driveLetter = media === "fda" ? "A" : "D";
const { base, outDir, slow, sleep, record, page, requests, problems, shot, press, run, stats, until, restoreDesktop, finish, context } = await openGuest({ name: "", defaultPort: 8181 });
const sample = "Hello from the page: 123 ABC";

let failedCount = 0;
try {
	// 1. Restore the machine and wait for the desktop.
	await restoreDesktop();
	await shot("01-restored", "guest");

	// 2. A cold link: the page has sent nothing, because the guest has not spoken.
	const cold = await stats();
	record("page-silent-before-guest-speaks", cold.bytesOut === 0 && cold.state === "waiting" && cold.peer === null, { state: cold.state, bytesOut: cold.bytesOut });

	// 3. Insert the disc through the page's own button and start the helper from the Run box.
	await page.selectOption("[data-media]", media);
	await page.click("[data-insert]");
	await page.waitForFunction(() => /^Inserted/.test(document.querySelector("[data-media-note]")!.textContent || ""), null, { timeout: 30000 });
	await sleep(15000);
	const helloFrom = Date.now();
	await run(`${driveLetter}:\\HOSTLINK.EXE`);
	await shot("02-run-box", "guest", { x: 0, y: 360, width: 300, height: 260 });
	const helloMs = await until("hello", () => window.demo.link.stats().state === "ready" && window.demo.link.stats().peer !== null, 60000);
	const up = await stats();
	await page.waitForFunction(() => /^up, HOSTLINK\//.test(document.querySelector("[data-row=link]")?.textContent ?? ""), null, { timeout: 5000 }).catch(() => {});
	const linkRow = await page.textContent("[data-row=link]");
	record("helper-hello", helloMs !== null && /^HOSTLINK\//.test(up.peer?.app ?? "") && up.peer.caps.includes("clip") && /^up, HOSTLINK\//.test(linkRow ?? ""), { helloMs, sinceRunMs: Date.now() - helloFrom, app: up.peer?.app, caps: up.peer?.caps, linkRow, drive: driveLetter + ":", media });
	if (helloMs === null) throw new Error("no hello");
	await shot("03-panel-up", "panel");
	await shot("04-guest-helper-started", "guest");

	// The guest's serial driver can lose the page's answering hello, so the helper says hello again each second until a page has answered
	// (SPEC.md "Hello"); the page's own 5 s retry is no longer what ends the wait. Two helper hellos at least have arrived once it is settled
	// (the first, and the answer to the page's hello), within 2.5 s.
	await sleep(2500);
	const settled = await stats();
	record("helper-hello-settled", settled.packetsIn >= 2, { packetsIn: settled.packetsIn, bytesIn: settled.bytesIn, helloMs: settled.helloMs });

	// 3b. The helper's module: HLTEST.DLL beside it on the disc is loaded, so `hello` lists its channel and file. With `sys` listed by the
	// page, the module answers `sys get`.
	if (media === "cdrom") {
		// The helper keeps its own log lines (a module it refused, and why) until a page that lists `log` says hello.
		await page.evaluate(() => window.demo.link.setCaps(["clip", "file", "time", "display", "log"]));
		await sleep(2000);
		const lines = await page.evaluate(() => window.demo.log.filter((m: any) => m.channel === "log").map((m: any) => new TextDecoder().decode(m.data)));
		record("helper-log-lines", true, { lines });
		record("helper-lists-its-module", settled.peer.caps.includes("sys") && settled.peer.caps.includes("sys-cpu") && settled.peer.mods.includes("HLTEST/0.1.0"), { caps: settled.peer.caps, mods: settled.peer.mods });
		await page.evaluate(() => window.demo.link.setCaps(["clip", "file", "time", "display", "sys"]));
		await sleep(1500);
		const logBefore = await page.evaluate(() => window.demo.log.length);
		await page.evaluate(() => window.demo.link.send("sys", "get"));
		const sysMs = await until("sys info", (n: number) => window.demo.log.slice(n).some((m: any) => m.channel === "sys" && m.op === "info"), 15000, logBefore);
		const info = await page.evaluate((n: number) => window.demo.log.slice(n).find((m: any) => m.channel === "sys" && m.op === "info")?.fields ?? null, logBefore);
		record("module-answers-sys-get", sysMs !== null && info?.os === "HLTEST" && info?.app === "HLTEST/0.1.0", { sysMs, info });
	}

	// 4. Page to guest: the text box and its button, then Notepad's paste shows what the PC clipboard now holds.
	await page.fill("[data-clip-text]", sample);
	await page.click("[data-send]");
	await page.waitForFunction(() => /^The PC has the text/.test(document.querySelector("[data-clip-note]")!.textContent || ""), null, { timeout: 20000 * slow }).then(
		() => record("send-to-pc-clipboard-ok", true, { note: "the helper answered ok" }),
		async () => record("send-to-pc-clipboard-ok", false, { note: await page.textContent("[data-clip-note]") }),
	);
	await run("notepad");
	await sleep(8000);
	await press([KEY.ctrl, KEY.v]);
	await sleep(2500);
	await shot("05-guest-notepad-pasted", "guest");

	// 5. Guest to page: Notepad's text is selected and copied; the helper's offer arrives, and Read fetches the data into the box.
	const offersBefore = await page.evaluate(() => window.demo.log.filter((m: any) => m.op === "offer").length);
	await press([KEY.ctrl, KEY.a]);
	await sleep(400);
	await press([KEY.ctrl, KEY.c]);
	const offerMs = await until("offer", (n: number) => window.demo.log.filter((m: any) => m.op === "offer").length > n, 15000, offersBefore);
	const offer = await page.evaluate(() => window.demo.offer?.fields ?? null);
	record("guest-copy-offer-arrives", offerMs !== null && Number(offer?.text) === sample.length, { offerMs, offer });
	await page.fill("[data-clip-text]", "");
	await page.click("[data-read]");
	const readMs = await until("read", () => window.demo.lastRead !== null, 15000);
	const got = await page.inputValue("[data-clip-text]");
	record("guest-copy-data-arrives-exact", got === sample, { readMs, got, sent: sample });
	await shot("06-panel-clipboard", "panel");

	// 6. A rich copy from HLCLIP.EXE (the helper's test program): the offer lists rtf and text.
	const rtfBefore = await page.evaluate(() => window.demo.log.length);
	await run(`${driveLetter}:\\HLCLIP.EXE rtf`);
	const rtfMs = await until("rtf", (n: number) => window.demo.log.slice(n).some((m: any) => m.op === "offer" && m.fields.rtf !== undefined), 20000, rtfBefore);
	record("hlclip-rtf-offer", rtfMs !== null, { rtfMs });

	// 7. Errors: none either way. Requests: none left this origin.
	const end = await stats();
	record("no-link-errors", Object.keys(end.errors).length === 0 && Object.keys(end.peerErrors).length === 0, { errors: end.errors, peerErrors: end.peerErrors, bytesIn: end.bytesIn, bytesOut: end.bytesOut, messagesIn: end.messagesIn, messagesOut: end.messagesOut, state: end.state });
	const outside = requests.filter((url) => !/^(data:|blob:|about:)/.test(url) && new URL(url).origin !== base);
	record("no-request-left-127.0.0.1", outside.length === 0, { requests: requests.length, outside });
	record("no-page-errors", problems.length === 0, { problems });
	await shot("07-panel-final", "panel");
	fs.writeFileSync(path.join(outDir, "requests.txt"), requests.map((url) => url.replace(base, "")).join("\n") + "\n");
	await context.close();
} catch (error) {
	record("run", false, { error: String(error) });
} finally {
	failedCount = await finish();
}
if (failedCount > 0) process.exit(1);
