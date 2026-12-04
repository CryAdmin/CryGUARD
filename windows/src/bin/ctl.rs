//! cryguard-ctl — служба CryVPN Guard AI (CryGUARD) и команды из терминала.
//!
//!   cryguard-ctl on        включить защиту
//!   cryguard-ctl off       выключить (аварийно — из терминала администратора)
//!   cryguard-ctl status    on / off
//!   cryguard-ctl mode [claude|all]  что блокировать без VPN: только ИИ (по умолчанию)
//!                          или весь интернет
//!   cryguard-ctl apps      что сейчас в правилах: программы и адреса
//!   cryguard-ctl resolve   какие адреса у ChatGPT, Copilot и Claude сейчас (ничего не меняет)
//!   cryguard-ctl resolve-system  то же у системного DNS
//!   cryguard-ctl update [--download]  есть ли новая версия; скачать и сверить установщик
//!   cryguard-ctl vpn       через какой адаптер сейчас идёт интернет
//!   cryguard-ctl install [--on]  (установщик) завести службу; --on — включить
//!                          защиту, если это первая установка
//!   cryguard-ctl uninstall (установщик) выключить защиту и удалить службу
//!   cryguard-ctl service   (запускает Windows сама) служба от SYSTEM

#[cfg(not(windows))]
fn main() {
    eprintln!("CryGUARD для Windows собирается только под Windows");
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::main());
}

#[cfg(windows)]
mod win {
    use std::process::Command;
    use std::sync::mpsc;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use cryguard::state::Mode;
    use cryguard::{ai, clients, dns, ipc, net, state, update, wfp, wide};
    use windows_sys::Win32::System::Services::*;

    const SERVICE: &str = "CryGUARD";
    /// Как часто служба проверяет правила и путь к ядру incy.
    const TICK: Duration = Duration::from_secs(5);

    pub fn main() -> i32 {
        let arg = std::env::args().nth(1).unwrap_or_default();
        match arg.as_str() {
            "on" => on(),
            "off" => off(),
            "status" => {
                let s = ipc::call("status", 3000).unwrap_or_else(|| match ipc::status() {
                    ipc::Status::On => "on".into(),
                    ipc::Status::Off => "off".into(),
                });
                println!("{s}");
                0
            }
            "apps" => {
                let plan = ipc::desired();
                match plan.mode {
                    Mode::Claude => {
                        println!("Режим «только ИИ». Без VPN закрыты сети Anthropic и найденные адреса ({}):", plan.ips.len());
                        for ip in &plan.ips {
                            println!("  {ip}");
                        }
                        println!("и программы:");
                    }
                    Mode::All => println!("Режим «весь интернет». Напрямую можно только:"),
                }
                for p in &plan.apps {
                    println!("  {}", p.display());
                }
                if plan.apps.is_empty() {
                    println!("  (ничего не найдено)");
                }
                0
            }
            "resolve" => {
                let ips = dns::resolve(&ai::DOMAINS, Duration::from_secs(3));
                println!("Адреса ИИ-сервисов у 1.1.1.1 и 8.8.8.8 сейчас ({}):", ips.len());
                for ip in &ips {
                    println!("  {ip}");
                }
                if ips.is_empty() { 1 } else { 0 }
            }
            "resolve-system" => {
                let ips = dns::resolve_system(&ai::DOMAINS, Duration::from_secs(3));
                println!("Адреса ИИ-сервисов у системного DNS сейчас ({}):", ips.len());
                for ip in &ips {
                    println!("  {ip}");
                }
                if ips.is_empty() { 1 } else { 0 }
            }
            // Проверка обновления: что на GitHub; с --download — скачать и
            // сверить установщик (не запуская его).
            "update" => {
                println!("эта версия: {}", update::CURRENT);
                let Some(r) = update::latest() else {
                    println!("на GitHub: не узнать (нет сети или version.json)");
                    return 1;
                };
                println!("на GitHub: {} (sha256 {}), новее: {}", r.version, r.sha256, if update::newer(&r.version, update::CURRENT) { "да" } else { "нет" });
                if std::env::args().any(|a| a == "--download") {
                    match update::download(&r) {
                        Ok(p) => println!("скачан и сверен: {}", p.display()),
                        Err(e) => {
                            println!("не вышло: {e}");
                            return 1;
                        }
                    }
                }
                0
            }
            "clients" => {
                match clients::find() {
                    Some(c) => println!("{}: {}", c.name, c.target.display()),
                    None => println!("VPN-клиент не найден"),
                }
                println!("системный прокси на этой машине: {}", if net::local_proxy() { "да" } else { "нет" });
                0
            }
            "install" => install(std::env::args().any(|a| a == "--on")),
            "uninstall" => uninstall(),
            "mode" => mode(std::env::args().nth(2)),
            "vpn" => {
                match net::default_route() {
                    Some((name, true)) => println!("VPN работает: интернет идёт через «{name}»"),
                    Some((name, false)) => println!("VPN не включён: интернет идёт через «{name}»"),
                    None => println!("Сети нет"),
                }
                0
            }
            "service" => run_service(),
            _ => {
                eprintln!("использование: cryguard-ctl on | off | status | mode [claude|all] | apps | resolve | resolve-system | update | vpn");
                2
            }
        }
    }

