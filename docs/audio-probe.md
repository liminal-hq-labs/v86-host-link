# The audio probe

What ReactOS 0.4.16 in v86 answers when a guest program asks about its sound, measured for the audio channel (WP-KIT-4) before it was built. The questions are the plan's; the answers are what the guest said, through the probe build of `HLAUDIO.DLL` (`HLAUDIOP.DLL`, the module with an `audio probe` operation) over the host link, while the page watched the sound card's codec registers with Quill's `ac97` package (`codec()` and `onCodec`).

- **Image.** The current staged desktop, **without** the pre-installed AC'97 driver (reactos-liminal `feat/preinstall-ac97` is not merged): the saved state has the driver already set up. The demo rebuild will use the pre-installed image; the base mixer behaviour should be the same there, only the timing after a cold boot and sndvol32's saved line choice differ (the empty Volume Control window is sndvol32's, not the driver's).
- **Machine.** Quill's staged ReactOS 0.4.16 desktop (the QAGRR image and its saved state with the card's registers), v86 0.5.473, headless Chromium 156, the Host Link Kit's build of `ac97.js` loaded at run time from Quill's worktree. `HOSTLINK.EXE` and the module from this repository's test disc.
- **Run it again.** `make win32`, then `HLAUDIO_DLL=helpers/win32/dist/test/HLAUDIOP.DLL bash harness/make-test-media.sh && bun harness/probe-audio.ts` (about five minutes; `OUT` names where `probe.json` goes). `harness/check-audio.ts` is the product's own check of the same guest.
- **Date.** 2026-11-28.

## Answers

