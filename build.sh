#!/bin/bash
# Сборка «CryVPN Guard AI.app» — одна программа для Apple Silicon и Intel.
# Нужны Command Line Tools: xcode-select --install
set -e
cd "$(dirname "$0")"
A="CryVPN Guard AI.app"
T=$(mktemp -d)
swift makeicon.swift "$T/AppIcon.iconset"
iconutil -c icns "$T/AppIcon.iconset" -o AppIcon.icns
rm -rf "$A"
mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources"
cp AppIcon.icns "$A/Contents/Resources/"
cp Info.plist "$A/Contents/Info.plist"
# Помощник правил и служба — их раскладывает по местам установщик (pkg/scripts/postinstall).
install -m 755 cry-killswitch "$A/Contents/Resources/cry-killswitch"
install -m 644 com.cry.killswitch.plist "$A/Contents/Resources/com.cry.killswitch.plist"
for arch in arm64 x86_64; do
  swiftc -O -target "$arch-apple-macos13" main.swift -o "$T/$arch" \
    -framework AppKit -framework SwiftUI -framework ServiceManagement
done
lipo -create "$T/arm64" "$T/x86_64" -output "$A/Contents/MacOS/CryVpnGuardAI"
rm -rf "$T"
codesign --force -s - "$A"
echo "Собрано: $A"
