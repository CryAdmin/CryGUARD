//! Связь окна и команд со службой: канал `\\.\pipe\CryGUARD`.
//!
//! Служба работает от SYSTEM и одна умеет ставить правила. Окно и
//! `cryguard-ctl on|off|status` от обычного пользователя пишут ей в канал
//! одно слово и получают ответ — так кнопка работает без запроса прав.
//!
//! Открыть канал можно только с этой машины (удалённые клиенты отклоняются)
//! и только вошедшему пользователю, SYSTEM или администратору.

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Pipes::*;

use std::net::IpAddr;
use std::path::PathBuf;

use crate::state::Mode;
use crate::{ai, incy, state, wfp, wide};

pub const PIPE: &str = r"\\.\pipe\CryGUARD";

/// SYSTEM и администраторы — всё; вошедшие пользователи — чтение и запись.
const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)";

/// Состояние для окна и `status`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    On,
    Off,
}

/// Правила меняет кто-то один: команда из канала или проверка службы.
pub static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

/// Что именно сейчас поставлено (для проверок службы).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    pub mode: Mode,
    /// Только ИИ — программы, которым без VPN нельзя; весь интернет — которым можно.
    pub apps: Vec<PathBuf>,
    /// Только ИИ — найденные адреса ChatGPT, Copilot и Claude.
    pub ips: Vec<IpAddr>,
}

pub static APPLIED: std::sync::Mutex<Option<Plan>> = std::sync::Mutex::new(None);

pub fn set_applied(plan: Option<Plan>) {
    *APPLIED.lock().unwrap_or_else(|p| p.into_inner()) = plan;
}

