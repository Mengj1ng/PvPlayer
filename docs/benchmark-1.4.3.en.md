# MP4 and MOV desktop benchmarks

[简体中文](benchmark-1.4.3.md)　|　**English**　·　[Back to PvPlayer](../README.en.md)

We tested PvPlayer 1.4.3 and PotPlayer 64-bit 26.07.01.0 on December 18, 2026. Both ran on the same Windows x64 PC with a Ryzen 9 9950X, GeForce RTX 3080 Ti and 150% desktop scaling. We used local synthetic clips without audio and added no artificial load.

PvPlayer ran from a portable copy with background residency disabled. PotPlayer used the existing installation and settings, including its playlist. We left each player's seek behavior as configured. The results apply to these files, settings and hardware.

## Time to first frame

| Clip | Player | First launch | Warm median | Warm range |
| --- | --- | ---: | ---: | ---: |
| MP4 · 1080p60 H.264 | PvPlayer | 426.0 ms | 363.3 ms | 358.7–407.8 ms |
| Same MP4 | PotPlayer | 2623.1 ms | 2625.2 ms | 2607.4–2637.4 ms |
| MOV · 4K30 ProRes 422 HQ | PvPlayer | 400.7 ms | 398.3 ms | 384.9–422.1 ms |
| Same MOV | PotPlayer | 2738.0 ms | 2725.1 ms | 2717.2–2738.4 ms |

[All 36 launches](open-1.4.3.csv) · [Measurement script](../scripts/open_compare.py)

1. We opened an eight-second MP4 and a three-second MOV, alternating player order between rounds. Each player opened each clip once, then eight more times in separate processes. The warm median uses the last eight launches. The first launch is the first in this run. We did not reboot or flush the Windows file cache, so earlier trials may have affected it.
2. Timing began with the request to launch a process. We checked for red and blue markers on the desktop inside that process's visible window roughly every 2 ms. All 36 launches displayed the video. The time includes initialization, file opening and display. Each player kept its own startup window dimensions.
3. The table uses `first_ms`. For the MP4, the warm median time to a visible window alone (`window_ms`) was 50.5 ms for PvPlayer and 1594.5 ms for PotPlayer. Startup accounts for a substantial part of the gap, so these results cannot establish relative decoder throughput.

## How closely the picture follows the cursor

| Clip | Player | Drag after 1 s | Drag after 4.5 s | Median absolute error at each delay |
| --- | --- | ---: | ---: | ---: |
| MP4 · 1080p60 H.264 | PvPlayer | 717/720 · 99.6% | 710/720 · 98.6% | 1 frame / 1 frame |
| Same MP4 | PotPlayer | 13/720 · 1.8% | 13/720 · 1.8% | 48 frames / 48 frames |
| MOV · 4K30 ProRes 422 HQ | PvPlayer | 94/720 · 13.1% | 106/720 · 14.7% | 2 frames / 2 frames |
| Same MOV | PotPlayer | 0/720 · 0% | 0/720 · 0% | 173 frames / 68 frames |

[All 5,760 samples](drag-1.4.3.csv) · [Desktop capture reference](../tests/visible_drag.cpp)

- **Scoring.** A sample counts when the visible frame is within one source frame of the nearest frame under the cursor. We include the initial seek and the turn, and stop at mouse release. One frame spans about 16.7 ms at 60 fps and 33.3 ms at 30 fps. The percentage measures seek accuracy. It cannot tell you the playback frame rate or the share of dropped frames.
- **Clips.** Each 12-second test clip encodes `4 × frame number + 1` in 16 black and white bars across the center, least significant bit first, starting at frame zero. The MP4 is 1920×1080 at 60 fps, encoded with x264 and a maximum keyframe interval of 120 frames. The MOV is 3840×2160 at 30 fps in 10-bit ProRes 422 HQ. Both video areas measured 1920×1080.
- **Motion.** After detecting two different consecutive frames, we waited 1 or 4.5 seconds. We dragged from 73% to 48% of the timeline in three seconds, then back in three seconds. Each new process handled one drag. Two runs for each condition gave 16 drags. The delays test how soon scrubbing begins, without assuming that a cache is ready.
- **Capture.** We checked the foreground window, cursor position and video ownership. We used DXGI Desktop Duplication timestamps to sample the latest cursor position and visible frame at the midpoint of each 60 Hz interval. If the image stayed still, we kept the last frame. All 360 samples per run had readable frame numbers. Desktop capture can merge updates and excludes monitor response time.
- **Recalculate.** Group by `format, player, wait_ms`. With `x = pointer_px`, `w = span_px` and `N = 12 × fps`, integer division gives the nearest target frame as `(2 × x × N + w) // (2 × w)`. Count the share with `abs(visible_frame - target_frame) ≤ 1`. The tracks started 24 and 13 pixels from the left client edge and spanned 1872 and 1751 pixels for PvPlayer and PotPlayer respectively. A one-pixel shift can affect borderline samples, so the table also reports median error.

## What we observed

PvPlayer kept updating during 4K MOV drags, with at least 95% of samples within three frames. On all four MOV runs, PotPlayer held the frame visible at mouse-down until release. On the MP4, PotPlayer updated during the drag but often showed frames close to keyframes. Seek settings can directly affect these results.

In one of four PvPlayer MP4 runs, we briefly saw frame 94 about 81 ms after releasing the mouse. The image returned to the target frame, 525, about 6 ms later. This happened outside the scoring interval. The cause remains unconfirmed.
