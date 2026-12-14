"""Exercise a warmed PvPlayer preview using the synthetic hd.mp4 from open_compare.py."""
from open_compare import C, W, u, window, owner, marker, clock, subprocess, time, Path
import sys

u.FindWindowExW.restype = W.HWND
u.FindWindowExW.argtypes = [W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR]
u.GetDpiForWindow.argtypes = [W.HWND]
u.GetClientRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
u.SendMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
exe, clip = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
dc = u.GetDC(None)
proc = subprocess.Popen([str(exe), str(clip)])
try:
    time.sleep(2.6)
    hwnd = window(proc.pid)
    if not hwnd or owner(hwnd) != proc.pid or marker(dc, hwnd, proc.pid) != 1:
        raise RuntimeError("Cannot see test markers")
    u.SendMessageW(hwnd, 0x100, 32, 1)  # Pause
    u.SendMessageW(hwnd, 0x101, 32, 0xC0000001)
    time.sleep(0.3)
    r = W.RECT()
    u.GetClientRect(hwnd, C.byref(r))
    y = r.bottom - round(63 * u.GetDpiForWindow(hwnd) / 96)
    alternating = clip.name == "changes.mp4"
    failures = 0
    for i, frac in enumerate([0.21, 0.73, 0.3, 0.61, 0.42, 0.86] * 2):
        if owner(hwnd) != proc.pid:
            raise RuntimeError("Test window closed")
        at = (y << 16) + round(r.right * frac)
        u.SendMessageW(hwnd, 0x200, 0, at)
        u.SendMessageW(hwnd, 0x201, 1, at)
        target = -1 if alternating and frac > 0.5 else 1
        # WM_LBUTTONUP may be a few pixels beyond the last WM_MOUSEMOVE.
        up = at + (round(0.01 * r.right) if alternating else 0)
        start = clock()
        errors = count = stale = 0
        confirmed = False
        seen = released = False
        retirement = None
        while clock() - start < 0.40:
            plane = u.FindWindowExW(hwnd, None, "PvPlayer.Workspace.1", None)
            shown = plane and u.IsWindowVisible(plane)
            if shown:
                seen = True
            elif seen and retirement is None:
                retirement = round((clock() - start) * 1000, 2)
            if not released and clock() - start >= (0.06 if i % 2 else 0.31):
                u.SendMessageW(hwnd, 0x202, 0, up)
                released = True
            if seen:
                value = marker(dc, hwnd, proc.pid)
                confirmed |= value == target
                if confirmed:
                    errors += value != target
                    stale += value == -target
                    count += 1
            else:
                time.sleep(0.002)
        failures += int(not count or retirement is None or errors != 0)
        print(i, "release" if i % 2 else "rest", "hide_ms", retirement,
              "samples", count, "miss", errors, "opposite", stale, flush=True)
    if failures:
        raise SystemExit(f"{failures} invalid or mismatched transitions")
finally:
    u.ReleaseDC(None, dc)
    h = window(proc.pid)
    if h and owner(h) == proc.pid:
        u.PostMessageW(h, 0x10, 0, 0)
    proc.wait(timeout=6)
