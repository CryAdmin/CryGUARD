//! cryguard-ctl — служба CryGUARD и команды из терминала.
//!
//!   cryguard-ctl on        включить защиту
//!   cryguard-ctl off       выключить (аварийно — из терминала администратора)
//!   cryguard-ctl status    on / off
//!   cryguard-ctl mode [claude|all]  что блокировать без VPN: Claude и VS Code (по умолчанию)
//!                          или весь интернет
//!   cryguard-ctl apps      какие программы в правилах (Claude или ядро incy)
//!   cryguard-ctl vpn       через какой адаптер сейчас идёт интернет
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
    use std::sync::mpsc;
    use std::sync::OnceLock;
    use std::time::Duration;

    use cryguard::state::Mode;
    use cryguard::{ipc, net, state, wfp, wide};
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
                let (mode, apps) = ipc::desired();
                match mode {
                    Mode::Claude => println!("Режим «Claude и VS Code». Без VPN нельзя адресам Anthropic и программам:"),
                    Mode::All => println!("Режим «весь интернет». Напрямую можно только:"),
                }
                for p in &apps {
                    println!("  {}", p.display());
                }
                if apps.is_empty() {
                    println!("  (ничего не найдено)");
                }
                0
            }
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
                eprintln!("использование: cryguard-ctl on | off | status | mode [claude|all] | apps | vpn");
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
            eprintln!("режим: claude (только Claude) или all (весь интернет)");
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
        loop {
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

    /// Раз в несколько секунд: правила на месте и пропускают текущий путь
    /// ядра incy, если защита включена; сняты, если выключена.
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
