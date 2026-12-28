"""Draws raskladka.ico and off.ico: python crates/app/res/icon.py. Needs only Python itself."""
import math, os, struct, zlib

S = 4  # samples per pixel side
BLUE, GRAY, WHITE = (0x2F, 0x6F, 0xED), (0x74, 0x7A, 0x85), (255, 255, 255)


def seg(x, y, a, b):
    (ax, ay), (bx, by) = a, b
    t = max(0, min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2)))
    return math.hypot(x - ax - t * (bx - ax), y - ay - t * (by - ay))


def ink(x, y):
    """The letter Я in the unit square."""
    d = min(seg(x, y, (0.66, 0.24), (0.66, 0.76)), seg(x, y, (0.66, 0.24), (0.49, 0.24)),
            seg(x, y, (0.66, 0.53), (0.49, 0.53)), seg(x, y, (0.50, 0.53), (0.35, 0.76)))
    if x <= 0.49:
        d = min(d, abs(math.hypot(x - 0.49, y - 0.385) - 0.145))
    return d < 0.058


def inside(x, y, r=0.23):
    dx, dy = max(abs(x - 0.5) - 0.5 + r, 0), max(abs(y - 0.5) - 0.5 + r, 0)
    return math.hypot(dx, dy) <= r


def png(n, back):
    rows = b""
    for j in range(n):
        rows += b"\0"
        for i in range(n):
            a = w = 0
            for k in range(S * S):
                x, y = (i + (k % S + .5) / S) / n, (j + (k // S + .5) / S) / n
                if inside(x, y):
                    a += 1
                    w += ink(x, y)
            f = w / a if a else 0
            rows += bytes(round(b + (c - b) * f) for b, c in zip(back, WHITE)) + bytes([a * 255 // (S * S)])
    part = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b"")


sizes = [16, 20, 24, 32, 40, 48, 64, 256]
for name, back in [("raskladka.ico", BLUE), ("off.ico", GRAY)]:
    data = [png(n, back) for n in sizes]
    at = 6 + 16 * len(sizes)
    head = struct.pack("<HHH", 0, 1, len(sizes))
    for n, d in zip(sizes, data):
        head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), at)
        at += len(d)
    open(os.path.join(os.path.dirname(os.path.abspath(__file__)), name), "wb").write(head + b"".join(data))
