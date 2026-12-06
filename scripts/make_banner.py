#!/usr/bin/env python3
"""Render the 8-bit README banner (docs/assets/banner.gif).

Story of one loop: under a moving aurora and a scrolling starfield, text,
image, audio and video files fire comet bits into a rainbow-ringed engine.
The engine grows a knowledge graph node by node, each birth a firework,
and the finished graph lets off a rainbow shockwave before it resets.
Every motion is periodic in FRAMES, so the loop has no visible seam.
Deterministic: the same Pillow version always writes the same bytes.

Usage: python3 scripts/make_banner.py [--out docs/assets/banner.gif]
"""
import argparse
import colorsys
import math
import os
import sys

from PIL import Image

W, H, SCALE = 240, 80, 4
FRAMES, FRAME_MS = 120, 50
TAU = 2 * math.pi

BASE = [
    (11, 13, 23),     # BG
    (22, 27, 46),     # GRID
    (42, 51, 82),     # DIM
    (244, 244, 248),  # WHITE
    (139, 147, 176),  # GRAY
    (62, 230, 214),   # CYAN
    (59, 130, 246),   # BLUE
    (139, 92, 246),   # PURPLE
    (244, 114, 182),  # PINK
    (251, 191, 36),   # YELLOW
    (251, 146, 60),   # ORANGE
    (52, 211, 153),   # GREEN
    (248, 113, 113),  # RED
    (76, 42, 133),    # DPURPLE
    (17, 112, 107),   # DCYAN
    (0, 0, 0),        # BLACK
    (14, 14, 34),     # SKY1 (top band)
    (13, 14, 29),     # SKY2
    (12, 13, 26),     # SKY3
]
(BG, GRID, DIM, WHITE, GRAY, CYAN, BLUE, PURPLE, PINK, YELLOW, ORANGE, GREEN, RED,
 DPURPLE, DCYAN, BLACK, SKY1, SKY2, SKY3) = range(len(BASE))

# 12-step saturated rainbow for the title, rings, edges and fireworks.
RB_N = 12
RAINBOW_RGB = [tuple(round(v * 255) for v in colorsys.hsv_to_rgb(i / RB_N, 0.72, 1.0)) for i in range(RB_N)]
# Aurora: 3 hues (green, teal, violet) x 3 intensities (faint, mid, core).
AURORA_RGB = [
    (14, 52, 44), (22, 92, 70), (40, 150, 110),
    (12, 46, 66), (18, 82, 110), (34, 140, 170),
    (34, 24, 72), (62, 40, 120), (110, 70, 190),
]
PALETTE = BASE + RAINBOW_RGB + AURORA_RGB
RB0 = len(BASE)
AU0 = RB0 + RB_N
N_COLORS = len(PALETTE)
# Every color has a scanline twin (72% brightness) at index + N_COLORS.
FULL_PALETTE = PALETTE + [tuple(int(c * 0.72) for c in rgb) for rgb in PALETTE]
SCANLINE = bytes(i + N_COLORS if i < N_COLORS else i for i in range(256))


