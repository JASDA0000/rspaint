#!/bin/sh
# Builds RSPaint.app and its installer, RSPaint-macos.dmg, next to this script. UNIVERSAL=1 makes it run on Intel Macs too.
set -e
cd "$(dirname "$0")"
# Without this, file paths with your user name end up inside the app.
export RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$HOME=/home"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out="${CARGO_TARGET_DIR:-target}"
app=RSPaint.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
if [ -n "$UNIVERSAL" ]; then
    cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
else
    cargo build --release --locked
fi
# Remove first: overwriting the file of a running copy would crash it.
rm -f "$app/MacOS/rspaint"
if [ -n "$UNIVERSAL" ]; then
    lipo -create "$out/aarch64-apple-darwin/release/rspaint" "$out/x86_64-apple-darwin/release/rspaint" \
        -output "$app/MacOS/rspaint"
else
    cp "$out/release/rspaint" "$app/MacOS/rspaint"
fi
cp LICENSE THIRD-PARTY-LICENSES.txt "$app/Resources/"
sips -s format icns assets/icon.png --out "$app/Resources/icon.icns" >/dev/null
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>RSPaint</string>
<key>CFBundleIdentifier</key><string>${BUNDLE_ID:-local.rspaint}</string>
<key>CFBundleExecutable</key><string>rspaint</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>th</string></array>
</dict></plist>
PLIST
codesign --force --sign - RSPaint.app

# The disk image shows the app beside a link to Applications to drag it onto.
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto RSPaint.app "$stage/RSPaint.app"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -ov -volname RSPaint -srcfolder "$stage" -format UDZO RSPaint-macos.dmg
echo "RSPaint.app $version พร้อมใช้"
