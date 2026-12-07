#!/usr/bin/env bash
# Renders docs/how-it-works.html into the README figure, once per theme:
#   docs/assets/how-it-works-light.png and docs/assets/how-it-works-dark.png
# Needs Google Chrome or Chromium. Headless, so it never takes window focus.
# Also records the page's SHA-256 in docs/assets/how-it-works.sha256, so
# `scripts/next_version.sh verify` can tell the PNGs match the current page.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
src="$root/docs/how-it-works.html"
out="$root/docs/assets"

chrome="${CHROME:-}"
if [[ -z "$chrome" ]]; then
  for c in "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
           "/Applications/Chromium.app/Contents/MacOS/Chromium" \
           google-chrome google-chrome-stable chromium chromium-browser; do
    if command -v "$c" >/dev/null 2>&1 || [[ -x "$c" ]]; then chrome="$c"; break; fi
  done
fi
[[ -n "$chrome" ]] || { echo "render_how_it_works: Chrome not found; set CHROME=/path/to/chrome" >&2; exit 1; }

profile="$(mktemp -d)"
trap 'rm -rf "$profile"' EXIT

for theme in light dark; do
  hash=""; [[ "$theme" == dark ]] && hash="#dark"
  "$chrome" --headless=new --disable-gpu --hide-scrollbars --no-first-run \
    --user-data-dir="$profile" --force-device-scale-factor=2 \
    --window-size=1600,1000 --virtual-time-budget=1000 \
    --screenshot="$out/how-it-works-$theme.png" "file://$src$hash" >/dev/null 2>&1
  echo "render_how_it_works: wrote docs/assets/how-it-works-$theme.png"
done
shasum -a 256 "$src" | cut -d' ' -f1 >"$out/how-it-works.sha256"
echo "render_how_it_works: wrote docs/assets/how-it-works.sha256"
