#!/bin/sh
# Renders the desktop app's icon (native/desktop/bundle/icon.svg) to the .icns macOS reads (Bobby.icns, next to it).
# Run it after changing the SVG and commit both: releases use the committed .icns, so they don't need Chrome.
#
#   sh native/tools/icon.sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
DIR=$ROOT/native/desktop/bundle
CHROME=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
T=$(mktemp -d "${TMPDIR:-/tmp}/bobby-icon.XXXXXX")
trap 'rm -rf "$T"' EXIT

# Chrome draws the SVG at 1024 px on a transparent page; sips scales it to each size iconutil wants.
"$CHROME" --headless=new --disable-gpu --hide-scrollbars --default-background-color=00000000 --window-size=1024,1024 \
  --screenshot="$T/1024.png" "file://$DIR/icon.svg" >/dev/null 2>&1
mkdir "$T/Bobby.iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size "$T/1024.png" --out "$T/Bobby.iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$T/1024.png" --out "$T/Bobby.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$T/Bobby.iconset" -o "$DIR/Bobby.icns"
echo "icon: wrote $DIR/Bobby.icns"
