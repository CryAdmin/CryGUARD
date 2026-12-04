//! Режим «только ИИ»: что закрыть без VPN.
//!
//! Главное — **адреса сервисов**, для любой программы:
//! - сети Anthropic (Claude) — постоянные, AS399358;
//! - адреса ChatGPT / Codex и GitHub Copilot — у них адреса облачные и
//!   меняются, поэтому служба раз в 5 минут узнаёт их по именам (dns.rs)
//!   и копит в `resolved.txt`.
//!
//! Так без VPN не работают ни приложения, ни VS Code с расширениями, ни
//! Claude Code и Codex в терминале, ни сайты в браузере. Остальной интернет
//! (и сам VS Code — обновления, расширения) работает как обычно.
//!
//! Плюс программы Claude целиком — у них и служебные запросы идут не только
//! на адреса Anthropic:
//! - Claude для Windows (MSIX) —
//!   `C:\Program Files\WindowsApps\Claude_<версия>_x64__pzs8sxrjxfjjc\app\claude.exe`
//!   и служебные .exe рядом. Папка меняется с каждой версией — служба
//!   пересматривает её каждые 5 секунд;
//! - старый установщик — `%LOCALAPPDATA%\AnthropicClaude\app-<версия>\claude.exe`;
//! - Claude Code — `%USERPROFILE%\.local\bin\claude.exe`, встроенный в
//!   приложение — в его папке данных, в VS Code — в расширении
//!   `anthropic.claude-code-*`;
//! - любой запущенный `claude.exe`;
//! - строки из `protect.txt`.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{dns, incy, state};

/// Сети Anthropic, IPv4: (адрес, маска). Источники:
/// https://platform.claude.com/docs/en/api/ip-addresses и маршруты AS399358
/// (RPKI и RADB: 209.249.57.0/24, 38.46.212.0/24, 38.84.152.0/24).
pub const ANTHROPIC_V4: [(u32, u32); 6] = [
    (0xA04F_6800, 0xFFFF_F800), // 160.79.104.0/21
    (0x993D_D000, 0xFFFF_F000), // 153.61.208.0/20
    (0x993D_E000, 0xFFFF_FC00), // 153.61.224.0/22
    (0xD1F9_3900, 0xFFFF_FF00), // 209.249.57.0/24
    (0x262E_D400, 0xFFFF_FF00), // 38.46.212.0/24
    (0x2654_9800, 0xFFFF_FF00), // 38.84.152.0/24
];

/// Сети Anthropic, IPv6: 2607:6bc0::/32.
pub const ANTHROPIC_V6: [([u8; 16], u8); 1] = [([0x26, 0x07, 0x6B, 0xC0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 32)];

/// Имена, чьи адреса закрываем без VPN.
pub const DOMAINS: [&str; 21] = [
    "claude.ai",
    "claude.com",
    "api.anthropic.com",
    "anthropic.com",
    "console.anthropic.com",
    "platform.claude.com",
    "statsig.anthropic.com",
    "mcp-proxy.anthropic.com",
    "api.openai.com",
    "openai.com",
    "chatgpt.com",
    "chat.openai.com",
    "auth.openai.com",
    "auth0.openai.com",
    "ab.chatgpt.com",
    "ws.chatgpt.com",
    "cdn.oaistatic.com",
    "files.oaiusercontent.com",
    "api.githubcopilot.com",
    "api.individual.githubcopilot.com",
    "copilot-proxy.githubusercontent.com",
];

/// Больше стольких накопленных адресов — начинаем список заново.
const MAX_RESOLVED: usize = 1500;

fn resolved_file() -> PathBuf {
    state::dir().join("resolved.txt")
}

/// Накопленные адреса сервисов (по порядку, без повторов).
pub fn resolved() -> Vec<IpAddr> {
    let Ok(text) = std::fs::read_to_string(resolved_file()) else { return Vec::new() };
    let mut v: Vec<IpAddr> = text.lines().filter_map(|l| l.trim().parse().ok()).filter(dns::usable).collect();
    v.sort();
    v.dedup();
    v
}

/// Узнать адреса заново и добавить к накопленным. `None` — ни один сервер
/// не ответил (нет сети), список не трогаем.
pub fn refresh() -> Option<usize> {
    let mut fresh = dns::resolve(&DOMAINS, Duration::from_secs(3));
    // И у системного DNS: если 1.1.1.1 и 8.8.8.8 недоступны (их режут
    // провайдер или сеть), браузер всё равно найдёт ChatGPT через него.
    // Подставные адреса VPN-клиентов (198.18.x) отсеет `usable`.
    fresh.extend(dns::resolve_system(&DOMAINS, Duration::from_secs(3)));
    fresh.sort();
    fresh.dedup();
    if fresh.is_empty() {
        return None;
    }
    // Копим, а не заменяем: облачные адреса крутятся, и программа могла
    // запомнить вчерашний.
    let mut all = resolved();
    all.extend(fresh.iter().copied());
    all.sort();
    all.dedup();
    if all.len() > MAX_RESOLVED {
        all = fresh;
    }
    let text: String = all.iter().map(|ip| format!("{ip}\n")).collect();
    let tmp = state::dir().join("resolved.tmp");
    std::fs::write(&tmp, text).ok()?;
    std::fs::rename(&tmp, resolved_file()).ok()?;
    Some(all.len())
}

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
        for ext in [".vscode", ".vscode-insiders", ".cursor", ".windsurf"] {
            for d in subdirs(&home.join(ext).join("extensions"), "anthropic.claude-code") {
                exes(&d, 5, &mut all);
            }
        }
    }

    all.extend(incy::running("claude.exe"));
    all.extend(state::protect_list());
    crate::normalize(all)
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
        assert!(inside(ip(209, 249, 57, 7)));
        assert!(inside(ip(38, 46, 212, 200)));
        assert!(inside(ip(38, 84, 152, 1)));
        assert!(!inside(ip(38, 84, 153, 1)));
        assert!(!inside(ip(1, 1, 1, 1)));
        for &(net, mask) in &ANTHROPIC_V4 {
            assert_eq!(net & mask, net, "адрес сети не выровнен по маске");
        }
    }

    #[test]
    fn domains_valid() {
        for d in DOMAINS {
            assert!(d.split('.').all(|l| !l.is_empty() && l.is_ascii()), "{d}");
        }
    }
}
