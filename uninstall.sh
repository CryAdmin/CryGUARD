#!/bin/bash
# Удаление: sudo ./uninstall.sh
[ "$(id -u)" = 0 ] || { echo "Запусти так:  sudo $0"; exit 1; }
/usr/local/bin/cry-killswitch off 2>/dev/null
launchctl bootout system/com.cry.killswitch 2>/dev/null
pkill -x CryKillSwitch 2>/dev/null
rm -f /Library/LaunchDaemons/com.cry.killswitch.plist /etc/sudoers.d/cry-killswitch /usr/local/bin/cry-killswitch
rm -rf /Applications/CryKillSwitch.app "/Applications/Блокировка VPN.app"
echo "Удалено, интернет работает как обычно."