def rb(i):
    return RB0 + i % RB_N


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

    def get(self, x, y):
        return self.px[y * W + x] if 0 <= x < W and 0 <= y < H else BG

    def rect(self, x, y, w, h, c):
        x, y = int(x), int(y)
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
        for k in range(int(n) + 1):
            if dash and (k + offset) % dash >= dash // 2:
                continue
            col = c(k, n) if callable(c) else c
            self.set(round(x0 + (x1 - x0) * k / n), round(y0 + (y1 - y0) * k / n), col)

    def ring(self, cx, cy, r, c, step=15):
        for a in range(0, 360, step):
            col = c(a) if callable(c) else c
            self.set(cx + math.cos(math.radians(a)) * r, cy + math.sin(math.radians(a)) * r, col)

    def glyph(self, ch, x, y, c, scale=1):
        for gy, row in enumerate(FONT[ch]):
            for gx, bit in enumerate(row):
                if bit == "1":
                    self.rect(x + gx * scale, y + gy * scale, scale, scale, c)

    def sparkle(self, x, y, size, c):
        """Four-point pixel star; size 0 is a dot, 1 a plus, 2 a long cross."""
        self.set(x, y, WHITE if size else c)
        for d in range(1, size + 1):
            col = c if d == size else WHITE
            for dx, dy in ((d, 0), (-d, 0), (0, d), (0, -d)):
                self.set(x + dx, y + dy, col)

    def image(self):
        rows = []
        for y in range(H):
            row = bytes(b for b in self.px[y * W:(y + 1) * W] for _ in range(SCALE))
            rows.extend([row] * (SCALE - 1))
            rows.append(row.translate(SCANLINE))  # CRT scanline
        img = Image.frombytes("P", (W * SCALE, H * SCALE), b"".join(rows))
        img.putpalette([v for rgb in FULL_PALETTE for v in rgb])
        return img


def hash01(*vals):
    h = 2166136261
    for v in vals:
        h = ((h ^ (v & 0xFFFFFFFF)) * 16777619) & 0xFFFFFFFF
    return h / 0xFFFFFFFF


def wave(f, cycles=1, phase=0.0):
    """Sine that completes an integer number of cycles per loop."""
    return math.sin(TAU * (cycles * f / FRAMES + phase))


# ---------- layout ----------

ICONS = [(10, 27, "doc", CYAN), (32, 27, "img", GREEN), (10, 49, "wav", PINK), (32, 49, "vid", RED)]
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
BUILD_START, NODE_STEP = 10, 9
DONE = BUILD_START + (len(NODES) - 1) * NODE_STEP  # graph complete
CELEBRATE = DONE + 4                                # shockwave starts
COLLAPSE = 108                                      # nodes start fading
BURST_LEN = 12
TITLE = "ONTOLOGY ANYTHING"


# ---------- scene pieces ----------

