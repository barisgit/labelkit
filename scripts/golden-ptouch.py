#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.12,<3.15"
# dependencies = [
#   "pyusb==1.3.1",
#   "pillow==12.0.0",
#   "qrcode==8.2",
#   "pyyaml==6.0.3",
#   "resvg-py==0.5.0",
#   "defusedxml==0.7.1",
#   "tinycss2==1.5.1",
# ]
# ///
"""Capture PT-P700 golden sessions from the Python helper (the behavioral reference).

Usage: scripts/golden-ptouch.py HELPER_SCRIPTS_DIR OUT_DIR

Only fake-device paths run: writes, drains, and reads are intercepted, USB is never opened.
For each raster it writes NAME.png (the helper's exact pixels) and NAME.session (one step
per line: `send <hex>`, `drain`, `await_status`, `await_completion`).
"""

import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, sys.argv[1])
from brother_label.printer import Printer, parse_status  # noqa: E402
from brother_label.render import layout, save, validate  # noqa: E402
from brother_label.svg import render_svg  # noqa: E402

OUT = Path(sys.argv[2])
HEADER = b"\x80\x20\x42\x30"


def frame(kind: int) -> bytes:
    raw = bytearray(32)
    raw[:4] = HEADER
    raw[18] = kind
    return bytes(raw)


def capture(run, final: str) -> list[str]:
    steps: list[str] = []
    printer = Printer()
    printer._write = lambda data: steps.append("send " + data.hex())
    printer._drain = lambda: steps.append("drain")
    printer._read = lambda: parse_status(frame(1 if final == "await_completion" else 0))
    run(printer)
    return [*steps, final]


def emit(name: str, label) -> None:
    png = OUT / f"{name}.png"
    png.unlink(missing_ok=True)
    save(label, png)
    steps = capture(lambda printer: printer.print_label(label), "await_completion")
    (OUT / f"{name}.session").write_text("\n".join(steps) + "\n")


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    asymmetric = Image.new("1", (2, 128), 1)
    for row in (0, 1, 2, 3, 40):
        asymmetric.putpixel((0, row), 0)
    for row in (100, 127):
        asymmetric.putpixel((1, row), 0)
    emit("asymmetric-24", validate(asymmetric, 24))
    emit("xanthan-12", layout("Xanthan Gum", "", 12))
    emit("lot-qr-24", layout("LOT 42\nSN 0001", "https://example.com/42", 24))
    svg = OUT / "rects-18.svg"
    label, _ = render_svg(svg, 18, [])
    emit("rects-18", label)
    status = capture(lambda printer: printer.status(), "await_status")
    (OUT / "status.session").write_text("\n".join(status) + "\n")


if __name__ == "__main__":
    main()
