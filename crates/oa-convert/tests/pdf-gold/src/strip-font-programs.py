"""Empties embedded font programs (FontFile/FontFile2/FontFile3) of a classic-xref PDF.

Text extraction reads font dictionaries, CMaps and widths, never glyph outlines, and
Quartz embeds some CJK fonts whole (Hiragino Sans GB: 750 KB). The rest of the file is
kept byte for byte except for the xref table, which is rebuilt.

usage: python3 strip-font-programs.py file.pdf
"""
import re
import sys

path = sys.argv[1]
data = open(path, "rb").read()
fonts = {int(n) for n in re.findall(rb"/FontFile[23]? (\d+) 0 R", data)}
out = bytearray(data[: data.index(b"%", 0) + data[data.index(b"%"):].index(b"\n") + 1])
offsets = {}
for m in re.finditer(rb"(\d+) 0 obj(.*?)endobj\s*", data, re.S):
    num, body = int(m.group(1)), m.group(2)
    if num in fonts and b"stream" in body:
        head = body[: body.index(b"stream")]
        head = re.sub(rb"/Length \d+( 0 R)?", b"/Length 0", head)
        head = re.sub(rb"/Filter\s*/\w+", b"", head)
        body = head + b"stream\nendstream\n"
    offsets[num] = len(out)
    out += b"%d 0 obj" % num + body + b"endobj\n"
size = max(offsets) + 1
xref = len(out)
out += b"xref\n0 %d\n0000000000 65535 f \n" % size
for n in range(1, size):
    out += b"%010d 00000 n \n" % offsets[n] if n in offsets else b"0000000000 65535 f \n"
trailer = re.search(rb"trailer\s*(<<.*?>>)\s*startxref", data, re.S).group(1)
out += b"trailer\n" + trailer + b"\nstartxref\n%d\n%%%%EOF\n" % xref
open(path, "wb").write(out)
print(f"{path}: {len(data)} -> {len(out)} bytes, {len(fonts)} font programs emptied")
