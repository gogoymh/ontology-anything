#!/bin/sh
# Rebuilds the PDF gold set from the sources in src/ with real producers:
# Google Chrome (Skia/PDF, TrueType fonts as CID Identity-H, also for writing-mode:
# vertical-rl, where it stacks upright glyphs instead of using a vertical CMap), macOS Quartz (cupsfilter
# and CGPDFContext: CFF CID fonts on Adobe-Korea1/Japan1/GB1 without ToUnicode, and
# STHeiti, whose ToUnicode maps some ideographs to radicals) and ReportLab (non-embedded
# CID fonts on the predefined Uni*-UCS2-H and vertical Uni*-UCS2-V CMaps). Run on macOS
# with a Python that has reportlab (REPORTLAB_PYTHON); the PDFs are committed, so
# tests never need these tools. gold.json holds the expected text by hand.
set -eu
cd "$(dirname "$0")"
CHROME="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
for src in src/*.html; do
  name=$(basename "$src" .html)
  "$CHROME" --headless=new --disable-gpu --no-pdf-header-footer \
    --print-to-pdf="chrome-$name.pdf" "file://$PWD/$src" 2>/dev/null
done
for src in src/*.txt; do
  name=$(basename "$src" .txt)
  case "$name" in *.*) continue ;; esac
  cupsfilter -m application/pdf "$src" > "quartz-$name.pdf" 2>/dev/null
done
# src/<name>.<PostScript font>.txt: one line of text per line, drawn with that font.
tmp=$(mktemp -d)
swiftc -O src/quartz-cid.swift -o "$tmp/quartz-cid"
for src in src/*.*.txt; do
  base=$(basename "$src" .txt)
  "$tmp/quartz-cid" "quartz-${base%%.*}.pdf" "${base#*.}" < "$src"
  # Quartz embeds some CJK fonts whole; text extraction never reads the outlines.
  python3 src/strip-font-programs.py "quartz-${base%%.*}.pdf"
done
rm -rf "$tmp"
"${REPORTLAB_PYTHON:-python3}" src/reportlab-cmaps.py .
ls -l *.pdf
