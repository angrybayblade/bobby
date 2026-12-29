#!/bin/sh
# Builds Bobby.app, the desktop app with the server it starts inside it, and zips it for a release.
#
#   sh native/tools/bundle.sh               this Mac's architecture → dist/Bobby.app (quick, for trying it)
#   sh native/tools/bundle.sh --universal   Apple Silicon and Intel in one → dist/Bobby.app and
#                                           dist/Bobby-<version>-macos-universal.zip (what a release ships)
#
# The version is package.json's: the app and the server it carries are always the same release. The bundle is signed
# ad hoc (no Apple Developer ID yet), so macOS asks before opening a downloaded copy the first time; the release notes
# say how. Needs cargo, bun, and for --universal: rustup target add aarch64-apple-darwin x86_64-apple-darwin
#
#   Bobby.app/Contents/
#     Info.plist
#     MacOS/bobby-desktop     the app
#     Resources/bobby         the server (the CLI's binary), started by the app (native/desktop/src/local.rs)
#     Resources/Bobby.icns    the icon (native/tools/icon.sh)
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
UNIVERSAL=
[ "${1:-}" = --universal ] && UNIVERSAL=1
VERSION=$(sed -n 's/^  "version": *"\([^"]*\)".*/\1/p' "$ROOT/package.json")
DIST=$ROOT/dist
APP=$DIST/Bobby.app
cd "$ROOT"

echo "bundle: the server, $VERSION"
if [ -n "$UNIVERSAL" ]; then
  bun run build --target darwin-arm64,darwin-x64 >/dev/null
  lipo -create "$DIST/bobby-darwin-arm64" "$DIST/bobby-darwin-x64" -output "$DIST/bobby-macos"
else
  bun run build >/dev/null
  cp "$DIST/bobby" "$DIST/bobby-macos"
fi

echo "bundle: the app"
if [ -n "$UNIVERSAL" ]; then
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    (cd native && cargo build --release -p bobby-desktop --target "$target" --quiet)
  done
  lipo -create native/target/aarch64-apple-darwin/release/bobby-desktop native/target/x86_64-apple-darwin/release/bobby-desktop \
    -output "$DIST/bobby-desktop"
else
  (cd native && cargo build --release -p bobby-desktop --quiet)
  cp native/target/release/bobby-desktop "$DIST/bobby-desktop"
fi

echo "bundle: Bobby.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
mv "$DIST/bobby-desktop" "$APP/Contents/MacOS/bobby-desktop"
mv "$DIST/bobby-macos" "$APP/Contents/Resources/bobby"
cp native/desktop/bundle/Bobby.icns "$APP/Contents/Resources/Bobby.icns"
# CFBundleVersion takes numbers only: the version without its pre-release part. The full one is the short version.
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Bobby</string>
  <key>CFBundleDisplayName</key><string>Bobby</string>
  <key>CFBundleIdentifier</key><string>app.usebobby.desktop</string>
  <key>CFBundleExecutable</key><string>bobby-desktop</string>
  <key>CFBundleIconFile</key><string>Bobby</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>${VERSION%%-*}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>MIT License</string>
</dict>
</plist>
EOF
plutil -lint -s "$APP/Contents/Info.plist"

# Ad hoc: the code inside first, then the bundle, which seals its resources.
codesign --force --sign - "$APP/Contents/Resources/bobby"
codesign --force --sign - "$APP/Contents/MacOS/bobby-desktop"
codesign --force --sign - "$APP"
codesign --verify --strict "$APP"
lipo -archs "$APP/Contents/MacOS/bobby-desktop" | sed 's/^/bundle: app /'
lipo -archs "$APP/Contents/Resources/bobby" | sed 's/^/bundle: server /'
test "$("$APP/Contents/Resources/bobby" --version)" = "$VERSION"

if [ -n "$UNIVERSAL" ]; then
  ZIP=$DIST/Bobby-$VERSION-macos-universal.zip
  rm -f "$ZIP"
  ditto -c -k --keepParent "$APP" "$ZIP"
  echo "bundle: wrote $ZIP ($(du -h "$ZIP" | cut -f1))"
else
  echo "bundle: wrote $APP"
fi
