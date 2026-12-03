//! Где лежит ядро VPN-клиента incy и что ещё пустить напрямую.
//!
//! Ядро incy на Windows — `incy-worker.exe` (с `incycore.dll`). Его ставит
//! служба `IncyTunnel` («INCY Tunnel», от LocalSystem), а папку установки
//! incy пишет в `HKLM\SOFTWARE\INCY\InstallDir`. Портативная версия может
//! лежать где угодно — её находим по запущенному процессу.
//!
//! Правило в сетевом экране привязано к пути .exe, поэтому служба
//! перепроверяет пути каждые несколько секунд и переставляет правила, если
//! incy обновился или переехал.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;

use crate::{from_wide, state, wide};

pub const WORKER: &str = "incy-worker.exe";

/// Все пути, которым можно в интернет напрямую: ядро incy (где бы оно ни
/// было) и строки из allow.txt. Только существующие файлы, без повторов,
/// в одном порядке — чтобы сравнивать наборы между проверками.
pub fn allowed_apps() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    all.extend(worker_paths());
    all.extend(state::allow_list());
    let mut out: Vec<PathBuf> = Vec::new();
    for p in all {
        if !p.is_file() {
            continue;
        }
        let p = std::fs::canonicalize(&p).map(strip_verbatim).unwrap_or(p);
        let key = p.to_string_lossy().to_lowercase();
        if !out.iter().any(|q| q.to_string_lossy().to_lowercase() == key) {
            out.push(p);
        }
    }
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

/// Где может быть incy-worker.exe.
pub fn worker_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    // Служба incy: её ImagePath — это и есть ядро.
    if let Some(img) = reg_string(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\IncyTunnel", "ImagePath") {
        if let Some(p) = exe_from_command_line(&img) {
            v.push(p);
        }
    }
    // Папка установки.
    for key in [r"SOFTWARE\INCY", r"SOFTWARE\WOW6432Node\INCY"] {
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Some(dir) = reg_string(root, key, "InstallDir") {
                v.extend(worker_in(Path::new(&dir)));
            }
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        v.extend(worker_in(&Path::new(&pf).join("INCY")));
    }
    // Запущенные копии (в том числе портативная версия).
    v.extend(running(WORKER));
    v
}

fn worker_in(dir: &Path) -> [PathBuf; 2] {
    [dir.join(r"app\resources\bin").join(WORKER), dir.join(WORKER)]
}

/// Папка, где установлен incy (для кнопки «Открыть incy»).
pub fn incy_exe() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        if let Some(d) = reg_string(root, r"SOFTWARE\INCY", "InstallDir") {
            dirs.push(PathBuf::from(d));
        }
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        dirs.push(Path::new(&pf).join("INCY"));
    }
    if let Some(la) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(Path::new(&la).join(r"Programs\INCY"));
    }
    let found = dirs.into_iter().map(|d| d.join("incy.exe")).find(|p| p.is_file());
    found.or_else(|| running("incy.exe").into_iter().next())
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => p,
    }
}

/// Путь к .exe из командной строки службы: `"C:\...\x.exe" --service`.
pub fn exe_from_command_line(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    let path = if let Some(rest) = cmd.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        let lower = cmd.to_lowercase();
        let end = lower.find(".exe").map(|i| i + 4).unwrap_or(cmd.len());
        &cmd[..end]
    };
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Строка из реестра (REG_SZ или REG_EXPAND_SZ — с раскрытыми %переменными%).
fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let k = wide(key);
    let v = wide(value);
    let mut size: u32 = 0;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    // SAFETY: строки с нулём; сначала узнаём размер.
    let code = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) };
    if code != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize / 2) + 2];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: буфер нужного размера.
    let code = unsafe {
        RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
    };
    (code == 0).then(|| from_wide(&buf)).filter(|s| !s.is_empty())
}

/// Полные пути запущенных процессов с таким именем.
pub fn running(exe_name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // SAFETY: снимок процессов закрываем в конце.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return out;
    }
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: снимок открыт, структура нашего размера.
    let mut ok = unsafe { Process32FirstW(snap, &mut pe) } != 0;
    while ok {
        if from_wide(&pe.szExeFile).eq_ignore_ascii_case(exe_name) {
            if let Some(p) = process_path(pe.th32ProcessID) {
                out.push(p);
            }
        }
        // SAFETY: то же.
        ok = unsafe { Process32NextW(snap, &mut pe) } != 0;
    }
    // SAFETY: снимок открыт выше.
    unsafe { CloseHandle(snap) };
    out
}

fn process_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: обычный вызов; ручку закрываем ниже.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: буфер и длина согласованы.
    let ok = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } != 0;
    // SAFETY: ручка открыта выше.
    unsafe { CloseHandle(h) };
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line() {
        assert_eq!(
            exe_from_command_line(r#""C:\Program Files\INCY\app\resources\bin\incy-worker.exe" --service"#),
            Some(PathBuf::from(r"C:\Program Files\INCY\app\resources\bin\incy-worker.exe"))
        );
        assert_eq!(
            exe_from_command_line(r"C:\INCY\incy-worker.exe --service"),
            Some(PathBuf::from(r"C:\INCY\incy-worker.exe"))
        );
    }
}
