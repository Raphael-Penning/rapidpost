#!/usr/bin/env python3
"""Generate the original RapidPost app icon (assets/icon.png, 1024x1024) without external deps."""
import struct, sys, zlib

N, SS = 1024, 2  # size, supersampling factor
R = 0.225 * N    # corner radius
PAD = 0.06 * N

def in_rounded(x, y):
    lo, hi = PAD, N - PAD
    if not (lo <= x <= hi and lo <= y <= hi):
        return False
    cx = min(max(x, lo + R), hi - R)
    cy = min(max(y, lo + R), hi - R)
    return (x - cx) ** 2 + (y - cy) ** 2 <= R * R

PLANE = [(330, 290), (790, 512), (330, 734), (430, 512)]  # concave "send" arrow

def in_poly(x, y, pts):
    inside = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]; xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            inside = not inside
        j = i
    return inside

def in_bar(x, y, x0, x1, yc, h=26):
    if abs(y - yc) > h: return False
    if x0 <= x <= x1: return True
    return min((x - x0) ** 2, (x - x1) ** 2) + (y - yc) ** 2 <= h * h

def in_white(x, y):
    return in_poly(x, y, PLANE) or in_bar(x, y, 170, 290, 420) or in_bar(x, y, 210, 300, 604)

def bg(x, y):
    t = (x + y) / (2 * N)
    a, b = (255, 138, 40), (226, 64, 12)
    return tuple(round(a[k] + (b[k] - a[k]) * t) for k in range(3))

rows = []
step = 1 / SS
for py in range(N):
    row = bytearray([0])
    for px in range(N):
        r = g = bl = al = 0.0
        for sy in range(SS):
            for sx in range(SS):
                x, y = px + (sx + .5) * step, py + (sy + .5) * step
                if not in_rounded(x, y):
                    continue
                c = (255, 255, 255) if in_white(x, y) else bg(x, y)
                r += c[0]; g += c[1]; bl += c[2]; al += 1
        n = SS * SS
        if al:
            row += bytes((round(r / al), round(g / al), round(bl / al), round(255 * al / n)))
        else:
            row += b"\0\0\0\0"
    rows.append(bytes(row))

def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)

png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0)) \
    + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
open(sys.argv[1] if len(sys.argv) > 1 else "assets/icon.png", "wb").write(png)
