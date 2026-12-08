#!/usr/bin/env bash
# Build RapidPost.app. Usage: scripts/bundle-macos.sh [--universal] [out_dir]
set -euo pipefail
cd "$(dirname "$0")/.."

UNIVERSAL=0
if [[ "${1:-}" == "--universal" ]]; then UNIVERSAL=1; shift; fi
OUT="${1:-target/bundle}"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP="$OUT/RapidPost.app"

if [[ $UNIVERSAL == 1 ]]; then
  cargo build --release --locked --target aarch64-apple-darwin
  cargo build --release --locked --target x86_64-apple-darwin
  BIN=target/universal/rapidpost
  mkdir -p target/universal
  lipo -create -output "$BIN" \
    target/aarch64-apple-darwin/release/rapidpost \
    target/x86_64-apple-darwin/release/rapidpost
else
  cargo build --release --locked
  BIN=target/release/rapidpost
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/RapidPost"
cp assets/RapidPost.icns "$APP/Contents/Resources/RapidPost.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>RapidPost</string>
  <key>CFBundleDisplayName</key><string>RapidPost</string>
  <key>CFBundleIdentifier</key><string>io.github.raphael-penning.rapidpost</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleExecutable</key><string>RapidPost</string>
  <key>CFBundleIconFile</key><string>RapidPost</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
# Ad-hoc signature so Apple Silicon will launch it (not notarized).
codesign --force --deep --sign - "$APP"
echo "$APP"
