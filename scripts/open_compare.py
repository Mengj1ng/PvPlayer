"""Windows interactive comparison. Sample two known color patches, never save screen images."""
import argparse
import csv
import ctypes as C
import ctypes.wintypes as W
from pathlib import Path
import subprocess
import time

u, g = C.windll.user32, C.windll.gdi32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
u.GetDC.restype = W.HDC
u.GetDC.argtypes = [W.HWND]
u.ReleaseDC.argtypes = [W.HWND, W.HDC]
g.GetPixel.argtypes = [W.HDC, C.c_int, C.c_int]
g.GetPixel.restype = W.DWORD
u.GetWindowThreadProcessId.argtypes = [W.HWND, C.POINTER(W.DWORD)]
u.IsWindowVisible.argtypes = [W.HWND]
u.WindowFromPoint.argtypes = [W.POINT]
u.WindowFromPoint.restype = W.HWND
u.GetWindowRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
u.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
clock = time.perf_counter


def make(root):
    for name, size, rate, options in [
        ("hd.mp4", "1920x1080", 60, ["-c:v", "libx264", "-preset", "veryfast", "-g", "120",
                                    "-crf", "18", "-pix_fmt", "yuv420p"]),
        ("changes.mp4", "1920x1080", 60, ["-c:v", "libx264", "-preset", "veryfast", "-g", "120",
                                         "-crf", "18", "-pix_fmt", "yuv420p"]),
        ("uhd.mov", "3840x2160", 30, ["-c:v", "prores_ks", "-profile:v", "3",
                                     "-pix_fmt", "yuv422p10le"]),
        ("png/frame%04d.png", "640x360", 24, ["-pix_fmt", "rgb48be"]),
        ("exr/frame%04d.exr", "640x360", 24, ["-c:v", "exr", "-format", "half",
                                              "-pix_fmt", "gbrpf32le"]),
    ]:
        dst = root / name
        dst.parent.mkdir(exist_ok=True, parents=True)
        seq = "%" in name
        vf = [f"testsrc2=size={size}:rate={rate}"]
        for x, a, b in [(0.20, "red", "blue"), (0.51, "blue", "red")]:
            box = f"drawbox=x=iw*{x}:y=ih*0.22:w=iw*0.29:h=ih*0.56:t=fill:color="
            vf.append(box + a)
            if name == "changes.mp4":
                vf.append(box + b + ":enable='gte(n,240)'")
            if seq:
                vf.append(box + b + ":enable='gte(n,12)'")
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-n", "-f", "lavfi",
                        "-i", ",".join(vf), "-frames:v", str(48 if seq else rate * (8 if name.endswith(".mp4") else 3)),
                        "-an", *options, str(dst)], check=True)


def owner(hwnd):
    pid = W.DWORD()
    u.GetWindowThreadProcessId(hwnd, C.byref(pid))
    return pid.value


def window(pid):
    choices = []

    @callback
    def visit(hwnd, _):
        if u.IsWindowVisible(hwnd) and owner(hwnd) == pid:
            r = W.RECT()
            if u.GetWindowRect(hwnd, C.byref(r)):
                choices.append(((r.right - r.left) * (r.bottom - r.top), hwnd))
        return True

    u.EnumWindows(visit, 0)
    return max(choices, default=(0, None))[1]


def marker(dc, hwnd, pid):
    r = W.RECT()
    if not u.GetWindowRect(hwnd, C.byref(r)) or r.right - r.left < 220:
        return 0
    result = []
    for x in (0.39, 0.61):
        p = W.POINT(round(r.left + x * (r.right - r.left)), (r.top + r.bottom) // 2)
        if owner(u.WindowFromPoint(p)) != pid:
            return 0
        rgb = g.GetPixel(dc, p.x, p.y)
        if rgb == 0xFFFFFFFF:
            return 0
        result.append((rgb & 255) - (rgb >> 16))
    a, b = result
    return 1 if a > 115 and b < -115 else -1 if a < -115 and b > 115 else 0


def measure(exe, path, seq):
    dc = u.GetDC(None)
    start = clock()
    proc = subprocess.Popen([str(exe), str(path)])
    first = swapped = appeared = None
    hwnd = None
    try:
        while clock() - start < 4 and proc.poll() is None:
            if not hwnd or not u.IsWindowVisible(hwnd) or owner(hwnd) != proc.pid:
                hwnd = window(proc.pid)
            if hwnd and appeared is None:
                appeared = round((clock() - start) * 1000, 3)
            state = marker(dc, hwnd, proc.pid) if hwnd else 0
            elapsed = (clock() - start) * 1000
            if first is None and state == 1:
                first = round(elapsed, 3)
                if not seq:
                    break
            if first and state == -1:
                swapped = round(elapsed - first, 3)
                break
            time.sleep(0.002)
    finally:
        u.ReleaseDC(None, dc)
        hwnd = window(proc.pid) if proc.poll() is None else None
        if hwnd and owner(hwnd) == proc.pid:
            u.PostMessageW(hwnd, 0x10, 0, 0)
        proc.wait(timeout=6)
    time.sleep(0.30)
    return first, swapped, appeared


def main():
    p = argparse.ArgumentParser(description="Close both players first. Keep both player windows unobstructed.")
    p.add_argument("root", type=Path)
    p.add_argument("--make", action="store_true")
    p.add_argument("--pv", type=Path)
    p.add_argument("--pot", type=Path)
    p.add_argument("--csv", type=Path)
    p.add_argument("--rounds", type=int, default=8)
    p.add_argument("--sequences", type=int, default=2)
    args = p.parse_args()
    if args.make:
        make(args.root)
        return
    if not args.pv or not args.pot or not args.csv:
        p.error("supply --pv, --pot and --csv")
    players = [("PvPlayer", args.pv.resolve(strict=True)), ("PotPlayer", args.pot.resolve(strict=True))]
    with args.csv.open("x", encoding="utf-8", newline="") as out:
        rows = csv.writer(out)
        rows.writerow(["fixture", "round", "order", "player", "first_ms", "swap_after_first_ms", "window_ms"])
        for j, clip in enumerate(["hd.mp4", "uhd.mov", "png/frame0001.png", "exr/frame0001.exr"]):
            seq = j >= 2
            n = args.sequences if seq else args.rounds
            for i in range(0 if not seq else 1, n + 1):
                for order, (name, exe) in enumerate(players[::(-1)**(i+j)], 1):
                    row = [clip, i, order, name, *measure(exe, (args.root / clip).resolve(strict=True), seq)]
                    rows.writerow(row)
                    out.flush()
                    print(*row, flush=True)


if __name__ == "__main__":
    main()
