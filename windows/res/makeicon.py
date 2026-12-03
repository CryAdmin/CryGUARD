"""Рисует иконки CryGUARD для Windows: python3 makeicon.py

app.ico        — тёмный скруглённый квадрат с зелёным глазом (как у Мак-версии);
eye-on.ico     — зелёный глаз: защита включена, VPN работает;
eye-alert.ico  — красный глаз: защита включена, VPN нет (интернета нет);
eye-off.ico    — серый перечёркнутый глаз: защита выключена.

Без сторонних библиотек: каждый пиксель считается по 16 точкам внутри него
(сглаживание), кадры пишутся в .ico как PNG.
"""

import math
import struct
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent

GREEN = (0x34, 0xE6, 0x8C)
RED = (0xF0, 0x4E, 0x4E)
GRAY = (0x9A, 0xA3, 0xB2)
BG_TOP = (0x1A, 0x21, 0x33)
BG_BOTTOM = (0x05, 0x0A, 0x14)

SS = 4  # точек на сторону пикселя


def lens(x, y, a, b):
    """Миндалина глаза: пересечение двух кругов, полуширина a, полувысота b."""
    r = (a * a + b * b) / (2 * b)
    d = r - b
    return x * x + (y - d) ** 2 <= r * r and x * x + (y + d) ** 2 <= r * r


def rounded_square(x, y, half, radius):
    qx, qy = abs(x) - (half - radius), abs(y) - (half - radius)
    if qx <= 0 or qy <= 0:
        return abs(x) <= half and abs(y) <= half
    return qx * qx + qy * qy <= radius * radius


def eye_cover(x, y, slashed):
    """Что в точке (x, y) — координаты в долях от -0.5 до 0.5.

    Возвращает 'eye' (цвет глаза), 'hole' (зрачок-кольцо, прозрачное) или None.
    """
    if slashed:
        # Косая черта поверх глаза и зазор вокруг неё.
        dist = abs(x + y) / math.sqrt(2)
        along = abs(x - y) / math.sqrt(2)
        if along <= 0.42 and dist <= 0.045:
            return "eye"
        if along <= 0.46 and dist <= 0.09:
            return None
    if not lens(x, y, 0.44, 0.27):
        return None
    rr = x * x + y * y
    if rr <= 0.105 ** 2:
        return "eye"
    if rr <= 0.175 ** 2:
        return "hole"
    return "eye"


def render(px, color, slashed=False, background=False):
    rows = []
    for j in range(px):
        row = bytearray()
        for i in range(px):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sj in range(SS):
                for si in range(SS):
                    u = (i + (si + 0.5) / SS) / px - 0.5
                    v = (j + (sj + 0.5) / SS) / px - 0.5
                    rgba = (0, 0, 0, 0)
                    if background:
                        if rounded_square(u, v, 0.41, 0.09):
                            t = (v + 0.41) / 0.82
                            bg = tuple(round(BG_TOP[k] * (1 - t) + BG_BOTTOM[k] * t) for k in range(3))
                            rgba = (*bg, 255)
                            c = eye_cover(u / 0.78, v / 0.78, slashed)
                            if c == "eye":
                                rgba = (*color, 255)
                    else:
                        c = eye_cover(u, v, slashed)
                        if c == "eye":
                            rgba = (*color, 255)
                    a = rgba[3] / 255
                    acc[0] += rgba[0] * a
                    acc[1] += rgba[1] * a
                    acc[2] += rgba[2] * a
                    acc[3] += a
            n = SS * SS
            alpha = acc[3] / n
            if alpha > 0:
                row += bytes((round(acc[0] / acc[3]), round(acc[1] / acc[3]), round(acc[2] / acc[3]), round(alpha * 255)))
            else:
                row += b"\0\0\0\0"
        rows.append(bytes(row))
    return rows


def png(rows, px):
    raw = b"".join(b"\0" + r for r in rows)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", px, px, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(path, sizes, **kw):
    frames = [(s, png(render(s, **kw), s)) for s in sizes]
    head = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    entries = b""
    for s, data in frames:
        dim = 0 if s >= 256 else s
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    path.write_bytes(head + entries + b"".join(d for _, d in frames))
    print("нарисовано:", path.name)


if __name__ == "__main__":
    app_sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    eye_sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 192]
    ico(HERE / "app.ico", app_sizes, color=GREEN, background=True)
    ico(HERE / "eye-on.ico", eye_sizes, color=GREEN)
    ico(HERE / "eye-alert.ico", eye_sizes, color=RED)
    ico(HERE / "eye-off.ico", eye_sizes, color=GRAY, slashed=True)