pub fn applied() -> Option<Plan> {
    APPLIED.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Что должно стоять сейчас: режим из настроек и найденные программы.
pub fn desired() -> Plan {
    let mode = state::mode();
    match mode {
        Mode::Claude => Plan { mode, apps: ai::apps(), ips: ai::resolved() },
        Mode::All => Plan { mode, apps: incy::allowed_apps(), ips: Vec::new() },
    }
}

/// Строка для журнала: что поставили.
pub fn describe(plan: &Plan) -> String {
    let Plan { mode, apps, ips } = plan;
    let list = apps.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
    match mode {
        Mode::Claude => format!(
            "только ИИ: сети Anthropic, найденных адресов {}, программы: {}",
            ips.len(),
            if apps.is_empty() { "не найдены".to_string() } else { list }
        ),
        Mode::All => format!(
            "весь интернет, напрямую: {}",
            if apps.is_empty() { "ядро incy не найдено".to_string() } else { list }
        ),
    }
}

/// Поставить правила по плану (под замком). Для службы и команд.
pub fn apply_plan(plan: &Plan) -> Result<usize, String> {
    wfp::apply(plan.mode, &plan.apps, &plan.ips)
}

/// Включить: запоминаем «включено» и ставим правила.
pub fn turn_on() -> Result<usize, String> {
    let _g = lock();
    state::set_on(true)?;
    // Первое включение: адресов ChatGPT и Copilot ещё нет — узнаём сразу,
    // а не через несколько секунд в проверке службы.
    if state::mode() == Mode::Claude && ai::resolved().is_empty() {
        let _ = ai::refresh();
    }
    let plan = desired();
    match apply_plan(&plan) {
        Ok(n) => {
            state::log(&format!("включено: {n} правил, {}", describe(&plan)));
            set_applied(Some(plan));
            Ok(n)
        }
        Err(e) => {
            // Не вышло поставить правила — не делаем вид, что защита есть.
            let _ = state::set_on(false);
            state::log(&format!("включить не вышло: {e}"));
            Err(e)
        }
    }
}

/// Выключить: сначала убираем «включено» (иначе служба вернёт правила),
/// потом сами правила.
pub fn turn_off() -> Result<(), String> {
    let _g = lock();
    state::set_on(false)?;
    set_applied(None);
    let r = wfp::remove();
    match &r {
        Ok(()) => state::log("выключено"),
        Err(e) => state::log(&format!("выключить не вышло: {e}")),
    }
    r
}

/// Сменить режим; если защита включена — сразу переставить правила.
pub fn set_mode(mode: Mode) -> Result<(), String> {
    let _g = lock();
    let old = state::mode();
    state::set_mode(mode)?;
    if state::is_on() {
        let plan = desired();
        match apply_plan(&plan) {
            Ok(n) => {
                state::log(&format!("режим: {}, правила переставлены: {n}, {}", mode.code(), describe(&plan)));
                set_applied(Some(plan));
            }
            Err(e) => {
                // Правила не встали — действуют прежние. Возвращаем прежний
                // режим и в настройки, иначе окно показывало бы не то, что
                // на самом деле работает.
                let _ = state::set_mode(old);
                state::log(&format!("режим {} не включился: {e}", mode.code()));
                return Err(e);
            }
        }
    } else {
        state::log(&format!("режим: {}", mode.code()));
    }
    Ok(())
}

pub fn status() -> Status {
    if state::is_on() && wfp::present() {
        Status::On
    } else {
        Status::Off
    }
}

/// Ответ службы на одну команду.
pub fn handle(cmd: &str) -> String {
    let cmd = cmd.trim();
    if let Some(m) = cmd.strip_prefix("mode ") {
        return match Mode::parse(m) {
            Some(mode) => match set_mode(mode) {
                Ok(()) => format!("mode {}", mode.code()),
                Err(e) => format!("err {e}"),
            },
            None => "err режим: claude (только ИИ) или all".into(),
        };
    }
    match cmd {
        "on" => match turn_on() {
            Ok(_) => "on".into(),
            Err(e) => format!("err {e}"),
        },
        "off" => match turn_off() {
            Ok(()) => "off".into(),
            Err(e) => format!("err {e}"),
        },
        "status" => match status() {
            Status::On => "on".into(),
            Status::Off => "off".into(),
        },
        other => format!("err неизвестная команда: {other}"),
    }
}

/// Спросить службу. `None` — служба не отвечает (не установлена или остановлена).
pub fn call(cmd: &str, timeout_ms: u32) -> Option<String> {
    let name = wide(PIPE);
    let mut out = vec![0u8; 4096];
    let mut read = 0u32;
    // SAFETY: буферы живы до конца вызова.
    let ok = unsafe {
        CallNamedPipeW(
            name.as_ptr(),
            cmd.as_ptr() as *const _,
            cmd.len() as u32,
            out.as_mut_ptr() as *mut _,
            out.len() as u32,
            &mut read,
            timeout_ms,
        )
    } != 0;
    ok.then(|| String::from_utf8_lossy(&out[..read as usize]).into_owned())
}

/// Обслуживать канал, пока жив процесс (для службы).
pub fn serve() {
    let name = wide(PIPE);
    let sddl = wide(PIPE_SDDL);
    let mut sd: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: строка с нулём; дескриптор живёт до конца процесса.
    let ok = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, std::ptr::null_mut()) };
    if ok == 0 {
        state::log("канал: не удалось задать права");
        return;
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    loop {
        // SAFETY: имя и права живы.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                &sa,
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            state::log(&format!("канал не создался: {}", unsafe { GetLastError() }));
            std::thread::sleep(std::time::Duration::from_secs(2));
            continue;
        }
        // SAFETY: ручка открыта; ждём клиента.
        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if connected {
            let mut buf = vec![0u8; 512];
            let mut read = 0u32;
            // SAFETY: буфер наш.
            let ok = unsafe { ReadFile(pipe, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut()) } != 0;
            if ok {
                let cmd = String::from_utf8_lossy(&buf[..read as usize]).into_owned();
                let answer = handle(&cmd);
                let mut written = 0u32;
                // SAFETY: ответ жив до конца вызова.
                unsafe {
                    WriteFile(pipe, answer.as_ptr(), answer.len() as u32, &mut written, std::ptr::null_mut());
                    FlushFileBuffers(pipe);
                }
            }
            // SAFETY: ручка открыта.
            unsafe { DisconnectNamedPipe(pipe) };
        }
        // SAFETY: ручка открыта выше.
        unsafe { CloseHandle(pipe) };
    }
}
