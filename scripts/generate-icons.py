#!/usr/bin/env python3
"""Generate PNG and multi-resolution ICO icons, plus the Windows installer bitmaps, for Pharos using Python stdlib only."""

from __future__ import annotations

import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICONS_DIR = os.path.join(ROOT, "src-tauri", "icons")
WINDOWS_DIR = os.path.join(ROOT, "src-tauri", "windows")


def encode_png(width: int, height: int, rgba: bytes) -> bytes:
    """Encode raw RGBA pixels into a valid 8-bit RGBA PNG."""
    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # filter type 0 (None)
        raw.extend(rgba[y * stride : (y + 1) * stride])

    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=9)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def encode_ico(images: list[tuple[int, bytes]]) -> bytes:
    """Encode PNG-compressed frames into a valid Windows ICO container."""
    count = len(images)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    entries = bytearray()
    payloads = bytearray()
    for size, png_bytes in images:
        dim = 0 if size >= 256 else size
        entries.extend(
            struct.pack(
                "<BBBBHHII",
                dim,
                dim,
                0,
                0,
                1,
                32,
                len(png_bytes),
                offset,
            )
        )
        payloads.extend(png_bytes)
        offset += len(png_bytes)
    return header + bytes(entries) + bytes(payloads)


def encode_bmp(width: int, height: int, rgba: bytes, background: tuple[int, int, int]) -> bytes:
    """Encode RGBA pixels, flattened on `background`, into a 24-bit BMP (the format NSIS needs)."""
    row_size = (width * 3 + 3) & ~3
    pixels = bytearray()
    for y in range(height - 1, -1, -1):  # BMP rows go bottom-up
        row = bytearray()
        for x in range(width):
            idx = (y * width + x) * 4
            a = rgba[idx + 3] / 255.0
            r, g, b = (int(round(rgba[idx + c] * a + background[c] * (1.0 - a))) for c in range(3))
            row.extend((b, g, r))
        row.extend(b"\0" * (row_size - len(row)))
        pixels.extend(row)
    header = struct.pack("<2sIHHI", b"BM", 54 + len(pixels), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 2835, 2835, 0, 0)
    return header + info + bytes(pixels)


def blend_pixel(buf: bytearray, width: int, height: int, x: int, y: int, r: int, g: int, b: int, a: float) -> None:
    if x < 0 or y < 0 or x >= width or y >= height or a <= 0.0:
        return
    a = min(1.0, max(0.0, a))
    idx = (y * width + x) * 4
    sr, sg, sb, sa = buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3] / 255.0
    out_a = a + sa * (1.0 - a)
    if out_a <= 1e-6:
        return
    out_r = (r * a + sr * sa * (1.0 - a)) / out_a
    out_g = (g * a + sg * sa * (1.0 - a)) / out_a
    out_b = (b * a + sb * sa * (1.0 - a)) / out_a
    buf[idx] = int(round(out_r))
    buf[idx + 1] = int(round(out_g))
    buf[idx + 2] = int(round(out_b))
    buf[idx + 3] = int(round(out_a * 255.0))


def clamp01(val: float) -> float:
    return 0.0 if val < 0.0 else (1.0 if val > 1.0 else val)


def render_app_icon(size: int) -> bytes:
    """Render a crisp geometric lighthouse/beacon emblem in dark slate + amber/cyan."""
    return encode_png(size, size, render_app_icon_rgba(size))


