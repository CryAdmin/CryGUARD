#!/bin/bash
# Сборка приложения «Блокировка VPN.app» (нужны Command Line Tools: xcode-select --install)
set -e
cd "$(dirname "$0")"
A="Блокировка VPN.app"
T=$(mktemp -d)
swift makeicon.swift "$T/AppIcon.iconset"
iconutil -c icns "$T/AppIcon.iconset" -o AppIcon.icns
rm -rf "$A" "$T"
mkdir -p "$A/Contents/MacOS" "$A/Contents/Resources"
cp AppIcon.icns "$A/Contents/Resources/"
cp Info.plist "$A/Contents/Info.plist"
swiftc -O main.swift -o "$A/Contents/MacOS/CryKillSwitch" -framework AppKit -framework SwiftUI -framework ServiceManagement
codesign --force -s - "$A"
echo "Собрано: $A"
