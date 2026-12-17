<h1><img src="assets/PvPlayer.svg" alt="" width="36" align="absmiddle"> PvPlayer</h1>

[简体中文](README.md)　|　**English**

**A Windows video player for motion designers and editors.** Open a fresh render, step through a cut to the beat, or compare two versions of a shot side by side.

[**Download the installer**](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.3/PvPlayer-v1.4.3-win-x64-Setup.exe) · [Portable ZIP](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.3/PvPlayer-v1.4.3-win-x64.zip) · [MSI and checksums](https://github.com/Mengj1ng/PvPlayer/releases/latest) · Windows x64

<p align="center"><img src="docs/pv-player.png" width="65.4%" alt="Frame 4986 of the Genshin Impact Citlali teaser with an audio waveform and a strip of shot colors below the video"> <img src="docs/pv-scopes.png" width="32.7%" alt="RGB waveform, CIE chromaticity, histogram and vectorscope for the same frame"></p>

## Preview speed

**How soon can you see the first frame?** On the same PC, PvPlayer took **0.36 s** to reopen a 1080p MP4 and **0.40 s** for a 4K ProRes MOV. PotPlayer took **2.63 s** and **2.73 s** respectively. These are medians from eight launches per clip after the first run.

![Time from process launch to the first visible video frame for each player, on the first run and after warm-up](docs/first-frame-1.4.3.en.svg)

**How closely does the picture follow the cursor?** When scrubbing the MP4, PvPlayer stayed within one frame of the cursor in **98.6%–99.6%** of samples. The 4K MOV kept updating with a median error of **two frames**. On this PC, PotPlayer updated the MOV when we released the mouse button.

![Share of samples within one frame of the cursor during a six-second drag in each player](docs/drag-1.4.3.en.svg)

<sub>PvPlayer 1.4.3 and PotPlayer 26.07.01 · Ryzen 9 9950X + RTX 3080 Ti · Each launch started a new process. We kept the Windows file cache intact. Each scrubbing test covered two drags and 720 samples. Results depend on media, settings and hardware.</sub>

[Test method and data](docs/benchmark-1.4.3.en.md) · [4K, 8K and alpha MOV playback tests (Chinese)](docs/acceptance-1.4.2.md)

## Motion design and compositing

- **Play a render straight from disk.** Drop in one PNG or EXR to play the sequence at your project frame rate. Pause on a frame and switch layers in a multichannel EXR.
- **Check alpha edges.** Switch between black, white and checkerboard backgrounds for transparent MOV, PNG and EXR files. Zoom in to spot dark fringes around hair or particles.
- **Loop a move.** Set in and out points to fine-tune the anticipation of a pose, the easing of a camera move or the tail of an effect.
- **Compare two versions in sync.** Drag a wipe across the shot to see what changed. Switch to difference mode to catch small shifts.

## Editing and delivery

- **Check timing against the beat.** Use the waveform and shot colors to see exactly where a hit, a burst of particles or a cut lands.
- **Check exposure and color.** Put false color, RGB parade and the vectorscope on a second screen to check highlights and match adjacent shots.
- **Check a batch of exports.** Scan the playlist for possible black frames and flashes. Jump to each result and export annotated stills with timecodes.

<p align="center"><img src="docs/pv-frame.png" width="65.4%" alt="Frame 2826 of the Genshin Impact Citlali teaser"> <img src="docs/pv-exposure.png" width="32.7%" alt="Seven exposure bands and their proportions in the false-color view"></p>
<p align="center"><sub>Genshin Impact · Citlali teaser, original frame and false-color view. All footage belongs to its respective rights holders. The source video is not included.</sub></p>

[User guide (Chinese)](docs/guide.md) · [Build instructions (Chinese)](docs/DEV.md) · [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) · [Third-party notices](THIRD_PARTY.md)

<details>
<summary><strong>What's new in v1.4.3</strong></summary>

The installer now shows the correct logo on startup. Playback is unchanged. If you already have 1.4.2 installed, you can skip this update.

[Full release notes (Chinese)](docs/release-1.4.3.md) · [Changelog (Chinese)](CHANGELOG.md)

</details>
