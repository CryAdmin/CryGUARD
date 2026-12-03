#!/bin/bash
# Удаление: sudo ./uninstall.sh   (или в программе: меню «CryVPN Guard AI» → «Удалить…»)
[ "$(id -u)" = 0 ] || { echo "Запусти так:  sudo $0"; exit 1; }
pkill -x CryVpnGuardAI 2>/dev/null
pkill -x CryKillSwitch 2>/dev/null
for h in /Library/PrivilegedHelperTools/com.cry.killswitch /usr/local/bin/cry-killswitch; do
  [ -x "$h" ] && "$h" uninstall && break
done
# На случай, если помощника уже нет.
pfctl -q -a com.apple/300.CryKillSwitch -F all 2>/dev/null
rm -f /var/db/cry-killswitch.on
launchctl bootout system/com.cry.killswitch 2>/dev/null
rm -f /Library/LaunchDaemons/com.cry.killswitch.plist /etc/sudoers.d/cry-killswitch \
  /Library/PrivilegedHelperTools/com.cry.killswitch /usr/local/bin/cry-killswitch
rm -rf "/Applications/CryVPN Guard AI.app" "/Applications/Блокировка VPN.app" /Applications/CryKillSwitch.app
pkgutil --forget com.cry.guard.ai >/dev/null 2>&1
echo "Удалено, всё работает как обычно."
