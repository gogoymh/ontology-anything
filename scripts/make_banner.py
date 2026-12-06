#!/usr/bin/env python3
"""Render the 8-bit README banner (docs/assets/banner.gif).

Story of one loop: text, image, audio and video files shoot pixel bits into
the engine, and the engine grows a knowledge graph node by node.
Deterministic: the same Pillow version always writes the same bytes.

Usage: python3 scripts/make_banner.py [--out docs/assets/banner.gif]
"""
import argparse
import math
import os
import sys

from PIL import Image

W, H, SCALE = 240, 80, 4
FRAMES, FRAME_MS = 72, 80

PALETTE = [
    (11, 13, 23),     # 0 background
    (22, 27, 46),     # 1 grid
    (42, 51, 82),     # 2 dim
    (244, 244, 248),  # 3 white
    (139, 147, 176),  # 4 gray
    (62, 230, 214),   # 5 cyan
    (59, 130, 246),   # 6 blue
    (139, 92, 246),   # 7 purple
    (244, 114, 182),  # 8 pink
    (251, 191, 36),   # 9 yellow
    (251, 146, 60),   # 10 orange
    (52, 211, 153),   # 11 green
    (248, 113, 113),  # 12 red
    (76, 42, 133),    # 13 deep purple
    (17, 112, 107),   # 14 deep cyan
    (0, 0, 0),        # 15 black
]
BG, GRID, DIM, WHITE, GRAY, CYAN, BLUE, PURPLE, PINK, YELLOW, ORANGE, GREEN, RED, DPURPLE, DCYAN, BLACK = range(16)

FONT = {
    "A": ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
    "D": ["11110", "10001", "10001", "10001", "10001", "10001", "11110"],
    "G": ["01110", "10001", "10000", "10111", "10001", "10001", "01111"],
    "H": ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
    "I": ["11111", "00100", "00100", "00100", "00100", "00100", "11111"],
    "L": ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
    "N": ["10001", "11001", "10101", "10011", "10001", "10001", "10001"],
    "O": ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
    "T": ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
    "Y": ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
    ">": ["10000", "01000", "00100", "00010", "00100", "01000", "10000"],
    " ": ["00000"] * 7,
}


class Canvas:
    def __init__(self):
        self.px = bytearray([BG]) * (W * H)

    def set(self, x, y, c):
        x, y = int(x), int(y)
        if 0 <= x < W and 0 <= y < H:
            self.px[y * W + x] = c

    def rect(self, x, y, w, h, c):
        for j in range(h):
            for i in range(w):
                self.set(x + i, y + j, c)

    def frame(self, x, y, w, h, c):
        for i in range(w):
            self.set(x + i, y, c)
            self.set(x + i, y + h - 1, c)
        for j in range(h):
            self.set(x, y + j, c)
            self.set(x + w - 1, y + j, c)

    def line(self, x0, y0, x1, y1, c, dash=0, offset=0):
        n = max(abs(x1 - x0), abs(y1 - y0), 1)
        for k in range(n + 1):
            if dash and (k + offset) % dash >= dash // 2:
                continue
            self.set(round(x0 + (x1 - x0) * k / n), round(y0 + (y1 - y0) * k / n), c)

    def text(self, s, x, y, c, scale=1, colors=None):
        for idx, ch in enumerate(s):
            glyph = FONT[ch]
            col = colors(idx) if colors else c
            for gy, row in enumerate(glyph):
                for gx, bit in enumerate(row):
                    if bit == "1":
                        self.rect(x + gx * scale, y + gy * scale, scale, scale, col)
            x += 6 * scale

    def image(self):
        img = Image.frombytes("P", (W, H), bytes(self.px))
        flat = [v for rgb in PALETTE for v in rgb]
        img.putpalette(flat)
        return img.resize((W * SCALE, H * SCALE), Image.NEAREST)


def hash01(*vals):
    h = 2166136261
    for v in vals:
        h = ((h ^ (v & 0xFFFFFFFF)) * 16777619) & 0xFFFFFFFF
    return h / 0xFFFFFFFF


# ---------- scene pieces ----------

