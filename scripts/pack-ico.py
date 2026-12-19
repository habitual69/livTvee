"""Bundle assets/icon/livtvee-<size>.png into assets/icon/livtvee.ico.

Every entry is stored as PNG, which Windows Vista and later read at all sizes. No dependencies.
Run after scripts/make-icon.ps1:  python scripts/pack-ico.py
"""
import pathlib
import struct

ICON_DIR = pathlib.Path(__file__).resolve().parent.parent / "assets" / "icon"
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]


def main() -> None:
    images = [(n, (ICON_DIR / f"livtvee-{n}.png").read_bytes()) for n in SIZES]
    header = struct.pack("<HHH", 0, 1, len(images))  # reserved, type 1 = icon, count
    offset = len(header) + 16 * len(images)
    entries, blobs = b"", b""
    for n, data in images:
        dim = 0 if n >= 256 else n  # 0 means 256 in the ICO directory
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    out = ICON_DIR / "livtvee.ico"
    out.write_bytes(header + entries + blobs)
    print(f"wrote {out} ({len(images)} sizes, {out.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
