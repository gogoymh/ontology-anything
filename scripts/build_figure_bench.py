#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Build datasets/figures: PDF reports whose text pages carry charts and diagrams.

Each document is a small PDF written by this script (no third-party code or assets):
pages of text in Helvetica plus pictures drawn here pixel by pixel with a built-in 5x7
bitmap font (an org chart, a bar chart, a partner map, a market-share chart). Some facts
are stated only in a picture, so they are found only when pictures on text pages are
read. A logo repeated on every page checks that repeated pictures are left out.

Gold rules: entities are every instance of a schema type the page text or a picture
names; relations are the facts stated explicitly, in the schema's direction. Facts that
only a picture states carry `evidence.frame_index` (the picture's index in the document);
the others carry character offsets into the page text. `reference_text` holds the page
text plus every picture's words, so the unsupported-fact rate can check outputs.

`fixtures.json` holds hand-written stand-in answers for a model, used by the bench on
replay while no real responses are recorded: one answer per page text (picked by a
phrase of it) and one per picture (picked by its pixel size). Two answers carry a
deliberate mistake (an unsupported relation, a misread product) so the verifier
comparison has something to catch. Scores on them check the plumbing, not a model.

Every name, company and figure here is invented.

Usage: python3 scripts/build_figure_bench.py
"""
import json
import os
import zlib

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "datasets", "figures")

# --- 5x7 bitmap font: each glyph is 7 rows of 5 bits, most significant bit on the left.
FONT = {
    "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "B": [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
    "C": [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
    "D": [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
    "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    "F": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
    "G": [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
    "H": [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "I": [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "J": [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
    "K": [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
    "L": [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    "M": [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    "N": [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
    "O": [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "P": [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
    "Q": [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
    "R": [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    "S": [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    "T": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    "U": [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "V": [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
    "W": [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
    "X": [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
    "Y": [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    "Z": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
    "0": [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    "1": [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "2": [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    "3": [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    "4": [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    "5": [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    "6": [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    "7": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    "8": [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    "9": [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
    " ": [0, 0, 0, 0, 0, 0, 0],
    "-": [0, 0, 0, 0x1F, 0, 0, 0],
    "%": [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
    ".": [0, 0, 0, 0, 0, 0x0C, 0x0C],
    ":": [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
}

WHITE, BLACK = (255, 255, 255), (20, 20, 20)
BLUE, GREEN, ORANGE, GRAY = (40, 90, 200), (40, 150, 90), (230, 130, 40), (150, 150, 150)


class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = bytearray(WHITE * (w * h))

    def rect(self, x, y, w, h, color):
        for yy in range(max(0, y), min(self.h, y + h)):
            row = yy * self.w * 3
            for xx in range(max(0, x), min(self.w, x + w)):
                self.px[row + xx * 3 : row + xx * 3 + 3] = bytes(color)

    def frame(self, x, y, w, h, color, t=3):
        self.rect(x, y, w, t, color)
        self.rect(x, y + h - t, w, t, color)
        self.rect(x, y, t, h, color)
        self.rect(x + w - t, y, t, h, color)

    def text_width(self, s, scale):
        return len(s) * 6 * scale - scale

    def text(self, x, y, s, scale=3, color=BLACK):
        for i, ch in enumerate(s.upper()):
            rows = FONT[ch]
            for r, bits in enumerate(rows):
                for c in range(5):
                    if bits & (0x10 >> c):
                        self.rect(x + (i * 6 + c) * scale, y + r * scale, scale, scale, color)

    def center_text(self, cx, y, s, scale=3, color=BLACK):
        self.text(cx - self.text_width(s, scale) // 2, y, s, scale, color)

    def box(self, cx, cy, label, scale=3):
        w = self.text_width(label, scale) + 40
        h = 7 * scale + 30
        self.rect(cx - w // 2, cy - h // 2, w, h, (235, 242, 255))
        self.frame(cx - w // 2, cy - h // 2, w, h, BLUE)
        self.center_text(cx, cy - 7 * scale // 2, label, scale)
        return h


def org_chart(parent, children, title):
    c = Canvas(900, 420)
    c.center_text(450, 20, title, 3)
    c.box(450, 110, parent)
    xs = [150 + i * (600 // max(1, len(children) - 1)) for i in range(len(children))]
    c.rect(450 - 2, 135, 4, 70, BLACK)
    c.rect(xs[0], 205, xs[-1] - xs[0] + 4, 4, BLACK)
    for x, name in zip(xs, children):
        c.rect(x, 205, 4, 90, BLACK)
        c.box(x + 2, 320, name, 2)
    return c


def bar_chart(title, bars):
    c = Canvas(900, 480)
    c.center_text(450, 20, title, 3)
    base, top = 400, 80
    peak = max(v for _, v in bars)
    slot = 760 // len(bars)
    c.rect(60, base, 800, 3, BLACK)
    for i, (label, v) in enumerate(bars):
        h = int((base - top) * v / peak)
        x = 80 + i * slot + slot // 4
        c.rect(x, base - h, slot // 2, h, [BLUE, GREEN, ORANGE][i % 3])
        c.center_text(x + slot // 4, base - h - 28, str(v), 3)
        c.center_text(x + slot // 4, base + 16, label, 2)
    return c


def partner_map(a, b, title):
    c = Canvas(900, 300)
    c.center_text(450, 20, title, 3)
    c.box(220, 160, a, 2)
    c.box(680, 160, b, 2)
    c.rect(360, 158, 180, 4, BLACK)
    c.center_text(450, 120, "PARTNER", 2)
    return c


def share_chart(title, shares):
    c = Canvas(900, 360)
    c.center_text(450, 20, title, 3)
    x = 60
    total = sum(v for _, v in shares)
    for i, (label, v) in enumerate(shares):
        w = int(780 * v / total)
        c.rect(x, 120, w, 80, [BLUE, GREEN, ORANGE][i % 3])
        c.center_text(x + w // 2, 220, label, 2)
        c.center_text(x + w // 2, 250, f"{v}%", 2)
        x += w
    return c


def logo():
    c = Canvas(160, 100)
    c.rect(0, 0, 160, 100, (25, 25, 25))
    c.center_text(80, 40, "LOGO", 3, WHITE)
    return c


# --- minimal PDF writer -----------------------------------------------------------------

def pdf_escape(s):
    return s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")


def write_pdf(path, pages, title):
    """pages: list of (lines, pictures); pictures: list of (Canvas, [x, y, w, h])."""
    objs = []

    def add(body):
        objs.append(body)
        return len(objs)

    font = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    images = {}
    page_ids = []
    pages_id = add(None)
    for lines, pictures in pages:
        ops = ["BT /F1 11 Tf 14 TL 60 740 Td"]
        for ln in lines:
            ops.append(f"({pdf_escape(ln)}) Tj T*")
        ops.append("ET")
        xobj = []
        for k, (canvas, (x, y, w, h)) in enumerate(pictures):
            key = id(canvas)
            if key not in images:
                data = zlib.compress(bytes(canvas.px), 9)
                head = (
                    f"<< /Type /XObject /Subtype /Image /Width {canvas.w} /Height {canvas.h} "
                    f"/ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {len(data)} >>"
                ).encode()
                images[key] = add(head + b"\nstream\n" + data + b"\nendstream")
            name = f"Im{k + 1}"
            xobj.append(f"/{name} {images[key]} 0 R")
            ops.append(f"q {w} 0 0 {h} {x} {y} cm /{name} Do Q")
        content = "\n".join(ops).encode("latin-1")
        cid = add(f"<< /Length {len(content)} >>".encode() + b"\nstream\n" + content + b"\nendstream")
        page_ids.append(
            add(
                (
                    f"<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 612 792] /Contents {cid} 0 R "
                    f"/Resources << /Font << /F1 {font} 0 R >> /XObject << {' '.join(xobj)} >> >> >>"
                ).encode()
            )
        )
    kids = " ".join(f"{p} 0 R" for p in page_ids)
    objs[pages_id - 1] = f"<< /Type /Pages /Kids [{kids}] /Count {len(page_ids)} >>".encode()
    info = add(f"<< /Title ({pdf_escape(title)}) >>".encode())
    catalog = add(f"<< /Type /Catalog /Pages {pages_id} 0 R >>".encode())
    out = bytearray(b"%PDF-1.5\n")
    offsets = []
    for i, body in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{i} 0 obj\n".encode() + body + b"\nendobj\n"
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    for o in offsets:
        out += f"{o:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    with open(path, "wb") as f:
        f.write(out)


# --- schema and documents ---------------------------------------------------------------

def etype(name, description):
    return {
        "name": name,
        "description": description,
        "properties": {"name": {"type": "string", "required": True}},
        "keys": ["name"],
    }


def rtype(name, source, target, description):
    return {"name": name, "source": source, "target": target, "description": description}


SCHEMA = {
    "entity_types": [
        etype("Organization", "A named company, subsidiary, group or utility"),
        etype("Person", "A named person"),
        etype("Product", "A named product a company makes or sells"),
    ],
    "relation_types": [
        rtype("SUBSIDIARY_OF", "Organization", "Organization", "The source company is owned by the target company"),
        rtype("CEO_OF", "Person", "Organization", "The person is the chief executive of the company"),
        rtype("MAKES", "Organization", "Product", "The company makes or sells the product"),
        rtype("PARTNERS_WITH", "Organization", "Organization", "The two companies have a stated partnership"),
    ],
}

LOGO = logo()
LOGO_BOX = [500, 730, 64, 40]

DOCS = [
    {
        "id": "figures_01",
        "title": "Harborline Group annual summary",
        "pages": [
            (
                [
                    "Harborline Group annual summary",
                    "Harborline Group is a logistics company based in Rotterdam.",
                    "Its chief executive, Mara Lindqvist, led the group through a record year.",
                    "Figure 1 shows the operating companies the group owns.",
                ],
                [
                    (LOGO, LOGO_BOX),
                    (
                        org_chart(
                            "HARBORLINE GROUP",
                            ["HARBORLINE FREIGHT", "HARBORLINE AIR", "KESTREL PORTS"],
                            "FIGURE 1. GROUP STRUCTURE",
                        ),
                        [60, 380, 480, 224],
                    ),
                ],
            ),
            (["Outlook", "The group expects steady volumes next year."], [(LOGO, LOGO_BOX)]),
        ],
        "entities": [
            ("Organization", "Harborline Group", None),
            ("Person", "Mara Lindqvist", None),
            ("Organization", "Harborline Freight", 0),
            ("Organization", "Harborline Air", 0),
            ("Organization", "Kestrel Ports", 0),
        ],
        "relations": [
            ("CEO_OF", "Mara Lindqvist", "Harborline Group", None),
            ("SUBSIDIARY_OF", "Harborline Freight", "Harborline Group", 0),
            ("SUBSIDIARY_OF", "Harborline Air", "Harborline Group", 0),
            ("SUBSIDIARY_OF", "Kestrel Ports", "Harborline Group", 0),
        ],
        "picture_words": [
            "Figure 1. Group structure. Harborline Group owns Harborline Freight, Harborline Air and Kestrel Ports."
        ],
    },
    {
        "id": "figures_02",
        "title": "Quillon Systems sales note",
        "pages": [
            (
                [
                    "Quillon Systems sales note",
                    "Quillon Systems designs handheld scanners for warehouses.",
                    "Units sold per product line in 2025 are charted below.",
                ],
                [
                    (LOGO, LOGO_BOX),
                    (
                        bar_chart(
                            "QUILLON SYSTEMS UNITS SOLD 2025",
                            [("AURORA X2", 420), ("NIMBUS 7", 310), ("VEGA LITE", 180)],
                        ),
                        [60, 330, 480, 256],
                    ),
                ],
            ),
            (["Notes", "Figures are unaudited."], [(LOGO, LOGO_BOX)]),
        ],
        "entities": [
            ("Organization", "Quillon Systems", None),
            ("Product", "Aurora X2", 0),
            ("Product", "Nimbus 7", 0),
            ("Product", "Vega Lite", 0),
        ],
        "relations": [
            ("MAKES", "Quillon Systems", "Aurora X2", 0),
            ("MAKES", "Quillon Systems", "Nimbus 7", 0),
            ("MAKES", "Quillon Systems", "Vega Lite", 0),
        ],
        "picture_words": [
            "Quillon Systems units sold 2025: Aurora X2 420, Nimbus 7 310, Vega Lite 180."
        ],
    },
    {
        "id": "figures_03",
        "title": "Brightwell Energy briefing",
        "pages": [
            (
                [
                    "Brightwell Energy briefing",
                    "Brightwell Energy builds solar farms in northern Spain.",
                    "Its chief executive is Tomas Okafor.",
                ],
                [(LOGO, LOGO_BOX)],
            ),
            (
                [
                    "Partnerships",
                    "The partnership map below was presented to investors in May.",
                ],
                [
                    (LOGO, LOGO_BOX),
                    (
                        partner_map("BRIGHTWELL ENERGY", "SOLENNE GRID", "PARTNERSHIP MAP"),
                        [60, 420, 480, 160],
                    ),
                ],
            ),
        ],
        "entities": [
            ("Organization", "Brightwell Energy", None),
            ("Person", "Tomas Okafor", None),
            ("Organization", "Solenne Grid", 0),
        ],
        "relations": [
            ("CEO_OF", "Tomas Okafor", "Brightwell Energy", None),
            ("PARTNERS_WITH", "Brightwell Energy", "Solenne Grid", 0),
        ],
        "picture_words": ["Partnership map: Brightwell Energy, partner, Solenne Grid."],
    },
    {
        "id": "figures_04",
        "title": "Regional dairy market review",
        "pages": [
            (
                [
                    "Regional dairy market review",
                    "Anika Rao is the chief executive of Pelican Dairy.",
                    "The chart shows market share among the three largest dairies.",
                ],
                [
                    (LOGO, LOGO_BOX),
                    (
                        share_chart(
                            "MARKET SHARE 2025",
                            [("PELICAN DAIRY", 46), ("ORBITAL FOODS", 31), ("GREENFIELD MILLS", 23)],
                        ),
                        [60, 380, 480, 192],
                    ),
                ],
            ),
            (["Method", "Shares are by volume."], [(LOGO, LOGO_BOX)]),
        ],
        "entities": [
            ("Person", "Anika Rao", None),
            ("Organization", "Pelican Dairy", None),
            ("Organization", "Orbital Foods", 0),
            ("Organization", "Greenfield Mills", 0),
        ],
        "relations": [("CEO_OF", "Anika Rao", "Pelican Dairy", None)],
        "picture_words": [
            "Market share 2025: Pelican Dairy 46%, Orbital Foods 31%, Greenfield Mills 23%."
        ],
    },
]


# Deliberate mistakes in the scripted answers: (doc id, kind, fact).
MISTAKES = {
    "figures_04": ("relation", ("CEO_OF", "Anika Rao", "Orbital Foods", "Anika Rao runs Orbital Foods.")),
    "figures_02": ("entity", ("Product", "Aurora X3", "AURORA X3")),
}


def fixture_answers(d, pictures):
    """One answer for the page text and one per picture of document `d`."""
    out = []
    first_page_lines = d["pages"][0][0]
    for src in [None] + list(range(len(pictures))):
        ents = [(ty, n) for ty, n, p in d["entities"] if p == src]
        rels = [(ty, a, b) for ty, a, b, p in d["relations"] if p == src]
        names = {n for _, n in ents}
        for _, a, b in rels:
            for n in (a, b):
                if n not in names:
                    ty = next(t for t, m, _ in d["entities"] if m == n)
                    ents.append((ty, n))
                    names.add(n)
        evidence = (lambda n: n.upper()) if src is not None else (lambda n: n)
        e_json = [
            {"id": f"e{i + 1}", "type": ty, "name": n, "properties": {}, "aliases": [], "evidence": evidence(n)}
            for i, (ty, n) in enumerate(ents)
        ]
        ids = {n: f"e{i + 1}" for i, (_, n) in enumerate(ents)}
        r_json = [
            {"source_id": ids[a], "target_id": ids[b], "type": ty, "properties": {}, "evidence": f"{evidence(a)} {evidence(b)}"}
            for ty, a, b in rels
        ]
        kind, fact = MISTAKES.get(d["id"], (None, None))
        if kind == "relation" and src is None:
            ty, a, b, ev = fact
            for n, t in ((a, "Person"), (b, "Organization")):
                if n not in ids:
                    ids[n] = f"e{len(e_json) + 1}"
                    e_json.append({"id": ids[n], "type": t, "name": n, "properties": {}, "aliases": [], "evidence": n})
            r_json.append({"source_id": ids[a], "target_id": ids[b], "type": ty, "properties": {}, "evidence": ev})
        if kind == "entity" and src == 0:
            ty, n, ev = fact
            e_json.append({"id": f"e{len(e_json) + 1}", "type": ty, "name": n, "properties": {}, "aliases": [], "evidence": ev})
        answer = {"entities": e_json, "relations": r_json}
        if src is None:
            answer["text"] = first_page_lines[1]
        else:
            c = pictures[src]
            answer["image"] = [c.w, c.h]
        out.append(answer)
    return out


def main():
    files = os.path.join(ROOT, "charts", "test", "files")
    os.makedirs(files, exist_ok=True)
    gold_docs = []
    fixtures = []
    for d in DOCS:
        pictures = [c for _, pics in d["pages"] for c, _ in pics if c is not LOGO]
        fixtures.extend(fixture_answers(d, pictures))
        fname = f"{d['id']}.pdf"
        write_pdf(os.path.join(files, fname), d["pages"], d["title"])
        page_text = "\n\n".join("\n".join(lines) for lines, _ in d["pages"])
        reference = page_text + "\n\n" + "\n".join(d["picture_words"])
        assert all(n in reference for _, n, _ in d["entities"]), d["id"]

        def loc(name, picture):
            if picture is not None:
                return {"frame_index": picture}
            i = page_text.index(name)
            return {"char_start": i, "char_end": i + len(name)}

        names = {n for _, n, _ in d["entities"]}
        for _, s, t, _ in d["relations"]:
            assert s in names and t in names, (d["id"], s, t)
        gold_docs.append(
            {
                "id": d["id"],
                "category": "charts",
                "file": f"files/{fname}",
                "content_type": "application/pdf",
                "source": "self-authored-figures",
                "reference_text": reference,
                "entities": [
                    {"type": ty, "name": n, "key": n.lower(), "aliases": [], "evidence": loc(n, p)}
                    for ty, n, p in d["entities"]
                ],
                "relations": [
                    {"type": ty, "source": s.lower(), "target": t.lower(), "evidence": loc(s, p)}
                    for ty, s, t, p in d["relations"]
                ],
            }
        )
    with open(os.path.join(ROOT, "charts", "test", "gold.json"), "w") as f:
        json.dump({"split": "test", "docs": gold_docs}, f, indent=1, sort_keys=True)
        f.write("\n")
    sizes = [tuple(a["image"]) for a in fixtures if "image" in a]
    assert len(sizes) == len(set(sizes)), "picture sizes must tell the fixture answers apart"
    with open(os.path.join(ROOT, "fixtures.json"), "w") as f:
        json.dump(fixtures, f, indent=1, sort_keys=True)
        f.write("\n")
    with open(os.path.join(ROOT, "charts", "schema.json"), "w") as f:
        json.dump(SCHEMA, f, indent=1, sort_keys=True)
        f.write("\n")
    manifest = {
        "dataset_name": "figures-charts",
        "version": "1.0.0",
        "schema": "schema.json",
        "sources": [
            {
                "id": "self-authored-figures",
                "kind": "self-authored",
                "license": "Apache-2.0",
                "commercial_use": True,
                "tool": "scripts/build_figure_bench.py",
                "notes": "PDFs, charts and diagrams drawn by the script. Names and companies are invented.",
            }
        ],
        "splits": {"test": "test/gold.json"},
    }
    with open(os.path.join(ROOT, "charts", "manifest.json"), "w") as f:
        json.dump(manifest, f, indent=1, sort_keys=True)
        f.write("\n")
    suite = {
        "name": "figure-bench",
        "version": "1.0.0",
        "about": "PDF reports whose text pages carry an org chart, a bar chart, a partner map and a market-share chart. Some facts are stated only in a picture.",
        "model": "google/gemini-3-flash-preview",
        "strategy": "",
        "split": "test",
        "cassettes": "cassettes",
        "baseline": "baseline.json",
        "fixtures": "fixtures.json",
        "domains": [{"id": "charts", "title": "Charts and diagrams in PDF reports", "manifest": "charts/manifest.json"}],
    }
    with open(os.path.join(ROOT, "manifest.json"), "w") as f:
        json.dump(suite, f, indent=1)
        f.write("\n")
    # Not scored: a table page with a chart, for the offline test (the table is read
    # without a model, the chart is skipped with a warning).
    write_pdf(
        os.path.join(ROOT, "offline_table.pdf"),
        [
            (
                ["| name | type |", "|---|---|", "| Harborline Group | Organization |", "| Mara Lindqvist | Person |"],
                [(org_chart("HARBORLINE GROUP", ["HARBORLINE AIR", "KESTREL PORTS"], "OWNERSHIP"), [60, 300, 480, 224])],
            )
        ],
        "Table and chart",
    )
    print(f"wrote {len(DOCS)} PDFs to {files}")


if __name__ == "__main__":
    main()
