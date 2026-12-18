"""Generate lossless scene-linear 4K EXR fixtures for the PvPlayer render test."""
import argparse
import shutil
import struct
import subprocess
from pathlib import Path


def generate(folder, ffmpeg, frames):
    if not 1 <= frames <= 440:
        raise ValueError("Choose 1 to 440 frames")
    folder.mkdir(parents=True, exist_ok=True)
    if any(folder.glob("*.exr")):
        raise FileExistsError("Choose an empty reference directory")
    width, height = 3840, 2160
    values = (0.0, 0.003, 0.018, 0.18, 0.5, 0.75, 1.0, 2.0, 4.0, 16.0, 0.09, 0.18)
    for name, fmt, depth in [
        ("mono", "grayf32le", "float"),
        ("range", "grayf32le", "float"),
        ("half", "gbrapf32le", "half"),
        ("float", "gbrapf32le", "float"),
        ("color", "gbrapf32le", "half"),
    ]:
        dest = folder / f"{name}.1001.exr"
        with subprocess.Popen([
            ffmpeg, "-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", fmt,
            "-s", f"{width}x{height}", "-alpha_mode", "premultiplied", "-i", "-", "-frames:v", "1",
            "-c:v", "exr", "-format", depth, "-compression", "zip16",
            "-update", "1", str(dest),
        ], stdin=subprocess.PIPE) as p:
            if name == "range":
                # Extremely bright depth samples and isolated invalid scanlines.
                levels = (0.18, 1.0, 16.0, 65504., 65536., 1e12, 3e38, float("inf"),
                          0.18, 0.18, 0.18, 0.18)
                line = b"".join(struct.pack("<f", n) * (width // len(levels)) for n in levels)
                bad = line[:len(line) * 8 // 12] + b"".join(
                    struct.pack("<f", n) * (width // 12)
                    for n in (float("nan"), float("inf"), -float("inf"), -1e30)
                )
                p.stdin.write((line * 29 + bad) * (height // 30))
            for plane in range({"range": 0, "mono": 1}.get(name, 4)):
                data = values if plane != 3 else (1.0,) * 10 + (0.5, 0.0)
                if name == "color":
                    # Planar GBR + A. Rotate (0.18, 0.50, 0.75) across RGB.
                    data = tuple((0.18, 0.5, 0.75)[(i + plane + 1) % 3]
                                 if plane != 3 else 1.0 for i in range(12))
                line = b"".join(struct.pack("<f", n) * (width // len(data)) for n in data)
                p.stdin.write(line * height)
            p.stdin.close()
            if p.wait():
                raise RuntimeError(name)
        if name in ("mono", "half"):
            for i in range(1, frames):
                shutil.copyfile(dest, folder / f"{name}.{1001 + i}.exr")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    parser.add_argument("--frames", type=int, default=1, help="repeat mono and half for playback")
    args = parser.parse_args()
    generate(args.folder, args.ffmpeg, args.frames)
