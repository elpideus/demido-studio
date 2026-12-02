#!/usr/bin/env bash
# Makes the pictures of WhatsApp's own phone screens that the linking page shows (DECISIONS G26), from
# whatsapp-android.html: the screens as WhatsApp draws them on Android today, made again with made-up people, so no
# real person's name, photo or message is in a picture. Run it again when WhatsApp's screens change, after changing
# the page to match a fresh look at the phone.
#
# Needs Chromium and Python's Pillow. Roboto (Android's own type, SIL Open Font Licence) is fetched once from
# Google's fonts repository into ~/.cache/demido/guides; it is only used to draw the pictures, never shipped.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="$HERE/../src/assets/guides"
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/demido/guides"
mkdir -p "$CACHE"
if [ ! -s "$CACHE/Roboto.ttf" ]; then
  curl -fsSL -o "$CACHE/Roboto.ttf" "https://github.com/google/fonts/raw/main/ofl/roboto/Roboto%5Bwdth,wght%5D.ttf"
fi
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/fonts"
cp "$HERE/whatsapp-android.html" "$WORK/"
cp "$OUT/example-qr.svg" "$WORK/"
cp "$CACHE/Roboto.ttf" "$WORK/fonts/"
for screen in menu devices scan number; do
  chromium --headless=new --user-data-dir="$WORK/.chrome" --no-first-run --hide-scrollbars \
    --allow-file-access-from-files --force-device-scale-factor=2 --window-size=360,780 \
    --virtual-time-budget=4000 --screenshot="$WORK/$screen.png" "file://$WORK/whatsapp-android.html#$screen" >/dev/null 2>&1
done
python3 - "$WORK" "$OUT" <<'EOF'
import sys
from PIL import Image
work, out = sys.argv[1], sys.argv[2]
names = {'menu': 'whatsapp-menu', 'devices': 'whatsapp-linked-devices', 'scan': 'whatsapp-scan', 'number': 'whatsapp-by-number'}
for screen, name in names.items():
    Image.open(f'{work}/{screen}.png').convert('RGB').save(f'{out}/{name}.webp', 'WEBP', quality=88, method=6)
    print(f'{out}/{name}.webp')
EOF
