#!/bin/sh
# Packages the built app as mbx.app: ./bundle.sh [debug|release]
set -e
cd "$(dirname "$0")"
app=mbx.app/Contents
mkdir -p $app/MacOS
cp "target/${1:-release}/mbx-ui" $app/MacOS/mbx-ui
cat > $app/Info.plist <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>mbx-ui</string>
<key>CFBundleIdentifier</key><string>dev.trywisp.mbx-ui</string>
<key>CFBundleName</key><string>mbx</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign --force --sign - mbx.app