ICONS = [(10, 27, "doc"), (32, 27, "img"), (10, 49, "wav"), (32, 49, "vid")]
ENGINE = (106, 35, 22, 22)  # x, y, w, h
EX, EY = ENGINE[0] + ENGINE[2] // 2, ENGINE[1] + ENGINE[3] // 2
NODES = [  # x, y, color
    (172, 46, YELLOW),
    (156, 31, CYAN),
    (194, 29, PINK),
    (212, 47, GREEN),
    (190, 63, ORANGE),
    (156, 61, PURPLE),
    (224, 30, BLUE),
]
EDGES = [(0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (2, 3), (1, 2), (3, 4), (4, 5), (2, 6), (3, 6)]
BUILD_START, NODE_STEP, COLLAPSE = 6, 6, 64


def draw_background(cv, f):
    for y in range(24, 72, 6):
        for x in range(3, W, 6):
            cv.set(x, y, GRID)
    for s in range(26):
        x = int(hash01(s, 1) * W)
        y = int(hash01(s, 2) * 22)
        if 14 <= x <= 226 and 2 <= y <= 20:  # keep the title clean
            continue
        tw = (f + int(hash01(s, 3) * FRAMES)) % 24
        if tw < 2:
            cv.set(x, y, WHITE)
            cv.set(x - 1, y, GRAY)
            cv.set(x + 1, y, GRAY)
            cv.set(x, y - 1, GRAY)
            cv.set(x, y + 1, GRAY)
        elif tw < 14:
            cv.set(x, y, DIM)


def draw_title(cv, f):
    title = "ONTOLOGY ANYTHING"
    scale = 2
    x0 = (W - (len(title) * 6 - 1) * scale) // 2
    sweep = (f * 2) % (len(title) + 30) - 6

    def color(i):
        d = i - sweep
        if 0 <= d < 2:
            return WHITE
        if 2 <= d < 4:
            return CYAN
        return YELLOW if i >= 9 else WHITE

    cv.text(title, x0 + 1, 4 + 1, DPURPLE, scale)
    cv.text(title, x0, 4, WHITE, scale, colors=color)


def draw_icon(cv, x, y, kind, f, phase):
    bob = 1 if (f // 6 + phase) % 2 else 0
    y -= bob
    cv.rect(x + 1, y + 1, 16, 17, BLACK)  # shadow
    if kind == "doc":
        cv.rect(x, y, 13, 16, WHITE)
        cv.rect(x + 10, y, 3, 3, BG)
        cv.rect(x + 10, y + 3, 3, 1, GRAY)
        cv.rect(x + 9, y, 1, 4, GRAY)
        for r, ln in enumerate((8, 7, 8, 5)):
            cv.rect(x + 2, y + 5 + r * 2, ln, 1, BLUE if r == 0 else GRAY)
    elif kind == "img":
        cv.rect(x, y, 16, 14, WHITE)
        cv.rect(x + 1, y + 1, 14, 12, DCYAN)
        cv.rect(x + 10, y + 3, 3, 3, YELLOW)
        for i in range(7):
            cv.rect(x + 2 + i, y + 12 - i, 1, i + 1, GREEN)
            cv.rect(x + 14 - i, y + 12 - i // 2, 1, i // 2 + 1, GREEN)
    elif kind == "wav":
        cv.rect(x, y, 16, 14, DPURPLE)
        cv.frame(x, y, 16, 14, PURPLE)
        for i in range(6):
            h = 2 + int(8 * hash01(i, (f // 2) % 12))
            cv.rect(x + 2 + i * 2, y + 7 - h // 2, 1, h, PINK)
    else:  # vid
        cv.rect(x, y, 16, 14, BLACK)
        cv.frame(x, y, 16, 14, RED)
        for i in range(0, 16, 3):
            cv.set(x + i, y + 1, GRAY)
            cv.set(x + i, y + 12, GRAY)
        for i in range(5):  # play triangle
            cv.rect(x + 6 + i, y + 3 + i, 1, 9 - 2 * i, WHITE)


def draw_streams(cv, f):
    colors = [WHITE, CYAN, PINK, RED]
    for n, (ix, iy, _) in enumerate(ICONS):
        sx, sy = ix + 16, iy + 7
        cv.line(sx + 2, sy, ENGINE[0] - 2, EY, DIM, dash=4, offset=-f)
        for k in range(3):
            t = ((f * 2 + n * 9 + k * 24) % 72) / 72
            bx = sx + 2 + (ENGINE[0] - 4 - sx) * t
            by = sy + (EY - sy) * t
            c = colors[n]
            cv.rect(bx, by, 2, 2, c)
            cv.set(bx - 1, by, DIM)


def draw_engine(cv, f):
    x, y, w, h = ENGINE
    pulse = (f // 3) % 4
    glow = [DPURPLE, PURPLE, DPURPLE, DIM][pulse]
    cv.frame(x - 2, y - 2, w + 4, h + 4, glow)
    cv.rect(x, y, w, h, BLACK)
    cv.frame(x, y, w, h, CYAN)
    cv.frame(x + 1, y + 1, w - 2, h - 2, DCYAN)
    # rotating 3x3 core
    order = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)]
    head = (f // 2) % 8
    for i, (cx, cy) in enumerate(order):
        d = (head - i) % 8
        c = WHITE if d == 0 else CYAN if d == 1 else DCYAN if d == 2 else DIM
        cv.rect(x + 5 + cx * 4, y + 5 + cy * 4, 3, 3, c)
    cv.rect(x + 9, y + 9, 3, 3, YELLOW if (f // 4) % 2 else ORANGE)
    # corner rivets
    for cx, cy in ((x, y), (x + w - 1, y), (x, y + h - 1), (x + w - 1, y + h - 1)):
        cv.set(cx, cy, WHITE)


def node_alive(i, f):
    born = BUILD_START + i * NODE_STEP
    die = COLLAPSE + (len(NODES) - 1 - i)
    return born <= f < die


def draw_graph(cv, f):
    # engine -> graph output pipe
    cv.line(ENGINE[0] + ENGINE[2] + 2, EY, 150, EY, DIM, dash=4, offset=-f)
    for i, (nx, ny, c) in enumerate(NODES):
        born = BUILD_START + i * NODE_STEP
        travel = born - NODE_STEP
        if travel <= f < born:  # bit flying from engine to the new node
            t = (f - travel) / NODE_STEP
            sx = ENGINE[0] + ENGINE[2] + 2
            cv.rect(sx + (nx - sx) * t, EY + (ny - EY) * t, 2, 2, c)
    for a, b in EDGES:
        if node_alive(a, f) and node_alive(b, f):
            ax, ay, _ = NODES[a]
            bx, by, _ = NODES[b]
            cv.line(ax, ay, bx, by, GRAY)
            done = BUILD_START + (len(NODES) - 1) * NODE_STEP
            if f >= done:  # data pulse along each edge
                t = ((f - done + a * 3 + b * 5) % 12) / 12
                cv.rect(ax + (bx - ax) * t - 0.5, ay + (by - ay) * t - 0.5, 2, 2, WHITE)
    for i, (nx, ny, c) in enumerate(NODES):
        if not node_alive(i, f):
            continue
        age = f - (BUILD_START + i * NODE_STEP)
        r = 4 if i == 0 else 3
        if age < 2:  # pop-in flash
            cv.rect(nx - r - 1, ny - r - 1, 2 * r + 3, 2 * r + 3, WHITE)
            continue
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                if dx * dx + dy * dy <= r * r + 1:
                    cv.set(nx + dx, ny + dy, c)
        cv.set(nx - 1, ny - 1, WHITE)
        if age < 6:  # expanding ring
            rr = r + 2 + age // 2
            for a in range(0, 360, 30):
                cv.set(nx + math.cos(math.radians(a)) * rr, ny + math.sin(math.radians(a)) * rr, c)


def draw_tagline(cv, f):
    left, right = "ANY DATA", "ONTOLOGY"
    y = 72
    cv.text(left, 10, y, GRAY)
    arrow_x = 10 + len(left) * 6 + 4
    for k in range(3):
        on = (f // 3 - k) % 3 == 0
        cv.text(">", arrow_x + k * 6, y, CYAN if on else DIM)
    cv.text(right, arrow_x + 3 * 6 + 4, y, YELLOW)
    # blinking cursor
    if (f // 6) % 2 == 0:
        cv.rect(arrow_x + 3 * 6 + 4 + len(right) * 6, y, 4, 7, WHITE)


def render(f):
    cv = Canvas()
    draw_background(cv, f)
    draw_title(cv, f)
    draw_streams(cv, f)
    for n, (ix, iy, kind) in enumerate(ICONS):
        draw_icon(cv, ix, iy, kind, f, n)
    draw_engine(cv, f)
    draw_graph(cv, f)
    draw_tagline(cv, f)
    return cv.image()


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=os.path.join(os.path.dirname(__file__), "..", "docs", "assets", "banner.gif"))
    args = ap.parse_args()
    frames = [render(f) for f in range(FRAMES)]
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    frames[0].save(
        args.out, save_all=True, append_images=frames[1:], duration=FRAME_MS,
        loop=0, optimize=False, disposal=1,
    )
    print(f"[make_banner] wrote {args.out}: {W * SCALE}x{H * SCALE}, {FRAMES} frames, "
          f"{os.path.getsize(args.out)} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
