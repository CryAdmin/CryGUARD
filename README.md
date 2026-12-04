# CryVPN Guard AI — чтобы Claude и ChatGPT не забанили за вход без VPN (Windows)

Когда защита включена, **Claude, ChatGPT / Codex и GitHub Copilot** не выходят в интернет мимо VPN —
ни из своих приложений, ни из VS Code, ни из терминала, ни из браузера.
Пока VPN не подключился (после включения компьютера, после сна, при обрыве), эти сервисы не работают.
Подключился VPN — всё работает. **Остальной интернет без VPN работает как обычно.**

Работает с любым VPN-клиентом: CryVPN, incy, Happ, Hiddify, v2rayN и другими — в режиме TUN
(в режиме системного прокси — приложения и браузер, но не терминал).

## Скачать

- **Windows 10 и 11:** [CryVpn_Guard_AI.exe](https://github.com/CryAdmin/CryGUARD/releases/latest/download/CryVpn_Guard_AI.exe) —
  запусти, нажми «Установить», в открывшемся окне нажми большую красную кнопку. Всё.

VPN для этого — наш бот в Telegram: [@CryingVPN_bot](https://t.me/CryingVPN_bot).

Код — в папке [`windows/`](windows/), описание — [ниже](#windows).
Лицензия — [MIT](LICENSE). [Code signing policy](CODE_SIGNING_POLICY.md).

## Частые вопросы

**Почему банят Claude и ChatGPT и как сделать, чтобы не забанили?**
Anthropic (Claude, Claude Code) и OpenAI (ChatGPT, Codex) не работают в России и некоторых других странах и
блокируют аккаунты, в которые заходили оттуда. Чаще всего аккаунт «палится» не по злому умыслу, а случайно:
VPN отвалился после сна, ещё не подключился после включения компьютера, переподключается — а Claude Code,
расширение VS Code или вкладка ChatGPT в этот момент уже стучатся в сеть с настоящего адреса. CryVPN Guard AI
закрывает ровно эту дыру: пока VPN не подключён, запросы к Claude, ChatGPT / Codex и Copilot не уходят вообще.
Гарантии от бана это не даёт — правила сервисов решают сами сервисы, — но убирает самую частую причину.

**Это VPN?** Нет. Это «kill switch» для ИИ: он не заменяет VPN, а не пускает ИИ мимо него. VPN нужен свой —
подойдёт любой клиент (CryVPN, incy, Happ, Hiddify, v2rayN, Clash, sing-box) в режиме TUN.

**Остальной интернет тоже отключится без VPN?** Нет, по умолчанию закрываются только сервисы ИИ. Если нужно
наоборот — весь интернет только через VPN, — есть режим `all`.

**Claude Code в терминале и в VS Code тоже защищены?** Да: закрываются сами адреса Claude, ChatGPT и Copilot
для любой программы — терминала, VS Code, Cursor, браузера, приложений Claude и ChatGPT.

**Бесплатно?** Да, код открыт ([MIT](LICENSE)), без телеметрии и аккаунтов. В окне есть плашка нашего
VPN-бота — что программа отправляет в сеть, описано в [правилах](CODE_SIGNING_POLICY.md#privacy-policy).

**Mac, Linux, телефон?** Пока только Windows 10 и 11.

## English

**CryVPN Guard AI** is a free open-source AI kill switch for Windows: it helps keep your Claude / ChatGPT account from being banned
for a login from an unsupported region when the VPN drops. It keeps AI services — Claude, ChatGPT / Codex
and GitHub Copilot — from being reached outside a VPN. While protection is on and the VPN tunnel is down,
their addresses (and the Claude apps) are blocked by Windows Filtering Platform filters; the rest of the
internet keeps working. It works with any VPN client that uses a TUN adapter (CryVPN, incy, Happ,
Hiddify, v2rayN) and with clients in system-proxy mode.

- Download: [CryVpn_Guard_AI.exe](https://github.com/CryAdmin/CryGUARD/releases/latest/download/CryVpn_Guard_AI.exe) (Windows 10 / 11, x64)
- Source: [`windows/`](windows/) (Rust), installer: Inno Setup, builds: GitHub Actions
- License: [MIT](LICENSE) · [Code signing policy](CODE_SIGNING_POLICY.md) (including privacy policy)
- Uninstall: *Settings → Apps → CryVPN Guard AI* — removes all filters, the service and the files

# Windows

Для Windows 10 и 11: окно **CryVPN Guard AI** с глазом и одной большой кнопкой — **зелёная «ВКЛЮЧЕНО»** /
**красная «ВЫКЛЮЧЕНО»**, глаз в трее (зелёный — ИИ идёт через VPN, красный — защита включена, а VPN нет,
серый — защита выключена), автозапуск при входе. Сверху — плашка нашего VPN-бота. Код — в папке [`windows/`](windows/).

## Что блокируется

Два режима, по умолчанию — **«только ИИ»**:

| режим | без VPN нельзя | остальной интернет |
|---|---|---|
| `claude` (по умолчанию, «только ИИ») | адреса Claude, ChatGPT / Codex и Copilot — для любой программы; программы Claude целиком; программы из `protect.txt` | работает как обычно, в том числе сам VS Code |
| `all` | всё, кроме ядра VPN, локальной сети, DHCP, DNS и `allow.txt` | закрыт |

Сменить режим: `cryguard-ctl mode all` или `cryguard-ctl mode claude` (если защита включена, правила
переставятся сразу). Что сейчас под защитой: `cryguard-ctl apps`.

Какие адреса закрываются:

- сети Anthropic (AS399358, [официальный список](https://platform.claude.com/docs/en/api/ip-addresses) и маршруты):
  `160.79.104.0/21`, `153.61.208.0/20`, `153.61.224.0/22`, `209.249.57.0/24`, `38.46.212.0/24`, `38.84.152.0/24`,
  `2607:6bc0::/32`;
- адреса ChatGPT / Codex и Copilot (у них облачные адреса, которые меняются) — служба узнаёт их по именам
  напрямую у 1.1.1.1 и 8.8.8.8 раз в 5 минут и копит в `C:\ProgramData\CryGUARD\resolved.txt`
  (системный DNS под VPN отдаёт подставные адреса). Список имён — `DOMAINS` в `src/ai.rs`.

Программы Claude целиком: Claude для Windows (все .exe в `C:\Program Files\WindowsApps\Claude_*`, папка меняется
с каждой версией — служба пересматривает её каждые 5 секунд), старый установщик `%LOCALAPPDATA%\AnthropicClaude`,
Claude Code (`%USERPROFILE%\.local\bin\claude.exe`, встроенный в приложение, в расширении VS Code
`anthropic.claude-code-*`), любой запущенный `claude.exe`.

## Как это работает

Правила ставятся в сетевой экран самой Windows — **WFP** (Windows Filtering Platform), в свой подслой
с наивысшим весом. Обычные правила Брандмауэра не годятся: разрешающее правило любой программы (их добавляют
многие установщики) перебивает запрет. Запрет в своём подслое WFP разрешениями из других подслоёв, включая
сам Брандмауэр, не перебить.

Через туннельный адаптер VPN (wintun — тип интерфейса 53; его поднимают CryVPN, incy, Happ, Hiddify и др.
в режиме TUN) и внутри машины можно всегда. В режиме «только ИИ» правила только запрещают: адресам ИИ и
программам Claude — всё, что идёт не через туннель. Если VPN-клиент работает системным прокси (без туннеля),
программы ходят к нему внутри машины — это разрешено; окно покажет «VPN работает (прокси)».

В режиме `all` наружу и внутрь (IPv4 и IPv6) разрешено только: туннель, ядро VPN (`incy-worker.exe` находится
само, другие — в `C:\ProgramData\CryGUARD\allow.txt`), локальная сеть (10/8, 172.16/12, 192.168/16, 169.254/16,
мультикаст, fe80::/10, fc00::/7, ff00::/8), DHCP, DNS (порт 53), сама машина.

Правила **постоянные** (persistent): Windows хранит их сама, они переживают сон и перезагрузку и действуют
с запуска сетевого экрана — ещё до входа в систему. Служба `CryGUARD` (от SYSTEM) каждые 5 секунд проверяет,
что правила на месте и совпадают с найденными программами и адресами, и принимает команды от окна через канал
`\\.\pipe\CryGUARD`. Поэтому **кнопка работает без запроса прав**. Если служба остановлена или упала,
правила остаются.

**Ограничения.**
- ChatGPT и Copilot сидят за Cloudflare и Azure — пока VPN выключен, могут не открыться и редкие сайты
  на тех же адресах.
- В режиме системного прокси Claude Code и Codex в терминале без TUN не пойдут (системный прокси они не берут) —
  защита их не пропустит мимо VPN, но и через VPN они не пойдут; включи в клиенте режим TUN.
- DNS-запросы Windows делает сама, их защита не трогает.

## Установка

**Обычный способ:** скачай [CryVpn_Guard_AI.exe](https://github.com/CryAdmin/CryGUARD/releases/latest/download/CryVpn_Guard_AI.exe),
запусти (один раз спросит права администратора), нажми «Установить». Откроется окно — нажми большую красную кнопку.
Программа пока не подписана сертификатом ([правила подписи](CODE_SIGNING_POLICY.md)), поэтому Windows может показать «Система Windows защитила ваш компьютер» —
«Подробнее» → «Выполнить в любом случае».

Обновление — так же, поверх: настройки и состояние (включено/выключено) сохраняются, защита на время обновления
не снимается.

Что ставится:

- `C:\Program Files\CryGUARD\CryVpn_Guard_AI.exe` — окно и глаз в трее;
- `C:\Program Files\CryGUARD\cryguard-ctl.exe` — служба и команды `on`, `off`, `status`, `mode`, `apps`, `resolve`, `vpn`;
- служба **CryVPN Guard AI** (`CryGUARD`, LocalSystem, автозапуск, перезапуск при сбое);
- `C:\ProgramData\CryGUARD\` — отметка «включено», режим, найденные адреса, `protect.txt`, `allow.txt`, журнал `log.txt`
  (менять может только администратор);
- автозапуск окна в трее при входе (`HKLM\...\Run`) и ярлык в «Пуске».

**Из исходников** (нужны [Rust](https://rustup.rs) с Visual Studio Build Tools и [Inno Setup 6](https://jrsoftware.org/isdl.php)):
`windows\build.ps1` собирает `windows\dist\CryVpn_Guard_AI.exe`. Без установщика: `windows\install.ps1`
(удаление — `uninstall.ps1`).

## Если что-то пошло не так

Выключить защиту **одной командой** (в терминале администратора; если служба работает — можно и без прав):

```powershell
& "C:\Program Files\CryGUARD\cryguard-ctl.exe" off
```

Если программы уже нет или она не запускается — снять правила по их ключам напрямую:

```powershell
powershell -ExecutionPolicy Bypass -File "C:\Program Files\CryGUARD\emergency-off.ps1"
```

(тот же `emergency-off.ps1` лежит в `windows/`).

Удалить полностью: «Параметры» → «Приложения» → **CryVPN Guard AI** → «Удалить» — защита выключится,
служба, программа, автозапуск и настройки удалятся.

## Файлы (`windows/`)

- `src/wfp.rs` — правила WFP: что пропускаем, что блокируем;
- `src/ai.rs` — сети Anthropic, имена ChatGPT / Copilot, программы Claude;
- `src/dns.rs` — узнать адреса по именам у 1.1.1.1 и 8.8.8.8;
- `src/clients.rs` — какой VPN-клиент открывать кнопкой;
- `src/net.rs` — работает ли VPN (туннель или системный прокси);
- `src/incy.rs` — где искать ядро incy (режим `all`);
- `src/ipc.rs` — канал между окном и службой, включение и выключение;
- `src/bin/ctl.rs` — служба, команды терминала и установка службы (`cryguard-ctl.exe`);
- `src/bin/gui.rs` — окно и трей (`CryVpn_Guard_AI.exe`);
- `res/` — иконки (рисует `makeicon.py`) и манифест;
- `installer.iss` — установщик (Inno Setup), `build.ps1` — сборка;
- `install.ps1`, `uninstall.ps1`, `emergency-off.ps1`.