    fn mode(arg: Option<String>) -> i32 {
        let Some(arg) = arg else {
            println!("{}", state::mode().code());
            return 0;
        };
        let Some(m) = Mode::parse(&arg) else {
            eprintln!("режим: claude (только ИИ) или all (весь интернет)");
            return 2;
        };
        let r = match ipc::call(&format!("mode {}", m.code()), 20_000) {
            Some(a) if a.starts_with("mode ") => Ok(()),
            Some(a) => Err(a.trim_start_matches("err ").to_string()),
            None => ipc::set_mode(m),
        };
        match r {
            Ok(()) => {
                println!("{}", m.code());
                0
            }
            Err(e) => {
                eprintln!("Не получилось сменить режим: {e}");
                1
            }
        }
    }

    fn on() -> i32 {
        let answer = ipc::call("on", 20_000);
        let r = match answer.as_deref() {
            Some("on") => Ok(()),
            Some(other) => Err(other.trim_start_matches("err ").to_string()),
            // Службы нет — пробуем сами (получится из терминала администратора).
            None => ipc::turn_on().map(|_| ()),
        };
        match r {
            Ok(()) => {
                println!("on");
                0
            }
            Err(e) => {
                eprintln!("Не получилось включить: {e}");
                1
            }
        }
    }

    /// Выключить любой ценой: через службу, а если она молчит — сами.
    /// Из терминала администратора работает даже без службы.
    fn off() -> i32 {
        let via_service = ipc::call("off", 10_000).as_deref() == Some("off");
        if via_service && !wfp::present() && !state::is_on() {
            println!("off");
            return 0;
        }
        match ipc::turn_off() {
            Ok(()) => {
                println!("off");
                0
            }
            Err(e) => {
                eprintln!("Не получилось выключить: {e}");
                eprintln!("Запустите терминал от имени администратора и повторите: cryguard-ctl off");
                1
            }
        }
    }

    // ─────────────────────────── установка ────────────────────────────

    fn sc(args: &str) -> bool {
        use std::os::windows::process::CommandExt;
        Command::new("sc.exe").raw_arg(args).output().is_ok_and(|o| o.status.success())
    }

    fn service_exists() -> bool {
        sc(&format!("query {SERVICE}"))
    }