| Question | Answer |
|---|---|
| `mixerGetNumDevs` | 1: *AC'97 Sound Card*, driver version 0.1, `fdwSupport` 0, 4 destinations |
| Is the mixer empty? | No. 22 lines in 4 destinations and 37 controls. *Volume Control* (speakers) has 8 sources (Aux, Video, CD Audio, Line In, Microphone, Phone Line, PC Speaker and an unnamed wave line); *Recording Control* has 8 (Mono Mix, Stereo Mix, Aux, Video, CD Audio, Line In, Microphone, Phone Line); *Mono Mix* has none; *Mono Out* has 2 |
| Master controls (`mixerGetLineControlsA` on the speakers) | *Master Mute* (id 0, type `0x20010002`, uniform, 0 to 1) and *Master Volume* (id 1, type `0x50030001`, two channels, not uniform, 0 to 65,535 in 192 steps) |
| The wave line | Seen here, though the Quill notes list no separate Wave line: the speakers' sources of type `SRC_WAVEOUT` are two: *PC Speaker* (mono, listed first) and an unnamed line with *Wave Volume* (id 19, two channels, 0 to 65,535) and *Wave Mute* (id 20). A lookup by component type finds the first; the module takes the last |
| Does `mixerSetControlDetails` change the codec? | Yes, at once. Master volume writes register `0x02`, master mute its bit 15 (the level is kept and comes back on unmute), *Wave Volume* register `0x18`, *Wave Mute* its bit 15, *PC Speaker* register `0x0A` |
| What the driver makes of the mixer's value | A linear step in decibels, not in amplitude: attenuation steps (1.5 dB) = 31 times (65,535 minus the value) over 65,535. Written 65,535, 32,768, 16,384, 4,096 and 0 the master register read `0x0000`, `0x1010`, `0x1717`, `0x1D1D` and `0x1F1F` (attenuation 0, 16, 23, 29 and 31) |
| What the mixer reads back | What was written, exactly. At start it reads what the saved codec holds: master 65,535 (register 0), *Wave Volume* 48,623 (register `0x0808`, attenuation 8: 74 percent) |
| Does `MM_MIXM_CONTROL_CHANGE` arrive on the helper's window (`CALLBACK_WINDOW`)? | Yes, for a write the module made (5 control changes for 5 volume writes, 2 line changes for 2 mute writes) and for a write through a second mixer handle, as another program's would be (1 each; the helper then sent `audio mixer source=user`). No polling is needed |
| The guest's own Volume Control | `sndvol32` opens on this desktop as a small empty window with no sliders, so the visitor cannot move the guest's volume from it; the only other writer measured is a second handle |
| `waveOutGetNumDevs`, `waveOutGetDevCapsA` | 1; name *AC'97 Sound Card*, `vDriverVersion` 0x0001 (0.1), `dwFormats` 0xC000 (48 kHz 16-bit mono and stereo listed), `dwSupport` 0: no `WAVECAPS_VOLUME`, so `waveOutSetVolume` has nothing to act on (not called) |
| `waveInGetNumDevs`, `waveInGetDevCapsA` | 1; *AC'97 Sound Card*, 0.1 |
| Which formats open | 16-bit **stereo** at 22,050, 44,100 and 48,000 Hz; **mono** fails with `MMSYSERR_ERROR` at 22,050 Hz. The card's DAC rate then reads the rate asked for |
| `PlaySoundA(SND_MEMORY \| SND_ASYNC)` of a 1 kHz 1 s tone | A mono tone: returns `TRUE` and plays nothing (the open fails). A stereo tone at 22,050 Hz plays: the card's DAC rate reads 22,050, the pitch at the output is 1,002 Hz and the page's `dmaFrames` rise by 22,220 (22,440 on another run), 0.8 to 1.8 percent over the tone's 22,050; with the demo's own rows being drawn the rise is 24,242 (10 percent over: the tone's last part plays again) |
| Direct `waveOutOpen`, `waveOutWrite` of the same data | `WHDR_DONE` after 1.4 s at 22,050 Hz and 0.66 s at 44,100 and 48,000 Hz (the same 22,050 frames played faster): `dmaFrames` rise 22,220, 22,050 and 22,080 |
| The card's output matters | With the card's fallback output (a script processor, which the page gets when its Content-Security-Policy blocks the blob an audio worklet is built from) the same tone plays for 14.85 s: 327,414 frames, the tone repeating, `WHDR_DONE` at the end; the guest completed 1,488 buffers and raised 348 interrupts. With the worklet the count is the tone's. The demo's policy lets the worklet load (`blob:` in `script-src`); the card's fallback is Quill's to look at |
| System sounds (`SystemAsterisk`, `SystemExclamation`, `SystemHand`) | `PlaySoundA` returns `FALSE`: this desktop has no sound scheme, so `audio play` answers `played ok=0` |
| Under Wine with no audio driver (the Wine check) | 0 output devices, 0 input devices, 0 mixers: `audio devices` says so, `audio mixer` says `lines=0`, `audio set` is refused, `audio play` answers `played ok=1` (the asynchronous call returns before anything can fail) |

## What it changed

- **`audio-set` and `audio-play` are both offered.** The mixer is not empty and it drives the codec, so the channel is not reduced to `devices` and `play`.
- **The percent is the mixer's own** (PAGE-7). The plan squared a slider position into the mixer's range; the driver is linear in decibels, so that would have put the guest's 50 percent 22 dB below the speaker's own 50. The page converts; the module writes `percent × range / 100`.
- **The tone is stereo** (WIN-10).
- **`mastermute=0` is not enough for the badge** when the guest muted *Wave*; `audio set` also takes `wavemute` (SPEC.md).
- **The test sound's count is the tone's** with a live worklet output (22,220 for 22,050), so the check gates it within 15 percent and records the 5; the pitch is checked from a second play (PAGE-8).

## Not measured

- A change made in the guest's own Volume Control, which cannot be opened here (the second handle stands in for another program).
- `waveOutSetVolume` itself (`dwSupport` 0 says it has no device volume).
- Windows 95, 98 and ME: the module imports only what their WINMM has, and none of this was run on them.
- Recording (`waveIn`): the card and the driver list a device; nothing recorded.
