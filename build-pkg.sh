#!/bin/bash
# Установщик для людей: dist/CryVpn_Guard_AI.pkg (двойной клик → «Установить»).
# В пакете только приложение; помощник правил и служба лежат внутри него
# (Contents/Resources) и раскладываются по системным папкам в postinstall.
set -e
cd "$(dirname "$0")"
V=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' Info.plist)
./build.sh
export COPYFILE_DISABLE=1
R=$(mktemp -d)
cp -R "CryVPN Guard AI.app" "$R/app"
chmod 755 "$R/app"
xattr -cr "$R" 2>/dev/null || true
chmod 755 pkg/scripts/preinstall pkg/scripts/postinstall
# Корень пакета — сама папка приложения: так установщик не трогает права
# /Applications и не «переносит» программу туда, где лежит её старая копия.
rm -rf dist && mkdir dist
pkgbuild --root "$R/app" --identifier com.cry.guard.ai --version "$V" --ownership recommended \
  --scripts pkg/scripts --install-location "/Applications/CryVPN Guard AI.app" dist/core.pkg >/dev/null
productbuild --distribution pkg/distribution.xml --resources pkg/resources --package-path dist \
  dist/CryVpn_Guard_AI.pkg >/dev/null
rm -rf dist/core.pkg "$R"
echo "Готово: dist/CryVpn_Guard_AI.pkg ($V)"
