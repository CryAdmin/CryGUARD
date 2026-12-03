//! Режим «только Claude и VS Code»: какие программы не пускать в интернет
//! без VPN и какие адреса закрыть для всех.
//!
//! Программы Claude на Windows:
//! - Claude для Windows из Microsoft Store / установщика MSIX —
//!   `C:\Program Files\WindowsApps\Claude_<версия>_x64__pzs8sxrjxfjjc\app\claude.exe`
//!   и служебные .exe рядом (cowork-svc, claude-ssh-*, chrome-native-host…).
//!   Папка меняется с каждой версией — служба пересматривает её каждые 5 секунд;
//! - старый установщик — `%LOCALAPPDATA%\AnthropicClaude\app-<версия>\claude.exe`;
//! - Claude Code — `%USERPROFILE%\.local\bin\claude.exe`, а встроенный в
//!   приложение — в его папке данных (`%APPDATA%\Claude`, у MSIX —
//!   `Packages\Claude_…\LocalCache\Roaming\Claude`);
//! - любой запущенный `claude.exe`;
//! - VS Code: `Code.exe` и `bin\code-tunnel.exe` (установка для пользователя
//!   `%LOCALAPPDATA%\Programs\Microsoft VS Code`, для всех —
//!   `C:\Program Files\Microsoft VS Code`, а также Insiders), любой запущенный
//!   `Code.exe`, программы расширения Claude Code (`.vscode\extensions\anthropic.claude-code-*`);
//! - строки из `protect.txt`.
//!
//! Плюс адреса Anthropic (claude.ai, claude.com, api.anthropic.com) — для
//! любой программы. Так без VPN не откроется и claude.ai в браузере, и
//! Claude Code, запущенный через node.

use std::path::{Path, PathBuf};

use crate::{incy, state};

/// Адреса Anthropic, IPv4: (адрес, маска). Диапазоны из
/// https://platform.claude.com/docs/en/api/ip-addresses — входящие
/// (160.79.104.0/23, 153.61.224.0/22) и исходящие (160.79.104.0/21,
/// 153.61.208.0/20). 153.61.224.0/22 в 153.61.208.0/20 не входит.
pub const ANTHROPIC_V4: [(u32, u32); 3] = [
    (0xA04F_6800, 0xFFFF_F800), // 160.79.104.0/21
    (0x993D_D000, 0xFFFF_F000), // 153.61.208.0/20
    (0x993D_E000, 0xFFFF_FC00), // 153.61.224.0/22
];

/// Адреса Anthropic, IPv6: 2607:6bc0::/48.
pub const ANTHROPIC_V6: [([u8; 16], u8); 1] = [([0x26, 0x07, 0x6B, 0xC0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 48)];

/// Сколько .exe собираем самое большее — защита от огромных папок.
const MAX_EXE: usize = 120;

/// Все программы Claude, найденные на этой машине, плюс protect.txt.
pub fn apps() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let pf = PathBuf::from(pf);
        for d in subdirs(&pf.join("WindowsApps"), "claude_") {
            exes(&d, 6, &mut all);
        }
        exes(&pf.join("Claude"), 4, &mut all);
        exes(&pf.join("AnthropicClaude"), 4, &mut all);
        for name in VSCODE_DIRS {
            vscode(&pf.join(name), &mut all);
        }
    }

    for home in user_homes() {
        let local = home.join(r"AppData\Local");
        exes(&local.join("AnthropicClaude"), 4, &mut all);
        exes(&local.join(r"Programs\Claude"), 4, &mut all);
        exes(&home.join(r"AppData\Roaming\Claude"), 5, &mut all);
        for pkg in subdirs(&local.join("Packages"), "claude_") {
            exes(&pkg.join(r"LocalCache\Roaming\Claude"), 5, &mut all);
        }
        all.push(home.join(r".local\bin\claude.exe"));
        for name in VSCODE_DIRS {
            vscode(&local.join("Programs").join(name), &mut all);
        }
        for ext in [".vscode", ".vscode-insiders"] {
            for d in subdirs(&home.join(ext).join("extensions"), "anthropic.claude-code") {
                exes(&d, 5, &mut all);
            }
        }
    }

    all.extend(incy::running("claude.exe"));
    all.extend(incy::running("Code.exe"));
    all.extend(incy::running("Code - Insiders.exe"));
    all.extend(state::protect_list());
    crate::normalize(all)
}

const VSCODE_DIRS: [&str; 2] = ["Microsoft VS Code", "Microsoft VS Code Insiders"];

/// Сам VS Code и его туннель (остальные .exe в папке в сеть не ходят).
fn vscode(dir: &Path, out: &mut Vec<PathBuf>) {
    for exe in ["Code.exe", "Code - Insiders.exe", r"bin\code-tunnel.exe", r"bin\code-tunnel-insiders.exe"] {
        out.push(dir.join(exe));
    }
}

/// Папки пользователей: C:\Users\* без служебных.
fn user_homes() -> Vec<PathBuf> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let users = PathBuf::from(format!(r"{drive}\Users"));
    let Ok(rd) = std::fs::read_dir(&users) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            !matches!(n.as_str(), "public" | "default" | "default user" | "all users" | "defaultapppool")
        })
        .map(|e| e.path())
        .collect()
}

/// Подпапки, чьё имя начинается с `prefix` (без учёта регистра).
fn subdirs(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with(prefix))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

/// Все .exe в папке и вложенных, не глубже `depth`.
fn exes(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_EXE {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            continue;
        }
        let p = e.path();
        if t.is_dir() {
            if depth > 0 {
                exes(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            out.push(p);
            if out.len() >= MAX_EXE {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anthropic_ranges() {
        let ip = |a: u8, b: u8, c: u8, d: u8| u32::from_be_bytes([a, b, c, d]);
        let inside = |x: u32| ANTHROPIC_V4.iter().any(|&(net, mask)| x & mask == net);
        assert!(inside(ip(160, 79, 104, 10))); // claude.ai, api.anthropic.com
        assert!(inside(ip(160, 79, 111, 255)));
        assert!(!inside(ip(160, 79, 112, 0)));
        assert!(inside(ip(153, 61, 224, 1)));
        assert!(inside(ip(153, 61, 227, 255)));
        assert!(!inside(ip(153, 61, 228, 0)));
        assert!(inside(ip(153, 61, 208, 0)));
        assert!(!inside(ip(153, 61, 207, 255)));
        assert!(!inside(ip(1, 1, 1, 1)));
        for &(net, mask) in &ANTHROPIC_V4 {
            assert_eq!(net & mask, net, "адрес сети не выровнен по маске");
        }
    }
}
