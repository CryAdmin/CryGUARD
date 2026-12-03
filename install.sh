#!/bin/bash
# Установка: sudo ./install.sh   (спросит пароль от Мака один раз)
set -e
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Запусти так:  sudo $0"; exit 1; }
U="${SUDO_USER:?запусти через sudo}"
[ -d "Блокировка VPN.app" ] || sudo -u "$U" ./build.sh
install -o root -g wheel -m 755 cry-killswitch /usr/local/bin/cry-killswitch
T=$(mktemp)
printf '%s ALL=(root) NOPASSWD: /usr/local/bin/cry-killswitch on, /usr/local/bin/cry-killswitch off, /usr/local/bin/cry-killswitch status\n' "$U" > "$T"
visudo -cf "$T"
install -o root -g wheel -m 440 "$T" /etc/sudoers.d/cry-killswitch
rm -f "$T"
install -o root -g wheel -m 644 com.cry.killswitch.plist /Library/LaunchDaemons/com.cry.killswitch.plist
launchctl bootout system/com.cry.killswitch 2>/dev/null || true
launchctl bootstrap system /Library/LaunchDaemons/com.cry.killswitch.plist
pkill -x CryKillSwitch || true
rm -rf "/Applications/CryKillSwitch.app" "/Applications/Блокировка VPN.app"
cp -R "Блокировка VPN.app" /Applications/
chown -R "$U":staff "/Applications/Блокировка VPN.app"
/usr/local/bin/cry-killswitch on
sudo -u "$U" open "/Applications/Блокировка VPN.app"
echo "Готово. Защита ВКЛЮЧЕНА: Claude, ChatGPT/Codex и Copilot ходят только через VPN, остальной интернет — как обычно."
echo "Приложение «Блокировка VPN» (глаз) — в Программах и в строке меню."
