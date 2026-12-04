# v86 Host Link specification

The host link is how a web page and the guest it runs in [v86](https://github.com/copy/v86) talk to each other: the clipboard, files, the clock, the screen's size and, with the Host Link Kit, the sound card, power, system information, the guest helper's log and the guest's pointer. It rides on the guest's first serial port (COM1), which v86 exposes to the page as `serial0-output-byte` (guest to page) and `serial_send_bytes(0, …)` (page to guest). Two codecs implement it and are held to the same bytes by [the shared vectors](#the-shared-vectors): the guests' `crates/host-link-wire` (Rust, `no_std`, no allocation, no panics) and the page library in `page/` (TypeScript). The design is in [docs/architecture.md](docs/architecture.md), the reasons in [docs/decisions.md](docs/decisions.md) (HL- for this file). The protocol was first built for Quill's ReactOS web demo (Quill's SITE-30 and SITE-31); see [PROVENANCE.md](PROVENANCE.md).

This file is the source of truth for the protocol **as built**. What is still planned (the pointer's behaviour beyond its two messages, the `html` and `png` clipboard formats, the `Transport` seam) is in [Planned](#planned).

The key words MUST, SHOULD and MAY are used as in RFC 2119.

## What is on the line

The port carries bytes in both directions with no framing of its own. Two kinds of frame share it, and anything outside a frame is **noise** and ignored (a console prompt, a stray `echo`).

- **`LHQ-FILE`**, the older frame, guest to page only: a file with a size, a name and an optional SHA-256. `SENDHOST.CMD` writes it from a batch file, so it is kept exactly as Quill's web demo plan defined it.
- **`LHQ-PKT`**, the packet, both ways: a header line and up to 4,096 bytes of payload, checked by a CRC-32. Messages are carried in packets.

A frame starts at the **start of a line**: the first byte received, any byte after an LF, or the byte after the end of a frame. A frame that begins in the middle of a line is noise.

## Frame grammar

```abnf
pkt-frame    = "LHQ-PKT" SP "1" SP channel SP id SP more SP length SP crc CRLF payload
file-frame   = "LHQ-FILE" SP "1" SP size SP name CRLF content file-end
file-end     = "LHQ-END" [SP sha256] CRLF

channel      = 1*16lcalpha                 ; known: ctl, clip, file, time, display, audio, power, sys, log, pointer
id           = number                      ; 0 to 4294967295, per direction, wrapping
more         = "M" / "E"                   ; M: more packets of this message follow; E: this one ends it
length       = number                      ; 0 to 4096, the payload's length in bytes
crc          = 8lchex                      ; lowercase
payload      = *OCTET                      ; exactly length bytes
size         = number                      ; 0 to 67108864, the content's length in bytes
name         = 1*128name-octet             ; any octet except 0x00-0x1F and 0x7F; UTF-8 is expected
content      = *OCTET                      ; exactly size bytes
sha256       = 64lchex
number       = "0" / (%x31-39 *9DIGIT)     ; no leading zeros, no sign, at most 10 digits
lcalpha      = %x61-7A
lchex        = DIGIT / %x61-66
CRLF         = %x0D %x0A
```

Rules the grammar cannot say:

- A header line is at most **64 bytes** for `LHQ-PKT` and **160 bytes** for `LHQ-FILE`, its CRLF included; `LHQ-END` is at most 80. The longest `LHQ-PKT` header, `LHQ-PKT 1 display 4294967295 M 4096 xxxxxxxx` and CRLF, is 46 bytes.
- Fields are separated by exactly one space. A line must end in CRLF; an LF alone is not a header.
- The digit after the frame name is the **frame version** and is `1`. A line that begins with either frame name and another version number does not parse (see [Errors](#errors)).
- The **CRC** is CRC-32 as zlib's `crc32` (IEEE 802.3: reflected, polynomial `0xEDB88320`, initial value and final XOR `0xFFFFFFFF`), over the header line from the `L` of `LHQ-PKT` through the last digit of `length` (the space before the CRC and the CRLF are not covered), followed by the payload bytes.
- `LHQ-FILE` content is read by count and is **not scanned**: it may hold anything, including text that looks like a frame. It has no checksum of its own unless `LHQ-END` carries a SHA-256.

### Worked example

A message `op=ok\nseq=1\n\n` (13 bytes) on `clip` as message 4, ending in this packet:

```text
header covered by the CRC   LHQ-PKT 1 clip 4 E 13
payload                     op=ok\nseq=1\n\n
CRC-32 of the two joined    49529bd1
on the line                 LHQ-PKT 1 clip 4 E 13 49529bd1\r\nop=ok\nseq=1\n\n
```

## Messages

A **message** is the payloads of one channel and id, in order, up to the `E` packet. Packets of different channels may interleave; each channel has at most one message open at a time. A packet whose id differs from the channel's open message **abandons** that message without a reply (the sender gave up or the line was restarted), and starts a new one.

Ids count messages **per direction**, from 0, one counter for every channel, wrapping at 2^32.

### Body

```abnf
body   = op-line *field-line LF data
op-line    = "op=" 1*32(lcalpha / DIGIT / "-") LF
field-line = key "=" *value-octet LF
key        = 1*32(lcalpha / DIGIT / "_" / "-")
data       = *OCTET
```

The first key is always `op`. A value is at most 256 bytes and contains no LF. A body has at most 16 fields, `op` included. The empty line ends the fields; everything after it is binary **data** and is not interpreted. Keys are case-sensitive; if a key repeats, the first counts. A body that breaks any rule is **malformed**: the receiver answers `code=malformed` and drops the message.

Text values and text data are UTF-8. Numbers are decimal ASCII with no sign. A `dib` body is a packed DIB (a `BITMAPINFOHEADER`, its colour table if any, the bits), as `CF_DIB` holds it.

### Reassembly

A receiver keeps the bytes of the open message for each channel. When the message would pass its **max** (the `max` of the sender's `hello`, or 8,388,608 bytes without one, and never less than 65,536) it answers `code=too-large`, drops what it has and drops the rest of that message's packets, up to its `E`. An unknown `op` on a known channel is answered `code=unknown` and otherwise ignored; a packet on a channel the receiver does not know is dropped, and the receiver answers `code=unknown` **once for the message** (on its first packet). Every error reply is a `ctl` message (see [Errors](#errors)).

## Channels and messages

`dir` is `g>p` for guest to page, `p>g` for page to guest. A key shown in brackets is optional; `u32` is a decimal number from 0 to 4294967295.

| Channel | `op` | dir | Keys and data |
|---|---|---|---|
| `ctl` | `hello` | both | `proto` u32 (`1`), `role` (`guest` or `page`), `app` (`HOSTLINK/0.1.0` or `host-link/0.1.0`), `caps` (the tokens of [Capabilities](#capabilities), at most 256 bytes), [`mods`: the guest's loaded channel modules, see [Capabilities](#capabilities)], [`window` u32: the bytes the page may have in flight, guest only; the helper names 4352 (one packet); default 16384 when none is named, never less than 4352], [`max` u32: the largest message the sender accepts] |
| `ctl` | `credit` | g>p | `n` u32: bytes the guest has taken off the port |
| `ctl` | `pause`, `resume` | both | `channel`: the channel to hold or release |
| `ctl` | `error` | both | `code` (see [Errors](#errors)), `id` u32 (the message at fault, when known), [`text`: a sentence for the log] |
| `ctl` | `bye` | both | none |
| `clip` | `offer` | g>p | `seq` u32 (the guest's clipboard sequence), [`text`, `rtf`, `dib`: the size of each format present], `source` (`user` or `self`) |
| `clip` | `data` | g>p | `seq` u32, `fmt` (`text`, `rtf` or `dib`); data: the bytes |
| `clip` | `ok` | g>p | `seq` u32 of a `set` |
| `clip` | `refused` | g>p | `seq` u32, `reason` |
| `clip` | `get` | p>g | `seq` u32, `fmt` |
| `clip` | `set` | p>g | `seq` u32, `formats` (comma list); then one `part` message per format |
| `clip` | `part` | p>g | `seq` u32, `fmt`; data: the bytes |
| `file` | `begin` | both | `id` u32 (the file's number, not a message id), `name`, `size` u32, [`sha256`: 64 lowercase hex digits] |
| `file` | `chunk` | both | `id` u32; data: at most 4,000 bytes, so the message is one packet |
| `file` | `end` | both | `id` u32 |
| `file` | `saved`, `failed` | g>p | `id` u32, and `path` or `reason` |
| `time` | `set` | p>g | `local`: the visitor's wall time as `YYYY-MM-DDTHH:MM:SS.mmm`, `utc`: milliseconds since 1970 (up to 16 digits, not a u32), [`zone`: the IANA name, for the guest's zone list and log only] |
| `time` | `ask` | g>p | none. The guest asks the page to send `time set` now (a tool's *Set from the page now*, or a tool that starts after the page's last `time set`). A page that does not know it ignores it |
| `display` | `fit` | p>g | `w`, `h` u32: the stage's size in device pixels |
| `display` | `modes` | g>p | `list`: the modes `EnumDisplaySettingsA` lists, `WxHxBPP` joined by commas |
| `display` | `changed` | g>p | `w`, `h`, `bpp` u32 |
| `audio` | `devices` | g>p | `out`, `in`, `mixers` u32 (counts), [`outname`, `inname`: the first device's name], [`driver`: `MAJOR.MINOR` of the output driver]. Sent each time a `hello` from the page lists `audio` (so a page that switched audio off and on, or reloaded, has it again) and when the guest's devices change |
| `audio` | `mixer` | g>p | [`master`, `wave`, `mic`, `rec`: percent of the mixer's own range, 0 to 100; the page applies any taper between its slider and these], [`mastermute`, `wavemute`, `micmute`: `0` or `1`], [`lines` u32: how many lines the mixer has, `0` for an empty one], `source` (`user` or `self`). Sent with `devices`; the first mixer a page hears is `user`, a repeat of what the page already knows is `self` |
| `audio` | `set` | p>g | [`master`: percent of the mixer's own range], [`mastermute`: `0` or `1`], [`wavemute`: `0` or `1`]; at least one; answered with `mixer` (`source=self`) or `ctl op=error code=refused` (no mixer, or no such control). Needs the feature `audio-set` |
| `audio` | `play` | p>g | `sound`: `test` (a 1 kHz tone of 1 s at 22,050 Hz, 16-bit stereo, which the helper makes in memory: an AC'97 driver opens only stereo) or a system sound (`asterisk`, `exclamation`, `hand`). Needs the feature `audio-play` |
| `audio` | `played` | g>p | `sound`, `ok` (`0` or `1`) |
| `audio` | `host` | p>g | `output` (`on`, `off`, `suspended` or `muted`), `mic` (`off`, `on`, `denied` or `unavailable`), `volume`: percent |
| `audio` | `stats` | p>g | `frames` u32 (frames the page has played since the card started), `underruns` u32, `rate` u32 (Hz), [`pitch` u32: the tone's measured frequency in Hz]. Sent only while the guest's sound card window is open (`audio watch`), at most twice a second |
| `audio` | `watch` | g>p | `state` (`open` or `closed`): the guest's sound card window (`HLTRAY.EXE`) is open or not. Sent by a window tool through the broker, never by the helper's module. See below |
| `audio` | `stream` | g>p | Linux only: `rate` u32, `format` (`S16_LE` and so on), `period` u32, `state` (`RUNNING`, `XRUN`, …), [`program`: the owner's `comm`] |
| `power` | `ending` | g>p | `kind` (`shutdown`, `logoff` or `end`: Windows 9x cannot tell shutdown from restart). A notice: the page never closes or reloads itself because of it |
| `power` | `shutdown`, `restart` | p>g | none; answered with `ending` or `ctl op=error code=refused`. `shutdown` needs the feature `power-shutdown` |
| `pointer` | `at` | g>p | `x`, `y` u32 (screen pixels) |
| `pointer` | `warp` | p>g | `x`, `y` u32 |
| `sys` | `get` | p>g | none |
| `sys` | `info` | g>p | `os` (`ReactOS 0.4.16`, `Windows 4.0.950`, `Linux 6.6.0`), `app`, `uptime` u32 (seconds), `memtotal`, `memfree` u32 (KiB), [`idle`: percent over the last second, needs the feature `sys-cpu`], `clock` (`YYYY-MM-DDTHH:MM:SS`), `bias` (minutes, signed), [`zone`] |
| `log` | `line` | g>p | `level` (`error`, `warn` or `info`), `src` (`hostlink`, `audio`, …); data: the line, UTF-8, at most 1,024 bytes |
| `log` | `level` | p>g | `level`: the least severe level the page wants |

**`audio watch`** is how the page knows the guest's sound card window is open, so `audio stats` is not streamed when nobody looks. A tool sends `open` when its window opens and again every 5 s while it stays open, and `closed` when it closes. It also sends `closed` when it starts and when the link comes up, which only asks for the page's state. The page answers every `watch` with its `audio host`. It starts `audio stats` (at most twice a second) on `open`, and stops on `closed` or 15 s after the last `open`, so a tool that went away with its window open does not leave the page streaming. A page that did not list `audio` is not told (`refused`, as for any message), and a `watch` changes nothing in the guest.

`bias`, and `db10` in a later version, are the only signed numbers: a decimal with a leading `-`, which is a value byte the body allows. Every message above is version 1 of its channel and fits one packet (`log line` at most 1,128 bytes); a state message is sent on change, debounced to at most 10 a second per channel, and a request is answered once.

The codecs know the frames, bodies, `ctl` and the credit rules. What the other channels' messages mean is the business of the packages that use them (the clipboard, files, time, display, audio, power, system, log and pointer packages); they are specified here so that both ends agree. A side that receives a message on a channel it supports but whose sender did not list it (or turned it off) answers `ctl op=error code=refused` and does nothing else; a channel it does not know at all is `unknown`.

Example, the guest offering its clipboard:

```text
LHQ-PKT 1 clip 41 E 52 <crc>\r\n
op=offer\nseq=17\ntext=23\nrtf=1840\ndib=0\nsource=user\n\n
```

## Capabilities

`hello`'s `caps` lists what a side offers. It is at most 256 bytes (the body's value limit) and a comma list of tokens:

```abnf
caps-value = token *("," token)
token      = name ["." version] / name "-" feature
name       = 1*16lcalpha                 ; a channel name, as in the frame grammar
version    = "2" / ... / "99"            ; no ".1": the bare name is version 1
feature    = 1*16(lcalpha / DIGIT)
```

- **A bare name** is the channel at version 1; `name.N` is version N, listed **beside** the bare name by a side that speaks both (`audio,audio.2`), so a reader that tests only for `audio` still finds it. `name-feature` is a **feature**: an optional ability within a channel version.
- **Each side uses a channel only when both list it, at the highest version both list.** With no common version the channel is off. A channel the other side did not list is never sent to it, and a message that arrives on one is answered `ctl op=error code=refused`.
- **A feature** is used only when both list it, except a feature that is only a sender's ability (`audio-play`, `power-shutdown`, `audio-set`: the page sends the request), which needs only the receiver's token.
- **A token that is not one of the three shapes, and a name or feature a side does not know, is ignored.** A list with no `caps` key is read as `clip,file,time,display`, the four channels the first pages and helpers spoke. `proto` stays `1`: a new `proto` is reserved for a change to frames, bodies or credits, never for a new channel.
- **The page lists only the channels the visitor has left on.** Turning one off sends a new `hello` without it, which the helper answers, so both sides agree at once; the helper then sends nothing on that channel and declines what arrives on it. A `hello` can change the list at any point of a session.
- **`mods`**, an optional key of the guest's `hello`, lists the channel modules the helper has loaded with their versions (`HLAUDIO/0.1.0,HLSYS/0.1.0`): comma-separated items with no space or control byte, at most 256 bytes. It is for diagnostics only and carries no meaning for the protocol.

The features and the channel versions that exist:

| Token | Meaning |
|---|---|
| `clip-html`, `clip-png` | The clipboard formats `html` and `png` (planned: see [Planned](#planned)); listed only by a side that will carry them |
| `time-zone` | The guest takes the zone's bias from `time set` (`local` minus `utc`) and sets it with `SetTimeZoneInformation`, which makes the guest read the machine's clock again; it does not set the clock. See [Time](#time) |
| `audio-set` | `audio set` (the page's volume request) is understood |
| `audio-play` | `audio play` is understood |
| `power-shutdown` | `power shutdown` and `power restart` are understood |
| `sys-cpu` | `sys info` carries `idle` |

Every channel is at version 1; a message change an older reader would misread is a new version (`audio.2`), and a new optional key or `op` within a version is a feature. The longest `caps` the kit plans (`clip,clip-html,clip-png,file,print,time,time-zone,display,audio,audio-set,audio-play,power,power-shutdown,sys,sys-cpu,log,pointer`) is 128 bytes.

A page and a helper that predate the kit see exactly what they saw before: the page's `caps` is `clip,file,time,display`, the helper's is `clip`, and nothing on the five new channels is sent to a side that did not list it.

## Hello

The `hello` exchange says who is on the line and starts a session. It is always the first message of a session.

- **The helper** sends `hello` when it opens the port. It answers every `hello` it receives with its own, which also tells the page that it is running after a restore. Until a page has said hello it sends its own again after 1 s and then every second, at most five times: the guest's serial driver can lose the page's first answer (see [Before the helper is up](#before-the-helper-is-up)), and a new transmission raises a new interrupt that reads what is waiting. The page treats each as it treats any `hello` below.
- **The page** sends `hello` when it attaches to a machine (a cold boot, or a restored state) and, until it hears one back, again every **5 s** at most. It answers a `hello` it did not ask for (the helper started after the page) with its own, once; a `hello` that arrives while its own is unanswered is the answer and is not answered, so two sides cannot ping-pong.
- A `hello` clears the receiver's reassembly state and, on the page, the credit account (see [Credits](#credits)); bytes the page queued before the save are gone with v86's input array, which a `hello` resets. The page sends its `time set` after every `hello` exchange, and again every 15 minutes while the link is up (see [Time](#time)).
- The helper must work with the defaults if the page's `hello` never reaches it.
- **The page does not speak first on a cold boot.** See [Before the helper is up](#before-the-helper-is-up): a byte the page sends while the guest's serial driver is still starting can leave the guest deaf for good.
- A `hello` is outside the credit account: the page does not know the window until the helper has told it.

## Time

A restored machine's clock starts at the moment its state was saved, and the guest's system time only reads the machine's clock at boot, so a visitor would see a time hours or days old. `time set` puts it right in two steps, which a page does together:

- **The page sets the machine's clock to the visitor's wall time.** v86 reads its real-time clock's fields as UTC, but ReactOS and Windows 9x take the clock for local time and show it as it is, so the page moves v86's clock by the browser's offset (the page library's `setRtcToLocal`, which writes the clock's counter; v86 has no option for it). A page that cannot, because the emulator is another one, still sends `time set`, and the guest then shows UTC.
- **The page sends `time set`, and the guest sets its zone.** `local` is the visitor's wall time, `utc` the same instant, and their difference is the visitor's offset from UTC at that moment, daylight saving included, so the guest needs no zone database. The helper's module (`time`, feature `time-zone`) calls `SetTimeZoneInformation` with that bias and no daylight rule, named after `zone` when it is there. On ReactOS this makes the kernel read the machine's clock again and take it as local time, so the guest's clock jumps to the visitor's time and its UTC is right; the module also has the taskbar's clock redraw at once, which would otherwise wait for its next minute. `SetLocalTime` is not used: in v86 it returns success and the clock does not move.

The guest can ask for it: **`time ask`** (guest to page, no fields) tells the page to do both steps at once, with the browser's time at that moment, as it does on a `hello`. The page answers an ask with a fresh `time set` and nothing else; it answers at most one ask in 2 seconds, and an ask inside that window is answered once when the window ends (the last ask's answer, made then with the time then, so a tool's button pressed just after the first reply still gets a fresh time; any other asks in the window add nothing), and a page that does not know `time ask` ignores it, so an asker waits for the `time set` and gives up after 5 seconds. There is no feature token for it: the ask is harmless to a page that ignores it. The helper's broker passes it like any message on a channel the tool subscribed to; it keeps no copy of `time set`, because the page can say it again within a second and a stored copy would only show the time of the last message, not the time now.

The page repeats both every 15 minutes while the link is up (the guest's clock drifts and a zone can change its offset on a daylight saving date), and after every `hello` exchange. Each `time set` makes the guest read the clock again, so the repeat also puts a drifted guest right. A `local` or `utc` the module cannot read is answered `ctl error code=malformed`, and a bias the system will not take `refused`.

ReactOS 0.4.16 does not read the `RealTimeIsUniversal` registry value (its configuration table lists the value and ignores it), so there is no way to tell it that the clock is UTC; the clock is moved instead.

## Credits

The page-to-guest direction is paced by **credits**, so that a 30 MB file cannot fill the guest's input buffer faster than the helper empties it. The guest-to-page direction needs none: the page drains every byte as v86 delivers it, and the helper writes at most one packet at a time per channel.

**One packet in flight.** v86's serial port stops delivering to the guest when it holds more than one packet while the guest also transmits (Quill's WP-HOST-1 spike measured 8 of 8 transfers of 1 MiB at one 4,096-byte packet in flight, against 0 of 3 at two packets and 2 of 11 at four), so the window the helper names is one packet and the credit is per packet, not per 4,096 bytes.

- The helper's `hello` names `window=4352`: one longest packet (4,142 bytes with its header) with room to spare, within the 64 KiB input buffer it asked for with `SetupComm`. The page **never has more frame bytes outstanding than the window**, counting every byte of every frame it sends (header lines and payloads) except `hello`; so a second full packet waits for the credit, and a few small ones may go together.
- The helper sends `ctl op=credit n=<bytes>` **after each packet** it has taken off the port: `n` is every byte it has taken since its last credit (the packet's frame, and any noise before it). A packet that arrives in several reads is credited once, when it is whole; a `hello` is outside the account and is not credited. The page subtracts `n` from its outstanding bytes, never below zero, so a repeated or oversize credit cannot raise the window.
- A frame is sent only if it fits in what remains. If the page has frames to send and no credit has arrived for **5 s**, it stops with a status line (state `stalled`) rather than flooding the guest; the next credit clears it. Nothing the page can do to the UART brings a stalled guest back: the diagnostics row says so.
- **Keepalive and timeout.** While the helper is waiting for the parts of a `set` it sends `ctl op=credit n=0` every 500 ms, which the page ignores but which makes a guest whose serial driver lost a receive interrupt read what is waiting. A half-read frame the helper gives up after 1.5 s is answered `ctl op=error code=malformed` and credited for the bytes taken; a `set` whose parts stop for 15 s is answered `clip op=refused reason=timeout`.
- **Half duplex for bulk data.** The helper does not start a large message of its own while it is taking a page message, and the page does not start a paste while a download from the guest is arriving; a 4 KiB-each-way echo stalled in 2 of 5 runs.
- **Priority.** Each side queues messages per channel and sends packets in the order `ctl`, `clip`, `power`, `pointer`, `time`, `display`, `audio`, `sys`, `log`, `file`: whenever a packet can be sent, the highest channel with one waiting goes first, and a channel's own messages go in order. `power` is high because a shutdown notice must not wait behind a file, `pointer` because it is small and late is useless, and `log` and `file` are last. A 30 MB file therefore never holds a paste up for more than one packet (about 5 ms at the measured rate). `pause` stops the sender serving a channel until `resume`.

A timeline with the helper's window (every number is frame bytes; a full packet is 4,142):

| Time | Event | Outstanding | Available |
|---|---|---|---|
| 0 s | helper `hello window=4352` | 0 | 4352 |
| 0.0 s | page sends one full file packet | 4142 | 210 |
| 0.0 s | a 62-byte `time set` is sent ahead of the next file packet | 4204 | 148 |
| 0.0 s | the next full packet waits | 4204 | 148 |
| 0.005 s | helper `credit n=4204` | 0 | 4352 |
| 0.005 s | page sends the next full packet | 4142 | 210 |
| 5.1 s | no credit has come: the page is `stalled` and sends nothing | 4142 | 210 |
| 6.0 s | helper `credit n=4142` (the guest was busy) | 0 | 4352 |

## Before the helper is up

v86's serial port and ReactOS's `serial.sys` (an interrupt handler that reads the interrupt identification register once and queues a DPC to drain the port) lose the interrupt that makes the guest read, when bytes are waiting in the port at the moment the guest's driver enables its interrupts. Quill's WP-HOST-3 measured it on a cold boot and in a state saved afterwards (the port's `ints` 4100, `iir` 12, `lsr` 97; 357 bytes waiting; the driver's one read of the 'junk' byte when a program sets the line control, then nothing; a fresh edge from the page, modem-line toggles and a second `hello` did not help, and clearing the port's pending bits from inside the emulator at once restored it). The cause is the port's own: its transmit-empty interrupt is pending from power-on, bytes arrive before the driver has taken it, the receive interrupt takes priority and the line is never low again, and the driver's single-shot handler is only run by an edge.

So, for the guest to be reachable:

- **A cold boot must not receive anything before the guest has spoken.** The page holds its first `hello` until the helper's own `hello` (or any byte) has come from the guest, and the state builder does the same, then sends `hello`; the helper answers within 0.1 s (measured). A `hello` the page sends before the emulator's serial device exists is dropped by v86; the next retry (5 s) is the first that arrives.
- **A saved state must be taken with the port idle**: no bytes queued, the port's pending bits clear (`ints` 0 in `uart0`). The harness's state builder checks it and refuses to save otherwise.
- **The helper keeps what is waiting.** It purges only its own old output when it opens the port, so a `hello` the driver took in before the helper started is read and answered at once.
- The helper cannot repair the port from the guest (nothing in the driver's interface writes the interrupt enable register or reads the interrupt identification register outside its handler).

## Errors

- A line that starts `LHQ-` but does not parse is **skipped**: nothing is replied. The receiver scans for the next `LHQ-` at the start of a line and counts the error (`header`). The line's would-be payload is read as noise.
- A packet whose **CRC is wrong** is dropped with every other packet of its message (the receiver notes the message id and drops packets of it up to its `E`), and the receiver sends `ctl op=error code=crc id=<id>`. A bad CRC is never read as data. Version 1 does **not** resend: every clipboard and time message is safe to repeat, the visitor repeats a copy or a paste, and a file is marked damaged in the list, as `LHQ-FILE` is.
- A message larger than the receiver's `max` is refused with `code=too-large`. An unknown channel or `op` gets `code=unknown`. A malformed body gets `code=malformed`. A request that is understood and declined (no privilege, no mixer, a channel its sender did not list or turned off) gets `code=refused`.
- A `hello` with a `proto` higher than the receiver knows gets `code=version` (once), and the receiver then stays quiet. The page then says "The PC's link helper is a different version: clipboard sharing is off".
- After an `LHQ-FILE`'s content, anything other than `LHQ-END` (with an optional SHA-256) is a `trailer` error: the file is damaged, the bytes through the next LF are dropped, and the parser resynchronises.

| `code` | Meaning | `id` is |
|---|---|---|
| `crc` | A packet failed its CRC; the message is dropped | The message's id |
| `too-large` | The message is past the receiver's `max` | The message's id |
| `unknown` | An unknown channel or `op` | The message's id |
| `malformed` | The body breaks the body rules | The message's id |
| `version` | The `hello`'s `proto` is newer than the receiver knows | The `hello`'s id |
| `refused` | The request was understood and declined | The message's id |

v86's serial line is lossless, so an error means a bug or a second writer on the port; the harness's counts of each code are part of every test, and the page's diagnostics *Link* row shows them.

## Versions and restore

- The digit after the frame name is the frame version; `hello`'s `proto` is the protocol version. Both sides speak version 1; a channel's own version is in `caps`. A new frame version is a new line shape that older parsers skip; a new protocol version changes the messages. A side that sees a `proto` above its own does not guess. A helper or page built before the kit never receives the new channels, because the other side sends a channel only when its peer listed it; a stray packet is answered `code=unknown` once and dropped.
- **Restore.** A saved state holds the helper already running with the port open. After a restore the page attaches and sends `hello`; the helper answers at once, and the page learns the window again. Credit starts from zero outstanding, because whatever the page had queued went with v86's input array.
- **Cold boot without a helper.** No `hello` ever comes back; the page keeps retrying every 5 s at most, shows "no helper" in the *Link* row, and nothing else changes.

## Limits

| What | Limit |
|---|---|
| Packet payload | 4,096 bytes |
| `LHQ-PKT` header line | 64 bytes with CRLF (the longest is 46) |
| `LHQ-FILE` header line | 160 bytes with CRLF; name 1 to 128 bytes; size up to 67,108,864 (64 MiB) |
| `LHQ-END` line | 80 bytes with CRLF |
| Channel name | 1 to 16 lowercase letters |
| Message id | 0 to 4,294,967,295 per direction |
| Body keys | key 1 to 32 bytes; value up to 256 bytes; up to 16 fields |
| `caps` and `mods` values | 256 bytes |
| `log line` data | 1,024 bytes |
| Message size | the receiver's `max`: 8,388,608 by default, never below 65,536 |
| `file chunk` data | 4,000 bytes |
| Credit window | 16,384 by default, never below 4,352 |
| Credit step | the helper sends a credit after 4,096 bytes or more |
| Hello retry | 5 s, until answered |
| Credit timeout | 5 s |
| Per-format limits (enforced by the clipboard and file work packages, not by the codecs) | text 1 MiB, RTF 4 MiB, picture 4 MiB from the guest and 4,096 pixels a side into it, drop 32 MiB, download 64 MiB |

## The guest's codec

`crates/host-link-wire` is the crate every Rust helper links: `#![no_std]`, `forbid(unsafe_code)`, no `alloc`, and no `unwrap`, `expect`, `panic` or slice indexing (clippy denies them). It is integer-only.

- `Parser` takes a 4,096-byte buffer from the caller and holds one header line; `feed(bytes, sink)` reports `Event::Packet` (CRC held), `FileBegin`, `FileData`, `FileEnd` or `Error` (`Header`, `Crc`, `Trailer`, each with the byte offset of the frame that failed). A split anywhere gives the same events.
- `Assembler` and `Mux` reassemble messages into buffers the caller owns, with the abandon, poison and `too-large` rules above. `Body` reads a body without copying; `BodyWriter` writes one.
- `encode_packet`, `encode_message`, `encode_file_header` and `encode_file_trailer` write frames into a caller's buffer.
- `Credit` is the sender's account and `CreditReporter` the receiver's count of bytes owed. `Channel` knows the ten channels (`Channel::PRIORITY` is the send order) and `ErrorCode` the six codes; a `Mux` built with `new` has the five lanes of the first helpers (`ctl`, `clip`, `file`, `time`, `display`) and answers the kit's channels `unknown`, one built with `with_lanes` has a lane for each.

`crates/host-link-guest` reads the page's `caps` without allocating or failing (`caps::PageCaps`: the versions of each channel and the known features as bits), sends a channel only when the page listed it, and builds its own `caps` and `mods` in a 256-byte buffer (`caps::CapsBuf`).

## The page's package

`page/` has the same parser, encoders, reassembly and `Credit` in TypeScript (`frame.ts`, `message.ts`, `flow.ts`), and `link.ts`, which adds `hello` and its retry, the per-channel send queues in priority order, the error replies and the statistics. `caps.ts` has `parseCaps`, `formatCaps`, `hasChannel`, `channelVersion`, `hasFeature` and `negotiate`; the link's `hello` lists the `caps` option (default `clip,file,time,display`), `setCaps` changes it and sends a new `hello`, and `stats()` shows the peer's tokens parsed (`peer.parsed`) and its `mods`. `attach(emulator)` joins a `Link` to v86's COM1. The clipboard (`src/clip/`: the state machine, RTF, DIB and the browser's clipboard) is in it too; the time message's fields and the clock move (`time.ts`) are; files and display are not yet; the kit's channels are the glue's to use through `send` and the `message` event. `audio.ts` has the `audio` channel's shapes and nothing else: `setFields`, `playFields`, `hostFields` and `statsFields` write the page's four messages, `parseDevices`, `parseMixer` and `parsePlayed` read the guest's three; it knows no sound card and no taper.

## The shared vectors

`vectors/data/` holds named cases as a pair: `NAME.bin` (the bytes on the line) and `NAME.json` (what both codecs must report). `vectors/gen_vectors.py` writes them from this specification with zlib's CRC-32, independent of both codecs; `--check` fails when the files differ, so a change to either needs the generator and this file changed with it. Each codec's tests read every vector fed whole, one byte at a time, split in two at every point and split at random, so any chunking must give the same result.

The JSON holds:

- `max`: the receiver's largest message (optional, default 8,388,608).
- `events`: what the frame parser reports, in order.
  - `{"kind": "packet", "channel", "id", "more", "payload_hex"}`, where `channel` is `unknown` for a name that is not one of the ten.
  - `{"kind": "file-begin", "size", "name"}`, `{"kind": "file-data", "data_hex"}` (consecutive ones joined, because their split depends on the input's) and `{"kind": "file-end", "sha256"}` (the digits or `null`).
  - `{"kind": "error", "error", "offset"}`: `error` is `header`, `crc` (with `channel` and `id`) or `trailer`; `offset` counts bytes from the start of the vector to the first byte of the frame that failed, so a codec shows where it resynchronised by what it reports next.
- `messages`: what the message layer reports, in order: `{"kind": "message", "channel", "id", "op", "fields", "data_hex"}` (`fields` is every `[key, value]` in order, `op` first) or `{"kind": "error", "code", "channel", "id"}` with `code` one of `crc`, `too-large`, `unknown`, `malformed`.

The vectors cover each message kind, a message over several packets (4,096, 4,096 and the rest), a zero-length packet, the largest header and payload, id wrap, interleaved channels, a new id abandoning an open message, `LHQ-FILE` with and without a SHA-256 and with content that looks like frames, noise before, between and after frames and mid-line, a header split at every point, a bad CRC (single and in the middle of a message), seven kinds of bad header, an unknown channel, a message over `max` and exactly at it, three malformed bodies, the kit's `hello` with its tokens and `mods`, a `caps` value of exactly 256 bytes, the `refused` code, and every message of `audio`, `power`, `pointer`, `sys` and `log` (with kit channels interleaved).

## The conformance sessions

`sessions/data/` holds scripted exchanges between a page and a helper, written by `sessions/gen_sessions.py` from this file (`--check` fails when the files differ). `tools/hostlink-conformance` replays them over a pty or a socket against a helper (`HOSTLINK.EXE` under Wine, or any program that speaks the link) and prints a pass, fail or skip for each. A session names what the helper must list in its `hello` (`requires`): one its `caps` do not cover is skipped, never failed. The sessions cover the hello exchange, a credit after each packet, the clipboard, every error code a helper can send, and the capability cases: a page with and without a token, a `.2` token on one side only, a list of exactly 256 bytes, an unknown token, a list with no `caps`, and a channel turned off and on by a new `hello`.

## Planned

Not built yet; each is additive to protocol 1 and arrives with the package named.

- **The pointer's behaviour.** `pointer at` and `pointer warp` are specified above; what a page does with them (correcting Follow after a mode change) and the rate a helper sends `at` (at most 30 a second) arrive with WP-KIT-9.
- **The clipboard formats `html` and `png`**, offered by guests that have them to a page whose `hello` lists `clip-html` and `clip-png` (WP-HLG-2).
- **The `Transport` seam**, so `attach` can use a transport other than COM1 (`serial(n)` by default, `virtioConsole(n)` for Linux guests) (WP-HLG-2).
