#!/bin/bash
# Установка из исходников: sudo ./install.sh   (обычным людям — CryVpn_Guard_AI.pkg из Releases)
# Собирает тот же установщик и ставит его. Защиту не включает — нажми кнопку в окне.
set -e
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Запусти так:  sudo $0"; exit 1; }
U="${SUDO_USER:?запусти через sudo}"
sudo -u "$U" ./build-pkg.sh
installer -pkg dist/CryVpn_Guard_AI.pkg -target /
echo "Готово: CryVPN Guard AI в Программах и глаз в строке меню — нажми большую кнопку, чтобы включить защиту."
