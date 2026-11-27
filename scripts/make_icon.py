"""Render the Borderless icon (a window whose title bar lifts away) into a
multi-size .ico without any image libraries. Usage: python3 make_icon.py out.ico"""
import struct, sys, zlib

def rounded(x, y, rx, ry, rw, rh, r):
    """Coverage (0..1) of pixel center (x, y) in a rounded rect, 2x2 supersampled."""
    hits = 0
    for sx in (0.25, 0.75):
        for sy in (0.25, 0.75):
            px, py = x + sx, y + sy
            if not (rx <= px <= rx + rw and ry <= py <= ry + rh):
                continue
            cx = min(max(px, rx + r), rx + rw - r)
            cy = min(max(py, ry + r), ry + rh - r)
            if (px - cx) ** 2 + (py - cy) ** 2 <= r * r:
                hits += 1
    return hits / 4

# Shapes in a 64x64 design space: (x, y, w, h, radius, rgba)
SHAPES = [
    (6, 4, 52, 8, 3, (0x7A, 0xA7, 0xFF, 150)),     # lifted title bar
    (6, 18, 52, 40, 6, (0x3B, 0x82, 0xF6, 255)),   # window
    (12, 24, 40, 28, 3, (0xDB, 0xEA, 0xFE, 255)),  # game area
]

def render(size):
    s = size / 64
    rows = []
    for y in range(size):
        row = bytearray([0])  # PNG filter: none
        for x in range(size):
            r = g = b = a = 0.0
            for (sx, sy, sw, sh, sr, (cr, cg, cb, ca)) in SHAPES:
                cov = rounded(x, y, sx * s, sy * s, sw * s, sh * s, max(sr * s, 0.5))
                if cov:
                    alpha = cov * ca / 255
                    r = cr * alpha + r * (1 - alpha)
                    g = cg * alpha + g * (1 - alpha)
                    b = cb * alpha + b * (1 - alpha)
                    a = alpha + a * (1 - alpha)
            if a:
                r, g, b = r / a if a < 1 else r, g / a if a < 1 else g, b / a if a < 1 else b
            row += bytes([min(255, int(r)), min(255, int(g)), min(255, int(b)), int(a * 255)])
        rows.append(bytes(row))
    raw = b"".join(rows)
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))

sizes = [16, 20, 24, 32, 40, 48, 64, 256]
images = [render(n) for n in sizes]
header = struct.pack("<HHH", 0, 1, len(sizes))
offset = 6 + 16 * len(sizes)
entries = b""
for n, img in zip(sizes, images):
    entries += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(img), offset)
    offset += len(img)
open(sys.argv[1], "wb").write(header + entries + b"".join(images))
