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

use crate::{incy, state, wfp, wide};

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

/// С каким набором программ правила поставлены сейчас (для проверок службы).
pub static APPLIED: std::sync::Mutex<Option<Vec<std::path::PathBuf>>> = std::sync::Mutex::new(None);

pub fn set_applied(apps: Option<Vec<std::path::PathBuf>>) {
    *APPLIED.lock().unwrap_or_else(|p| p.into_inner()) = apps;
}

pub fn applied() -> Option<Vec<std::path::PathBuf>> {
    APPLIED.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Включить: запоминаем «включено» и ставим правила.
pub fn turn_on() -> Result<usize, String> {
    let _g = lock();
    state::set_on(true)?;
    let apps = incy::allowed_apps();
    match wfp::apply(&apps) {
        Ok(n) => {
            state::log(&format!("включено: {n} правил, напрямую: {}", list(&apps)));
            set_applied(Some(apps));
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

pub fn status() -> Status {
    if state::is_on() && wfp::present() {
        Status::On
    } else {
        Status::Off
    }
}

pub fn list(apps: &[std::path::PathBuf]) -> String {
    if apps.is_empty() {
        return "ядро incy не найдено".into();
    }
    apps.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
}

/// Ответ службы на одно слово.
pub fn handle(cmd: &str) -> String {
    match cmd.trim() {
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
        "apps" => list(&incy::allowed_apps()),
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
