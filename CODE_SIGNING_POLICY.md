# Code signing policy

Windows releases of CryVPN Guard AI (`CryVpn_Guard_AI.exe` and the programs it installs) are built
from this repository by GitHub Actions ([`.github/workflows/windows.yml`](.github/workflows/windows.yml))
and published on the [Releases](https://github.com/CryAdmin/CryGUARD/releases) page together with their
SHA-256 checksums.

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)

## Team roles

- Committers and reviewers: [CryAdmin](https://github.com/CryAdmin)
- Approvers: [CryAdmin](https://github.com/CryAdmin)

All team members use multi-factor authentication for GitHub. Every release is built from a tagged commit
in this repository and is approved manually before it is signed.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested
by the user or the person installing or operating it.

What the program itself sends over the network, and why:

- **DNS queries** for the public host names of AI services (listed in
  [`windows/src/ai.rs`](windows/src/ai.rs)) to 1.1.1.1, 8.8.8.8 and the system DNS resolver, to learn
  which addresses to block while the VPN is down. Only the host names are sent.
- **Update check:** it downloads `version.json` from this repository's GitHub Releases, and, only when
  the user clicks "Update", the installer of the new version. No identifiers are sent.
- **Telegram bot banner:** only when the user clicks it, the default browser opens
  `https://kassa.cryvpn.top/go/cryguard`, which counts the click and redirects to
  `https://t.me/CryingVPN_bot`. The server stores a one-way hash of the IP address (not the address
  itself) to count each person once; nothing else is sent.

There is no telemetry, no analytics and no account. Logs stay on the computer
(`C:\ProgramData\CryGUARD\log.txt`).

## System changes and uninstallation

The installer adds Windows Filtering Platform filters (only while protection is on), the `CryGUARD`
service, a tray autostart entry and a Start menu shortcut; see [README](README.md#установка) for the full
list. Uninstalling via *Settings → Apps → CryVPN Guard AI* removes the filters, the service, the files
and the settings.