def render_app_icon_rgba(size: int) -> bytes:
    """Raw RGBA pixels of the app icon."""
    buf = bytearray(size * size * 4)
    s = float(size)
    cx = s * 0.5
    cy = s * 0.5
    radius = s * 0.22
    margin = s * 0.06
    half_box = s * 0.5 - margin - radius

    for y in range(size):
        for x in range(size):
            px = x + 0.5
            py = y + 0.5
            dx = abs(px - cx) - half_box
            dy = abs(py - cy) - half_box
            sdf_box = math.hypot(max(dx, 0.0), max(dy, 0.0)) + min(max(dx, dy), 0.0) - radius
            bg_alpha = clamp01(0.5 - sdf_box)
            if bg_alpha > 0.0:
                t = py / s
                bg_r = int(15 + (24 - 15) * t)
                bg_g = int(23 + (37 - 23) * t)
                bg_b = int(42 + (62 - 42) * t)
                blend_pixel(buf, size, size, x, y, bg_r, bg_g, bg_b, bg_alpha)

            # Subtle inner border ring
            ring_alpha = clamp01(1.0 - abs(sdf_box + s * 0.018) / max(1.0, s * 0.014)) * 0.28
            if ring_alpha > 0.0:
                blend_pixel(buf, size, size, x, y, 148, 163, 184, ring_alpha)

            # Lighthouse beam cones (left & right from lantern at cy - 0.16*s)
            ly = s * 0.31
            vx = px - cx
            vy = py - ly
            if abs(vx) > s * 0.04:
                slope = abs(vy) / abs(vx)
                beam_dist = max(abs(vx) - s * 0.36, 0.0)
                if beam_dist == 0.0 and slope < 0.42:
                    fade = (1.0 - abs(vx) / (s * 0.38)) * clamp01((0.42 - slope) * 6.0)
                    blend_pixel(buf, size, size, x, y, 251, 191, 36, fade * 0.42)

            # Lighthouse tower trapezoid from y=0.36*s to y=0.80*s
            top_y = s * 0.36
            bot_y = s * 0.80
            if top_y - 1.0 <= py <= bot_y + 1.0:
                ty = clamp01((py - top_y) / (bot_y - top_y))
                half_w = s * (0.075 + 0.065 * ty)
                tower_cov = clamp01(half_w - abs(px - cx) + 0.5) * clamp01(py - top_y + 0.5) * clamp01(bot_y - py + 0.5)
                if tower_cov > 0.0:
                    # Alternating crisp bands
                    if 0.35 <= ty <= 0.60:
                        blend_pixel(buf, size, size, x, y, 56, 189, 248, tower_cov)
                    else:
                        blend_pixel(buf, size, size, x, y, 226, 232, 240, tower_cov)

            # Base plinth
            base_top = s * 0.79
            base_bot = s * 0.85
            if base_top - 1.0 <= py <= base_bot + 1.0:
                base_cov = clamp01(s * 0.20 - abs(px - cx) + 0.5) * clamp01(py - base_top + 0.5) * clamp01(base_bot - py + 0.5)
                if base_cov > 0.0:
                    blend_pixel(buf, size, size, x, y, 100, 116, 139, base_cov)

            # Glowing amber lantern head
            d_lantern = math.hypot(px - cx, py - ly)
            glow = clamp01(1.0 - d_lantern / (s * 0.14))
            if glow > 0.0:
                blend_pixel(buf, size, size, x, y, 251, 191, 36, (glow**2) * 0.55)
            core = clamp01(s * 0.07 - d_lantern + 0.5)
            if core > 0.0:
                blend_pixel(buf, size, size, x, y, 253, 224, 71, core)

    return bytes(buf)


def paste(dst: bytearray, width: int, height: int, src: bytes, size: int, left: int, top: int) -> None:
    """Alpha-blend a square RGBA image onto `dst`."""
    for y in range(size):
        for x in range(size):
            idx = (y * size + x) * 4
            a = src[idx + 3] / 255.0
            if a > 0.0:
                blend_pixel(dst, width, height, left + x, top + y, src[idx], src[idx + 1], src[idx + 2], a)


