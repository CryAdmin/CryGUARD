//! CryVPN Guard AI для Windows (CryGUARD) — ИИ-сервисы только через VPN.
//!
//! Общий код двух программ: окна `CryVpn_Guard_AI.exe` и службы/команд
//! `cryguard-ctl.exe`.

#![cfg(windows)]

pub mod ai;
pub mod clients;
pub mod dns;
pub mod incy;
pub mod ipc;
pub mod net;
pub mod state;
pub mod update;
pub mod wfp;

/// Строка для Windows: UTF-16 с нулём в конце.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Только существующие файлы, полные пути, без повторов (без учёта регистра)
/// и в одном порядке — чтобы наборы можно было сравнивать между проверками.
pub fn normalize(all: Vec<std::path::PathBuf>) -> Vec<std::path::PathBuf> {
    let mut out: Vec<std::path::PathBuf> = Vec::new();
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

fn strip_verbatim(p: std::path::PathBuf) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => std::path::PathBuf::from(rest),
        _ => p,
    }
}

/// Обратно из UTF-16 до первого нуля.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
