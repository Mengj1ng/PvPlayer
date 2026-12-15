"""Bake an OpenColorIO 2 display view or a color space into a .cube for F8."""
import argparse
import math
from pathlib import Path
import PyOpenColorIO as ocio


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--config", type=Path, help="OCIO config file, defaults to ACES 2.0")
    parser.add_argument("--input", default="sRGB Encoded Rec.709 (sRGB)",
                        help="Color space of values at the preview LUT input")
    parser.add_argument("--display")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--view")
    group.add_argument("--to", help="Target color space instead of display/view")
    parser.add_argument("--size", type=int, choices=[17, 33, 65], default=33)
    args = parser.parse_args()
    config = (ocio.Config.CreateFromFile(str(args.config)) if args.config else
              ocio.Config.CreateFromBuiltinConfig("cg-config-v4.0.0_aces-v2.0_ocio-v2.5"))
    if args.to:
        transform = config.getProcessor(args.input, args.to)
    else:
        display = args.display or config.getDefaultDisplay()
        view = args.view or config.getDefaultView(display)
        transform = config.getProcessor(args.input, display, view, ocio.TRANSFORM_DIR_FORWARD)
    if args.output.suffix.lower() != ".cube":
        parser.error("Expected .cube output")
    cpu = transform.getDefaultCPUProcessor()
    size = args.size
    levels = [i / (size - 1) for i in range(size)]
    # Red is fastest. Reject an invalid transform before creating a partial file.
    rows = [f"LUT_3D_SIZE {size}"]
    for b in levels:
        for g in levels:
            for r in levels:
                color = cpu.applyRGB([r, g, b])
                if not all(math.isfinite(x) for x in color):
                    raise ValueError("Non-finite LUT output")
                rows.append(" ".join(f"{x:.9g}" for x in color))
    with args.output.open("x", encoding="ascii", newline="\n") as f:
        f.write("\n".join(rows) + "\n")
    print(f"OCIO {ocio.__version__} / {size**3} samples / {args.output}")


if __name__ == "__main__":
    main()