def draw_sky(cv, f):
    for y in range(H):
        band = SKY1 if y < 8 else SKY2 if y < 16 else SKY3 if y < 24 else BG
        cv.rect(0, y, W, 1, band)
    for y in range(26, 72, 6):  # faint floor grid, drifting slowly
        for x in range((f // 2) % 6, W, 6):
            cv.set(W - 1 - x, y, GRID)


def draw_aurora(cv, f):
    for x in range(W):
        cy = 13 + 4.0 * math.sin(TAU * (x / 80 + f / FRAMES)) + 2.0 * math.sin(TAU * (x / 37 - 2 * f / FRAMES))
        thick = 3.5 + 2.5 * math.sin(TAU * (x / 53 + 3 * f / FRAMES))
        hue = ((x + 2 * f) % W) * 3 // W  # 0 green, 1 teal, 2 violet; drifts with time
        for y in range(int(cy - thick), int(cy + thick) + 1):
            d = abs(y - cy) / max(thick, 0.1)
            level = 2 if d < 0.3 else 1 if d < 0.65 else 0
            cv.set(x, y, AU0 + hue * 3 + level)


def draw_stars(cv, f):
    # far layer: 1 px/frame, pattern repeats every 120 px; near layer: 2 px/frame over 240 px
    for layer, (count, period, speed) in enumerate(((22, 120, 1), (14, 240, 2))):
        for s in range(count):
            x0 = int(hash01(layer, s, 1) * period)
            y = int(hash01(layer, s, 2) * (H - 10)) + 1
            tw = (f + int(hash01(layer, s, 3) * FRAMES)) % 30
            for rep in range(0, W, period):
                x = (x0 - f * speed) % period + rep
                if cv.get(x, y) not in (BG, SKY1, SKY2, SKY3, GRID):
                    continue
                if layer == 1 and tw < 3:
                    cv.sparkle(x, y, 1, rb(s))
                else:
                    cv.set(x, y, WHITE if layer == 1 else GRAY if tw < 15 else DIM)


def draw_shooting_stars(cv, f):
    tail = [WHITE, YELLOW, ORANGE, PINK, PURPLE, DPURPLE, DIM]
    for start, x0, y0 in ((18, 150, 0), (78, 236, 2), (100, 70, 0)):
        t = f - start
        if not 0 <= t < 16:
            continue
        hx, hy = x0 - t * 5, y0 + t * 2
        for k, c in enumerate(tail):
            cv.set(hx + k * 2.5, hy - k, c)
            cv.set(hx + k * 2.5 + 1, hy - k, c)
        cv.sparkle(hx, hy, 1, YELLOW)


def draw_title(cv, f):
    scale = 2
    x0 = (W - (len(TITLE) * 6 - 1) * scale) // 2
    sweep = (f * 3) % 90 - 20  # white shine passes over the letters
    for i, ch in enumerate(TITLE):
        if ch == " ":
            continue
        x = x0 + i * 6 * scale
        dy = round(1.6 * wave(f, 2, -i / 11))
        y = 4 + dy
        cv.glyph(ch, x + 2, y + 2, BLACK, scale)
        cv.glyph(ch, x + 1, y + 1, DPURPLE, scale)
        d = i * 6 - sweep
        col = WHITE if 0 <= d < 8 else rb(i + f // 2) if i < 8 else rb(i + 6 + f // 2)
        cv.glyph(ch, x, y, col, scale)
    # sparkles around the title
    for s in range(9):
        cycle = (f + s * 13) % 20
        if cycle >= 8:
            continue
        sx = x0 - 6 + int(hash01(s, 7) * ((len(TITLE) * 6) * scale + 12))
        sy = 2 + int(hash01(s, 8) * 17)
        size = (0, 1, 2, 2, 1, 1, 0, 0)[cycle]
        cv.sparkle(sx, sy, size, rb(s * 5))


def draw_icon(cv, x, y, kind, color, f, phase):
    y -= round(1.2 * (wave(f, 4, phase / 4) + 1) / 2)
    pulse = (f * 2 + phase * 15) % 30 < 8  # halo flashes when a bit leaves
    cv.frame(x - 2, y - 2, 20, 18 if kind != "doc" else 20, color if pulse else DIM)
    cv.rect(x + 1, y + 1, 16, 17 if kind == "doc" else 14, BLACK)  # shadow
    if kind == "doc":
        cv.rect(x, y, 13, 16, WHITE)
        cv.rect(x + 10, y, 3, 3, BG)
        cv.rect(x + 10, y + 3, 3, 1, GRAY)
        cv.rect(x + 9, y, 1, 4, GRAY)
        typed = (f // 3) % 12
        for r, ln in enumerate((8, 7, 8, 5)):
            ln = min(ln, max(0, typed - r * 2)) if typed < 9 else ln
            cv.rect(x + 2, y + 5 + r * 2, ln, 1, rb(r * 3 + f // 4) if r == 0 else GRAY)
    elif kind == "img":
        cv.rect(x, y, 16, 14, WHITE)
        cv.rect(x + 1, y + 1, 14, 12, DCYAN)
        sun = rb(1 + (f // 6) % 2)
        cv.rect(x + 10, y + 3, 3, 3, sun)
        cv.sparkle(x + 11, y + 4, 1 if (f // 6) % 2 else 0, sun)
        for i in range(7):
            cv.rect(x + 2 + i, y + 12 - i, 1, i + 1, GREEN)
            cv.rect(x + 14 - i, y + 12 - i // 2, 1, i // 2 + 1, GREEN)
    elif kind == "wav":
        cv.rect(x, y, 16, 14, DPURPLE)
        cv.frame(x, y, 16, 14, PURPLE)
        for i in range(6):
            h = 2 + int(8 * hash01(i, (f // 2) % 12))
            cv.rect(x + 2 + i * 2, y + 7 - h // 2, 1, h, rb(10 + i // 2))
    else:  # vid
        cv.rect(x, y, 16, 14, BLACK)
        cv.frame(x, y, 16, 14, RED)
        for i in range(0, 16, 3):  # film holes roll
            cv.set(x + (i + f // 2) % 16, y + 1, GRAY)
            cv.set(x + (i + f // 2) % 16, y + 12, GRAY)
        for i in range(5):  # play triangle
            cv.rect(x + 6 + i, y + 3 + i, 1, 9 - 2 * i, WHITE)
        if (f // 4) % 2:
            cv.set(x + 13, y + 3, RED)


def draw_streams(cv, f):
    for n, (ix, iy, _, color) in enumerate(ICONS):
        sx, sy = ix + 18, iy + 7
        ex = ENGINE[0] - 4
        cv.line(sx + 2, sy, ex, EY, DIM, dash=4, offset=-f)
        for k in range(4):  # comet bits with rainbow tails
            t = ((f * 3 + n * 15 + k * 30) % 120) / 120
            for j, c in enumerate((WHITE, color, rb(n * 3 + k + f // 3), DIM)):
                tj = t - j * 0.035
                if tj < 0:
                    continue
                bx = sx + (ex - sx) * tj
                by = sy + (EY - sy) * tj
                cv.rect(bx, by, 2 if j < 2 else 1, 2 if j < 2 else 1, c)


def draw_engine(cv, f):
    x, y, w, h = ENGINE
    # expanding shockwave rings every 20 frames
    for k in range(2):
        age = (f + k * 10) % 20
        r = 14 + age
        col = (CYAN, CYAN, BLUE, BLUE, PURPLE, DPURPLE)[min(age // 3, 5)]
        if age < 16:
            cv.ring(EX, EY, r, col, step=10 if age < 8 else 20)
    # rotating rainbow border
    per = []
    for i in range(w + 8):
        per.append((x - 4 + i, y - 4))
    for j in range(h + 8):
        per.append((x + w + 3, y - 4 + j))
    for i in range(w + 8):
        per.append((x + w + 3 - i, y + h + 3))
    for j in range(h + 8):
        per.append((x - 4, y + h + 3 - j))
    for p, (px, py) in enumerate(per):
        if p % 2 == 0:
            cv.set(px, py, rb(p // 3 - f))
    glow = (DPURPLE, PURPLE, PINK, PURPLE)[(f // 3) % 4]
    cv.frame(x - 2, y - 2, w + 4, h + 4, glow)
    cv.rect(x, y, w, h, BLACK)
    cv.frame(x, y, w, h, CYAN)
    cv.frame(x + 1, y + 1, w - 2, h - 2, DCYAN)
    # rotating 3x3 core
    order = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)]
    head = (f // 2) % 8
    for i, (cx, cy) in enumerate(order):
        d = (head - i) % 8
        c = WHITE if d == 0 else rb(f // 2 + 2) if d == 1 else rb(f // 2 + 4) if d == 2 else DIM
        cv.rect(x + 5 + cx * 4, y + 5 + cy * 4, 3, 3, c)
    cv.rect(x + 9, y + 9, 3, 3, YELLOW if (f // 4) % 2 else ORANGE)
    for cx, cy in ((x, y), (x + w - 1, y), (x, y + h - 1), (x + w - 1, y + h - 1)):
        cv.set(cx, cy, WHITE)
    # three electrons on a tilted orbit
    for k in range(3):
        a = TAU * (3 * f / FRAMES + k / 3)
        ox, oy = EX + 19 * math.cos(a), EY + 8 * math.sin(a) - 4 * math.cos(a)
        cv.rect(ox, oy, 2, 2, (CYAN, PINK, YELLOW)[k])
        a2 = a - 0.25
        cv.set(EX + 19 * math.cos(a2), EY + 8 * math.sin(a2) - 4 * math.cos(a2), DIM)


def node_alive(i, f):
    born = BUILD_START + i * NODE_STEP
    die = COLLAPSE + (len(NODES) - 1 - i) * 2
    return born <= f < die


def draw_burst(cv, nx, ny, age, seed, color):
    """Firework: 12 sparks fly out, slow down, fall and fade."""
    if not 0 <= age < BURST_LEN:
        return
    for k in range(12):
        a = TAU * k / 12 + seed
        sp = 1.4 + 0.8 * hash01(seed * 100 + k)
        dist = sp * age * (1 - age / (2.4 * BURST_LEN))
        px = nx + math.cos(a) * dist
        py = ny + math.sin(a) * dist + 0.04 * age * age
        c = WHITE if age < 3 else rb(k + seed * 3) if age < 7 else color if age < 10 else DIM
        cv.set(px, py, c)
        if age < 6:
            cv.set(px - math.cos(a), py - math.sin(a), color)


def draw_graph(cv, f):
    out_x = ENGINE[0] + ENGINE[2] + 5
    cv.line(out_x, EY, 150, EY, DIM, dash=4, offset=-f)
    for i, (nx, ny, c) in enumerate(NODES):
        born = BUILD_START + i * NODE_STEP
        travel = born - NODE_STEP
        if travel <= f < born:  # comet bit flies from the engine to the new node
            t = (f - travel) / NODE_STEP
            for j, tc in enumerate((WHITE, c, DIM)):
                tj = max(0, t - j * 0.08)
                cv.rect(out_x + (nx - out_x) * tj, EY + (ny - EY) * tj, 2, 2, tc)
    complete = DONE <= f < COLLAPSE
    for e, (a, b) in enumerate(EDGES):
        if not (node_alive(a, f) and node_alive(b, f)):
            continue
        ax, ay, _ = NODES[a]
        bx, by, _ = NODES[b]
        if complete:
            cv.line(ax, ay, bx, by, lambda k, n, e=e: rb(e + (k - f) // 3))
        else:
            cv.line(ax, ay, bx, by, GRAY)
        if f >= DONE - NODE_STEP:  # data pulse along each edge
            t = ((f + a * 3 + b * 5) % 15) / 15
            cv.rect(ax + (bx - ax) * t - 0.5, ay + (by - ay) * t - 0.5, 2, 2, WHITE)
    for i, (nx, ny, c) in enumerate(NODES):
        born = BUILD_START + i * NODE_STEP
        die = COLLAPSE + (len(NODES) - 1 - i) * 2
        draw_burst(cv, nx, ny, f - born, i + 1, c)
        draw_burst(cv, nx, ny, f - die, i + 7, DIM)
        if not node_alive(i, f):
            continue
        age = f - born
        r = 4 if i == 0 else 3
        if age < 2:  # pop-in flash
            cv.rect(nx - r - 1, ny - r - 1, 2 * r + 3, 2 * r + 3, WHITE)
            continue
        if complete or (f // 4 + i) % 3 == 0:  # breathing halo
            cv.ring(nx, ny, r + 2 + (f // 4 + i) % 2, c, step=30)
        for dy in range(-r, r + 1):
            for dx in range(-r, r + 1):
                if dx * dx + dy * dy <= r * r + 1:
                    cv.set(nx + dx, ny + dy, c)
        cv.set(nx - 1, ny - 1, WHITE)
        cv.set(nx - 2, ny - 1, WHITE)
    # graph-complete celebration: rainbow shockwave + sparkle shower
    age = f - CELEBRATE
    if 0 <= age < 22:
        cx, cy, _ = NODES[0]
        for k, r in enumerate((age * 4, age * 4 - 7)):
            if 0 < r < 90:
                cv.ring(cx, cy, r, lambda a, k=k: rb(a // 30 + k * 6 + age), step=6 if r > 30 else 12)
        for s in range(14):
            sx = 140 + int(hash01(s, 40) * 98)
            sy = 22 + int(hash01(s, 41) * 50)
            if (age + s) % 5 < 3:
                cv.sparkle(sx, sy, (age + s) % 5 % 3, rb(s * 2 + age))


TAG_LEFT, TAG_RIGHT = "ANY DATA", "ONTOLOGY"
TAG_Y = 72
TAG_W = len(TAG_LEFT) * 6 + 4 + 3 * 6 + 4 + len(TAG_RIGHT) * 6 - 1  # glyphs only, no cursor
TAG_X = (W - TAG_W) // 2  # centered under the engine
TAG_GAP = 7               # space between the phrase and its side rails


def draw_rail(cv, f, x_near, x_far, side):
    """Rainbow data rail beside the tagline; bits flow toward the phrase.
    side=-1 is the left rail (flows right), side=1 the mirrored right rail."""
    y = TAG_Y + 3
    n = abs(x_far - x_near)
    for d in range(n + 1):
        x = x_near + side * d
        phase = (d + f) % 6  # moving dashes: 1 px/frame, period 6 divides FRAMES
        if phase < 3:
            cv.set(x, y, rb(d // 4 - f // 2) if phase < 2 else DIM)
        elif d % 2 == 0:
            cv.set(x, y, GRID)
    # end caps: a small diamond far out, a chevron pointing at the phrase
    fx = x_far
    glow = (f // 5 + (side > 0)) % 2
    for dx, dy in ((0, -2), (-1, -1), (1, -1), (-2, 0), (2, 0), (-1, 1), (1, 1), (0, 2)):
        cv.set(fx + dx, y + dy, rb(f // 3 + (6 if side > 0 else 0)))
    cv.set(fx, y, WHITE if glow else YELLOW)
    for k in range(3):
        cv.set(x_near - side * k, y - 2 + k, WHITE if k == 2 else GRAY)
        cv.set(x_near - side * k, y + 2 - k, WHITE if k == 2 else GRAY)
    # a twinkle hops along the rail
    tx = x_near + side * (((f * 2) % (n * 2)) // 2 if n else 0)
    if (f // 2) % 4 == 0:
        cv.sparkle(tx, y, 1, rb(f // 4 + (3 if side > 0 else 9)))


def draw_tagline(cv, f):
    y = TAG_Y
    x0 = TAG_X
    for i, ch in enumerate(TAG_LEFT):
        cv.glyph(ch, x0 + i * 6, y, GRAY)
    arrow_x = x0 + len(TAG_LEFT) * 6 + 4
    for k in range(3):
        on = (f // 3 - k) % 3
        cv.glyph(">", arrow_x + k * 6, y, (rb(6 + k * 2 + f // 2), DIM, GRID)[on])
    rx = arrow_x + 3 * 6 + 4
    for i, ch in enumerate(TAG_RIGHT):
        cv.glyph(ch, rx + i * 6 + 1, y + 1, DPURPLE)
        cv.glyph(ch, rx + i * 6, y, rb(i - f // 2))
    if (f // 6) % 2 == 0:  # blinking cursor
        cv.rect(rx + len(TAG_RIGHT) * 6, y, 4, 7, WHITE)
    # symmetric rails fill the bottom corners so the phrase sits in a balanced frame
    draw_rail(cv, f, x0 - TAG_GAP, 8, -1)
    draw_rail(cv, f, x0 + TAG_W + TAG_GAP, W - 9, 1)


def render(f):
    cv = Canvas()
    draw_sky(cv, f)
    draw_aurora(cv, f)
    draw_stars(cv, f)
    draw_shooting_stars(cv, f)
    draw_title(cv, f)
    draw_streams(cv, f)
    for n, (ix, iy, kind, color) in enumerate(ICONS):
        draw_icon(cv, ix, iy, kind, color, f, n)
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
        loop=0, optimize=True, disposal=1,  # optimize trims the palette to used colors
    )
    print(f"[make_banner] wrote {args.out}: {W * SCALE}x{H * SCALE}, {FRAMES} frames, "
          f"{N_COLORS} colors (+scanline twins), {os.path.getsize(args.out)} bytes", file=sys.stderr)


if __name__ == "__main__":
    main()
