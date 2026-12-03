//! Состояние на диске: `C:\ProgramData\CryGUARD`.
//!
//! - `on` — защита включена (есть файл — включена). Служба смотрит на него
//!   каждые несколько секунд, поэтому выключить защиту надёжно можно, только
//!   удалив его: иначе служба поставит правила снова.
//! - `allow.txt` — дополнительные программы, которым можно мимо VPN, по одной
//!   на строку (полный путь к .exe). Строки с `#` — комментарии.
//! - `log.txt` — короткий журнал службы.
//!
//! Права на папку ставит установщик: менять может только SYSTEM и
//! администраторы, остальные — читать.

use std::io::Write;
use std::path::PathBuf;

pub fn dir() -> PathBuf {
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("CryGUARD")
}

fn on_file() -> PathBuf {
    dir().join("on")
}

pub fn is_on() -> bool {
    on_file().is_file()
}

pub fn set_on(on: bool) -> Result<(), String> {
    let f = on_file();
    if on {
        std::fs::create_dir_all(dir()).map_err(|e| format!("папка {}: {e}", dir().display()))?;
        std::fs::write(&f, b"1").map_err(|e| format!("{}: {e}", f.display()))
    } else {
        match std::fs::remove_file(&f) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("{}: {e}", f.display())),
        }
    }
}

pub fn allow_list() -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(dir().join("allow.txt")) else { return Vec::new() };
    text.lines()
        .map(|l| l.trim().trim_matches('"').trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(PathBuf::from)
        .collect()
}

/// Строка в журнал. Журнал больше 256 КБ — начинаем заново.
pub fn log(msg: &str) {
    let path = dir().join("log.txt");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::rename(&path, dir().join("log.old.txt"));
    }
    let fresh = !path.exists();
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    if fresh {
        // Метка UTF-8: без неё PowerShell 5 показывает кириллицу кракозябрами.
        let _ = f.write_all("\u{FEFF}".as_bytes());
    }
    let _ = writeln!(f, "{} {msg}", now());
}

fn now() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: GetLocalTime только заполняет структуру.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
