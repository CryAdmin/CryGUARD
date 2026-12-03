//! Состояние на диске: `C:\ProgramData\CryGUARD`.
//!
//! - `on` — защита включена (есть файл — включена). Служба смотрит на него
//!   каждые несколько секунд, поэтому выключить защиту надёжно можно, только
//!   удалив его: иначе служба поставит правила снова.
//! - `mode` — что блокировать без VPN: `claude` (по умолчанию — только ИИ:
//!   Claude, ChatGPT / Codex, Copilot) или `all` (весь интернет).
//! - `resolved.txt` — найденные адреса ChatGPT, Copilot и Claude (ai.rs).
//! - `protect.txt` — режим «только ИИ»: ещё программы, которым без VPN
//!   нельзя (полный путь к .exe, по одной на строку, `#` — комментарий).
//! - `allow.txt` — режим «весь интернет»: программы, которым можно мимо VPN.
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

/// Что блокировать, пока VPN не работает.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Только ИИ: адреса Claude, ChatGPT / Codex, Copilot и программы Claude.
    /// Остальное — как обычно. Код в файле — `claude` (так было с первой версии).
    Claude,
    /// Весь интернет, кроме ядра VPN и локальной сети.
    All,
}

impl Mode {
    pub fn code(self) -> &'static str {
        match self {
            Mode::Claude => "claude",
            Mode::All => "all",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim() {
            "claude" | "ai" => Some(Mode::Claude),
            "all" => Some(Mode::All),
            _ => None,
        }
    }
}

pub fn mode() -> Mode {
    std::fs::read_to_string(dir().join("mode")).ok().and_then(|s| Mode::parse(&s)).unwrap_or(Mode::Claude)
}

pub fn set_mode(m: Mode) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| format!("папка {}: {e}", dir().display()))?;
    let f = dir().join("mode");
    std::fs::write(&f, m.code()).map_err(|e| format!("{}: {e}", f.display()))
}

/// Режим «весь интернет»: кому можно напрямую.
pub fn allow_list() -> Vec<PathBuf> {
    list_file("allow.txt")
}

/// Режим «только ИИ»: кого ещё не пускать без VPN.
pub fn protect_list() -> Vec<PathBuf> {
    list_file("protect.txt")
}

fn list_file(name: &str) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(dir().join(name)) else { return Vec::new() };
    text.lines()
        .map(|l| l.trim_start_matches('\u{FEFF}').trim().trim_matches('"').trim())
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
