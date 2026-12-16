#!/usr/bin/env python3
"""Generate AuroRec application icons (PNG + ICO) with no external dependencies."""

import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICONS_DIR = os.path.join(ROOT, "src-tauri", "icons")


def clamp(v, lo, hi):
    return lo if v < lo else hi if v > hi else v


def smoothstep(e0, e1, x):
    t = clamp((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def sd_round_rect(px, py, bx, by, r):
    qx = abs(px) - bx + r
    qy = abs(py) - by + r
    ax = max(qx, 0.0)
    ay = max(qy, 0.0)
    return math.hypot(ax, ay) + min(max(qx, qy), 0.0) - r


def render_icon(size):
    """Render an RGBA icon at `size` x `size` (float color 0..1 accumulators)."""
    s = float(size)
    out = bytearray(size * size * 4)
    # Supersampling factor for small sizes
    ss = 2 if size <= 64 else 1
    for y in range(size):
        for x in range(size):
            ar = ag = ab = aa = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    px = (x + (sx + 0.5) / ss) / s * 2.0 - 1.0
                    py = (y + (sy + 0.5) / ss) / s * 2.0 - 1.0
                    r, g, b, a = shade(px, py, s)
                    ar += r * a
                    ag += g * a
                    ab += b * a
                    aa += a
            n = float(ss * ss)
            alpha = aa / n
            idx = (y * size + x) * 4
            if alpha > 1e-5:
                out[idx] = int(clamp(ar / aa, 0, 1) * 255 + 0.5)
                out[idx + 1] = int(clamp(ag / aa, 0, 1) * 255 + 0.5)
                out[idx + 2] = int(clamp(ab / aa, 0, 1) * 255 + 0.5)
                out[idx + 3] = int(clamp(alpha, 0, 1) * 255 + 0.5)
    return bytes(out)


def shade(px, py, s):
    """Return (r, g, b, a) for normalized coords in [-1, 1]."""
    # Squircle-like rounded square body
    half = 0.90
    radius = 0.42
    d_body = sd_round_rect(px, py, half, half, radius)
    aa = 1.4 / s  # antialias width in normalized units
    body_cov = 1.0 - smoothstep(-aa, aa, d_body)
    if body_cov <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)

    # Diagonal gradient background (Apple blue)
    t = clamp((px + py + 2.0) / 4.0, 0.0, 1.0)
    top = (0.180, 0.580, 1.000)     # #2E94FF
    bottom = (0.000, 0.365, 0.850)  # #005DD9
    r = top[0] + (bottom[0] - top[0]) * t
    g = top[1] + (bottom[1] - top[1]) * t
    b = top[2] + (bottom[2] - top[2]) * t

    # Soft top highlight
    hl = smoothstep(0.35, -0.95, py) * 0.10
    r += hl
    g += hl
    b += hl

    # Subtle inner darkening near bottom edge for depth
    edge = smoothstep(-0.35, 0.0, d_body) * 0.08
    r -= edge
    g -= edge
    b -= edge

    # Outer ring (white translucent)
    d_center = math.hypot(px, py)
    ring_radius = 0.46
    ring_half = 0.052
    d_ring = abs(d_center - ring_radius) - ring_half
    ring_cov = 1.0 - smoothstep(-aa, aa, d_ring)
    ring_alpha = ring_cov * 0.42

    # Center record dot with soft drop shadow
    dot_radius = 0.255
    shadow_off_y = 0.045 / 1.0
    d_shadow = math.hypot(px, py - shadow_off_y) - (dot_radius + 0.035)
    shadow_alpha = (1.0 - smoothstep(-0.06, 0.09, d_shadow)) * 0.20

    # Compose: background, shadow, ring, dot
    # shadow (black overlay)
    r = r * (1.0 - shadow_alpha)
    g = g * (1.0 - shadow_alpha)
    b = b * (1.0 - shadow_alpha)

    # ring (white overlay)
    r = r * (1.0 - ring_alpha) + 1.0 * ring_alpha
    g = g * (1.0 - ring_alpha) + 1.0 * ring_alpha
    b = b * (1.0 - ring_alpha) + 1.0 * ring_alpha

    # dot (slightly warm white)
    d_dot = d_center - dot_radius
    dot_cov = 1.0 - smoothstep(-aa, aa, d_dot)
    if dot_cov > 0.0:
        dot_r, dot_g, dot_b = 1.0, 1.0, 1.0
        # subtle bottom shading inside the dot
        shade_t = smoothstep(-0.2, 0.3, py) * 0.06
        dot_r -= shade_t
        dot_g -= shade_t
        dot_b -= shade_t
        r = r * (1.0 - dot_cov) + dot_r * dot_cov
        g = g * (1.0 - dot_cov) + dot_g * dot_cov
        b = b * (1.0 - dot_cov) + dot_b * dot_cov

    return (r, g, b, body_cov)


def encode_png(width, height, rgba):
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return c + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(rgba[y * stride:(y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", ihdr)
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    png += chunk(b"IEND", b"")
    return png


def encode_ico(images):
    """images: list of (size, png_bytes)."""
    count = len(images)
    header = struct.pack("<HHH", 0, 1, count)
    entries = b""
    offset = 6 + 16 * count
    data = b""
    for size, png in images:
        w = 0 if size >= 256 else size
        h = 0 if size >= 256 else size
        entries += struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(png), offset)
        offset += len(png)
        data += png
    return header + entries + data


def main():
    os.makedirs(ICONS_DIR, exist_ok=True)
    targets = {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
        "icon.png": 512,
    }
    raster = {}
    for name, size in targets.items():
        if size not in raster:
            raster[size] = render_icon(size)
        with open(os.path.join(ICONS_DIR, name), "wb") as f:
            f.write(encode_png(size, size, raster[size]))
        print(f"wrote {name} ({size}x{size})")

    ico_sizes = [16, 24, 32, 48, 64, 128, 256]
    images = []
    for size in ico_sizes:
        if size not in raster:
            raster[size] = render_icon(size)
        images.append((size, encode_png(size, size, raster[size])))
    with open(os.path.join(ICONS_DIR, "icon.ico"), "wb") as f:
        f.write(encode_ico(images))
    print("wrote icon.ico")


if __name__ == "__main__":
    main()
