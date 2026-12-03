//! CryGUARD для Windows — блокировка интернета без VPN (kill switch).
//!
//! Общий код двух программ: окна `CryGUARD.exe` и службы/команд
//! `cryguard-ctl.exe`.

#![cfg(windows)]

pub mod incy;
pub mod ipc;
pub mod net;
pub mod state;
pub mod wfp;

/// Строка для Windows: UTF-16 с нулём в конце.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Обратно из UTF-16 до первого нуля.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