    /// Завести службу (или обновить путь к ней), права на папку настроек,
    /// шаблоны списков; запустить службу. Нужен администратор — зовёт
    /// установщик. `on` — включить защиту, если это первая установка.
    fn install(on: bool) -> i32 {
        let Ok(exe) = std::env::current_exe() else {
            eprintln!("не найден путь к себе");
            return 1;
        };
        let fresh = !service_exists();
        let data = state::dir();
        if let Err(e) = std::fs::create_dir_all(&data) {
            eprintln!("папка {}: {e}", data.display());
            return 1;
        }
        // Менять настройки — только SYSTEM и администраторы, остальным — читать.
        let acl = Command::new("icacls.exe")
            .arg(&data)
            .args(["/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !acl {
            // Без этих прав любая программа могла бы поменять настройки защиты.
            eprintln!("не удалось закрыть папку настроек {} от изменений (icacls)", data.display());
            return 1;
        }
        template("allow.txt", ALLOW_TXT);
        template("protect.txt", PROTECT_TXT);

        let bin = format!(r#"binPath= "\"{}\" service""#, exe.display());
        let ok = if fresh {
            sc(&format!(r#"create {SERVICE} {bin} start= auto DisplayName= "CryVPN Guard AI""#))
        } else {
            sc(&format!(r#"config {SERVICE} {bin} start= auto obj= LocalSystem DisplayName= "CryVPN Guard AI""#))
        };
        if !ok {
            eprintln!("служба {SERVICE} не завелась (нужен администратор)");
            return 1;
        }
        sc(&format!(r#"description {SERVICE} "Claude, ChatGPT и Copilot только через VPN: держит правила сетевого экрана""#));
        sc(&format!("failure {SERVICE} reset= 86400 actions= restart/5000/restart/5000/restart/30000"));
        sc(&format!("start {SERVICE}"));
        // Служба должна ответить: иначе установщик сказал бы «готово», а
        // защиты бы не было.
        let mut alive = false;
        for _ in 0..30 {
            if ipc::call("status", 1000).is_some() {
                alive = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        if !alive {
            state::log("установка: служба не ответила");
            eprintln!("служба {SERVICE} не запустилась");
            return 1;
        }
        state::log(if fresh { "установлено" } else { "обновлено" });

        if on && fresh {
            // Служба только запускается — ждём, пока ответит.
            for _ in 0..20 {
                if let Some(a) = ipc::call("on", 20_000) {
                    println!("{a}");
                    return 0;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            eprintln!("служба не ответила — защиту можно включить кнопкой в окне");
        }
        0
    }

    fn template(name: &str, text: &str) {
        let p = state::dir().join(name);
        if !p.exists() {
            let _ = std::fs::write(&p, format!("\u{FEFF}{}", text.replace('\n', "\r\n")));
        }
    }

    const ALLOW_TXT: &str = "# Режим «весь интернет» (cryguard-ctl mode all): программы, которым можно мимо VPN.
# Полный путь к .exe, по одной на строку. Ядро incy (incy-worker.exe) находится само.
# После правки служба подхватит список в течение 5 секунд.
#
# Например:
# C:\\Program Files\\Tailscale\\tailscaled.exe
";

    const PROTECT_TXT: &str = "# Режим «только ИИ» (по умолчанию): ещё программы, которым нельзя в интернет без VPN.
# Адреса Claude, ChatGPT / Codex, Copilot и программы Claude закрыты и так.
# Полный путь к .exe, по одной на строку. Служба подхватит список в течение 5 секунд.
#
# Например:
# C:\\Users\\Имя\\AppData\\Local\\Programs\\Cursor\\Cursor.exe
";

    /// Выключить защиту, закрыть окна, удалить службу и настройки.
    fn uninstall() -> i32 {
        let _ = Command::new("taskkill.exe").args(["/F", "/IM", "CryVpn_Guard_AI.exe", "/IM", "CryGUARD.exe"]).output();
        let _ = ipc::call("off", 10_000);
        let _ = ipc::turn_off();
        sc(&format!("stop {SERVICE}"));
        for _ in 0..20 {
            if !sc(&format!("query {SERVICE}")) {
                break;
            }
            if sc(&format!("delete {SERVICE}")) {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        // Служба могла успеть вернуть правила до остановки — снимаем ещё раз.
        let _ = state::set_on(false);
        let r2 = wfp::remove();
        let _ = std::fs::remove_dir_all(state::dir());
        match r2 {
            Ok(()) => {
                println!("удалено");
                0
            }
            Err(e) => {
                eprintln!("правила не снялись: {e}");
                1
            }
        }
    }

    // ───────────────────────────── служба ─────────────────────────────

    static STOP: OnceLock<mpsc::Sender<()>> = OnceLock::new();
    static HANDLE: OnceLock<usize> = OnceLock::new();

    fn run_service() -> i32 {
        let mut name = wide(SERVICE);
        let table = [
            SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(service_main) },
            SERVICE_TABLE_ENTRYW { lpServiceName: std::ptr::null_mut(), lpServiceProc: None },
        ];
        // SAFETY: таблица живёт, пока служба работает (вызов возвращается в конце).
        if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
            eprintln!("Это служба Windows — её запускает система (sc start CryGUARD)");
            return 1;
        }
        0
    }

    fn report(state_code: SERVICE_STATUS_CURRENT_STATE) {
        let Some(&h) = HANDLE.get() else { return };
        let st = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state_code,
            dwControlsAccepted: if state_code == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 },
            dwWin32ExitCode: 0,
            dwServiceSpecificExitCode: 0,
            dwCheckPoint: 0,
            dwWaitHint: 3000,
        };
        // SAFETY: ручка от RegisterServiceCtrlHandlerExW.
        unsafe { SetServiceStatus(h as SERVICE_STATUS_HANDLE, &st) };
    }

    unsafe extern "system" fn control(code: u32, _t: u32, _d: *mut core::ffi::c_void, _c: *mut core::ffi::c_void) -> u32 {
        match code {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                report(SERVICE_STOP_PENDING);
                if let Some(tx) = STOP.get() {
                    let _ = tx.send(());
                }
                0
            }
            SERVICE_CONTROL_INTERROGATE => 0,
            _ => 120, // ERROR_CALL_NOT_IMPLEMENTED
        }
    }

    unsafe extern "system" fn service_main(_argc: u32, _argv: *mut windows_sys::core::PWSTR) {
        let name = wide(SERVICE);
        // SAFETY: имя с нулём, обработчик — функция выше.
        let h = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), std::ptr::null()) };
        if h.is_null() {
            return;
        }
        let _ = HANDLE.set(h as usize);
        let (tx, rx) = mpsc::channel();
        let _ = STOP.set(tx);
        report(SERVICE_RUNNING);
        state::log("служба запущена");

        std::thread::spawn(ipc::serve);

        let mut last_error = String::new();
        let mut dns = Refresh::default();
        loop {
            dns.maybe();
            tick(&mut last_error);
            if rx.recv_timeout(TICK).is_ok() {
                break;
            }
        }
        // Правила при остановке службы НЕ снимаем: защита должна держать
        // и без неё. Снять — только командой off.
        state::log("служба остановлена (правила остаются)");
        report(SERVICE_STOPPED);
    }

    /// Адреса ChatGPT, Copilot и Claude: узнаём заново раз в 5 минут, а пока
    /// сети нет — раз в 30 секунд. Только когда защита включена в режиме
    /// «только ИИ». Новые адреса подхватит tick — план правил поменяется.
    #[derive(Default)]
    struct Refresh {
        last: Option<Instant>,
        ok: bool,
        count: usize,
    }

    impl Refresh {
        fn maybe(&mut self) {
            if !state::is_on() || state::mode() != Mode::Claude {
                return;
            }
            // Адресов ещё нет вовсе — ChatGPT и Copilot пока не закрыты:
            // ищем часто, чтобы это окно было как можно короче.
            let secs = if self.ok { 300 } else if ai::resolved().is_empty() { 10 } else { 30 };
            let every = Duration::from_secs(secs);
            if self.last.is_some_and(|t| t.elapsed() < every) {
                return;
            }
            let first = self.last.is_none();
            self.last = Some(Instant::now());
            match ai::refresh() {
                Some(n) => {
                    if n != self.count {
                        state::log(&format!("адреса ИИ-сервисов: {n}"));
                    }
                    self.ok = true;
                    self.count = n;
                }
                None => {
                    if self.ok || first {
                        state::log("адреса ИИ-сервисов не узнать: DNS не отвечает");
                    }
                    self.ok = false;
                }
            }
        }
    }

    /// Раз в несколько секунд: правила на месте и совпадают с планом
    /// (программы, адреса), если защита включена; сняты, если выключена.
    fn tick(last_error: &mut String) {
        let _g = ipc::lock();
        if state::is_on() {
            let plan = ipc::desired();
            let present = wfp::present();
            if present && ipc::applied().as_ref() == Some(&plan) {
                return;
            }
            match ipc::apply_plan(&plan) {
                Ok(n) => {
                    let why = if present { "обновлены" } else { "поставлены" };
                    state::log(&format!("правила {why}: {n}, {}", ipc::describe(&plan)));
                    ipc::set_applied(Some(plan));
                    last_error.clear();
                }
                Err(e) => {
                    if *last_error != e {
                        state::log(&format!("правила не встали: {e}"));
                        *last_error = e;
                    }
                }
            }
        } else if wfp::present() {
            match wfp::remove() {
                Ok(()) => state::log("защита выключена, остатки правил сняты"),
                Err(e) => state::log(&format!("остатки правил не снялись: {e}")),
            }
            ipc::set_applied(None);
        }
    }
}
