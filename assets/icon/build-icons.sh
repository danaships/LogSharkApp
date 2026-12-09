#!/usr/bin/env bash
# Regenerate every platform icon from the two SVG sources in this folder.
# Needs: rsvg-convert (librsvg) and Python 3 with Pillow.
# Outputs (committed, so normal builds need none of these tools):
#   png/logshark-<size>.png   Linux hicolor icons and the X11 window icon
#   logshark.ico              Windows (embedded in logshark.exe)
#   logshark.icns             macOS (LogShark.app/Contents/Resources)
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p png
for s in 16 24 32; do
  rsvg-convert -w "$s" -h "$s" logshark-icon-small.svg -o "png/logshark-$s.png"
done
for s in 48 64 128 256 512 1024; do
  rsvg-convert -w "$s" -h "$s" logshark-icon.svg -o "png/logshark-$s.png"
done
python3 - <<'PY'
from PIL import Image
sizes = [16, 24, 32, 48, 64, 128, 256]
imgs = [Image.open(f"png/logshark-{s}.png").convert("RGBA") for s in sizes]
# Pillow writes each size from the matching image in `append_images`.
imgs[-1].save("logshark.ico", sizes=[(s, s) for s in sizes], append_images=imgs[:-1])
big = Image.open("png/logshark-1024.png").convert("RGBA")
big.save("logshark.icns", append_images=[Image.open(f"png/logshark-{s}.png") for s in (16, 32, 64, 128, 256, 512)])
PY
echo "icons written"
