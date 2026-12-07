#!/bin/sh
# Rebuilds the PDF gold set from the sources in src/ with real producers:
# Google Chrome (Skia/PDF, TrueType fonts as CID Identity-H) and macOS Quartz
# (cupsfilter, CFF CID fonts without ToUnicode). Run on macOS; the PDFs are committed,
# so tests never need these tools. gold.json holds the expected text by hand.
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
  cupsfilter -m application/pdf "$src" > "quartz-$name.pdf" 2>/dev/null
done
ls -l *.pdf
