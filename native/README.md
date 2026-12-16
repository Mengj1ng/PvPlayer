# PvScopes

This directory contains the source of the optional D3D11 scope renderer. Copyright and license notices are in HDRScopes/LICENSE, HDRScopes/THIRD_PARTY_NOTICES.md, HDRScopes/third_party/imgui/LICENSE.txt and HDRScopes/shaders/colorspaces.hlsli.

Source is the [Shadetail/HDRScopes v1.0.7 archive](https://codeload.github.com/Shadetail/HDRScopes/zip/refs/tags/v1.0.7). The archive retrieved on 2026-12-14 had SHA-256 9b032abf28d2d93470a9a0e1a7586b6152229da9bd2a72b96af9d4423766c740.

Changes by PvPlayer on 2026-12-14

- Retained the scope classes, utilities, GPU effects, ImGui core, DX11 backend and required shaders. No desktop capture, global hooks, monitor picker, test-pattern generation, network requests, executable or settings writer from upstream.
- Extracted scope selection, controls, readout and smart panel geometry from src/main.cpp to layout.h and panels.inl. Compact panels separate the toolbar and scale readouts to fit. In HDRScopes/shaders, waveform_ps.hlsl, chroma_ps.hlsl and histogram_ps.hlsl integrate nearby density bins at small sizes. No smoothing is applied to the independent raw probe or peak meter.
- Adapted UiFonts.h, layout.h and panels.inl for per-monitor DPI, a Segoe UI atlas, reserved header space and high-contrast controls. The adapter adjusts graph supersampling and input sampling independently of the playback output.
- Added adapter.cpp for a serialized, offscreen host, and video.hlsl for linearizing player RGB and converting 2020 primaries into scRGB. The core scope code and modified upstream portions remain under GPLv3. PvPlayer Rust code and the new video shader are AGPLv3 or later. Keep both licenses and the corresponding source with the package.

From the repository root run scripts/scopes.ps1 in PowerShell 7 with PV_CLANG pointing to llvm-mingw x64 UCRT clang++.exe. For a clean rebuild set CARGO_TARGET_DIR to a fresh directory. The exported pv_scopes_v2 consumes nineteen contiguous 32-bit fields (the last four encode scale in thousandths, supersampling factor, large text and sampling divisor in hundredths), borrowed frame bytes and a caller-owned BGRA destination. A null parameter block shuts down the worker and releases the D3D device.

## Dependency restoration in 0.8.2

The Git checkout excludes the unmodified ImGui source subset. The release package includes it. scripts/scopes.ps1 runs scripts/imgui.ps1 before compiling. The latter verifies every source against scripts/imgui.sha256, checks the archive digest listed above and extracts only missing files. An edited local source stops restoration. Set PV_HDRSCOPES_ARCHIVE to a local copy of the pinned source zip for an offline checkout. A fresh checkout without that archive needs network access on the first native build. DirectWrite now supports measuring and wrapping filenames. Font collection initialization runs on a worker while playback starts.

Changes by PvPlayer on 2026-12-15

- Keep an encoded texture alongside the linear input. Use encoded samples for default BT.1886 Rec.709 waveform, histogram and vectorscope plots. Preserve the linear signal for CIE coordinates and nit measurements. Invert the BT.1886 transfer for the matching 8-bit display readout.
- Accumulate chroma at 1024 × 1024. Make extents and hover circles opt-in. Integrate waveform density at display resolution, and draw a separate RGB histogram with area fill. The curve is filtered independently from the counts.
- Validate seven neutral patches and three 75% primary patches against final D3D11 output in src/scopes/hdr.rs. See [measurement limits](../docs/release-0.9.1.md).

PvPlayer changes on 2026-12-17 include shared chroma target coordinates, rounding of histogram ticks, and a tolerance for floating-point noise at the gamut boundary. See [scope validation](../docs/scope-calibration.md).