def render_installer_sidebar(width: int = 164, height: int = 314) -> bytes:
    """Welcome and finish page bitmap: dark slate gradient, a soft beam and the app icon."""
    buf = bytearray(width * height * 4)
    icon_size = 112
    left = (width - icon_size) // 2
    top = 56
    lantern_y = top + icon_size * 0.31
    for y in range(height):
        t = y / (height - 1)
        r, g, b = int(15 + 9 * t), int(23 + 14 * t), int(42 + 20 * t)
        for x in range(width):
            blend_pixel(buf, width, height, x, y, r, g, b, 1.0)
            # Wide amber halo around the lantern, fading towards the edges
            d = math.hypot(x + 0.5 - width / 2, (y + 0.5 - lantern_y) * 1.6)
            halo = clamp01(1.0 - d / (width * 0.75))
            if halo > 0.0:
                blend_pixel(buf, width, height, x, y, 251, 191, 36, (halo**2) * 0.18)
    paste(buf, width, height, render_app_icon_rgba(icon_size), icon_size, left, top)
    # Thin amber rule under the icon
    rule_y = top + icon_size + 22
    for x in range(width // 2 - 22, width // 2 + 22):
        blend_pixel(buf, width, height, x, rule_y, 251, 191, 36, 0.85)
    return encode_bmp(width, height, bytes(buf), (15, 23, 42))


def render_installer_header(width: int = 150, height: int = 57) -> bytes:
    """Header bitmap of the inner pages: the app icon on the right of the white header."""
    buf = bytearray(width * height * 4)
    icon_size = 44
    paste(buf, width, height, render_app_icon_rgba(icon_size), icon_size, width - icon_size - 8, (height - icon_size) // 2)
    return encode_bmp(width, height, bytes(buf), (255, 255, 255))


def render_tray_icon(color: tuple[int, int, int], size: int = 32) -> bytes:
    """Render a crisp 32x32 status beacon dot for Windows system tray."""
    buf = bytearray(size * size * 4)
    cx = size * 0.5
    cy = size * 0.5
    outer_r = size * 0.42
    inner_r = size * 0.29
    core_r = size * 0.12
    cr, cg, cb = color

    for y in range(size):
        for x in range(size):
            d = math.hypot(x + 0.5 - cx, y + 0.5 - cy)
            # Dark backdrop plate for contrast on both light and dark Windows taskbars
            plate_cov = clamp01(outer_r - d + 0.6)
            if plate_cov > 0.0:
                blend_pixel(buf, size, size, x, y, 15, 23, 42, plate_cov * 0.92)
            # Status ring
            ring_cov = clamp01(outer_r - size * 0.045 - d + 0.5)
            if ring_cov > 0.0:
                blend_pixel(buf, size, size, x, y, cr, cg, cb, ring_cov)
            # Dark gap + bright center core
            gap_cov = clamp01(inner_r - d + 0.5) * clamp01(d - core_r + 0.5)
            if gap_cov > 0.0:
                blend_pixel(buf, size, size, x, y, 15, 23, 42, gap_cov * 0.68)
            core_cov = clamp01(core_r - d + 0.5)
            if core_cov > 0.0:
                blend_pixel(buf, size, size, x, y, 255, 255, 255, core_cov * 0.92)

    return encode_png(size, size, bytes(buf))


def main() -> None:
    os.makedirs(ICONS_DIR, exist_ok=True)
    app_sizes = {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
    }
    for name, size in app_sizes.items():
        with open(os.path.join(ICONS_DIR, name), "wb") as f:
            f.write(render_app_icon(size))

    ico_frames = [(sz, render_app_icon(sz)) for sz in (16, 32, 48, 256)]
    with open(os.path.join(ICONS_DIR, "icon.ico"), "wb") as f:
        f.write(encode_ico(ico_frames))

    tray_variants = {
        "tray-ok.png": (34, 197, 94),
        "tray-warn.png": (245, 158, 11),
        "tray-error.png": (239, 68, 68),
        "tray-unknown.png": (148, 163, 184),
    }
    for name, color in tray_variants.items():
        with open(os.path.join(ICONS_DIR, name), "wb") as f:
            f.write(render_tray_icon(color, 32))

    os.makedirs(WINDOWS_DIR, exist_ok=True)
    with open(os.path.join(WINDOWS_DIR, "installer-sidebar.bmp"), "wb") as f:
        f.write(render_installer_sidebar())
    with open(os.path.join(WINDOWS_DIR, "installer-header.bmp"), "wb") as f:
        f.write(render_installer_header())


if __name__ == "__main__":
    main()
