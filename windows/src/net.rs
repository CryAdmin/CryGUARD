//! Работает ли VPN: основной путь в интернет идёт через туннельный адаптер.
//!
//! Спрашиваем у Windows, через какой адаптер она отправила бы пакет на
//! 1.1.1.1. Если это туннель (wintun — тип 53) и он поднят, значит VPN
//! включён. Это то же, что `route get default` в Мак-версии.
//!
//! Многие клиенты (incy, Happ, v2rayN…) умеют и без туннеля — системным
//! прокси на этой же машине. Тогда приложения и браузер идут через VPN,
//! а Claude Code и Codex в терминале — нет (системный прокси они не берут).

use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestInterfaceEx, GetIfEntry2, MIB_IF_ROW2};
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR, SOCKADDR_IN};

use crate::from_wide;

const IF_TYPE_TUNNEL: u32 = 53;
const IF_OPER_STATUS_UP: i32 = 1;

/// Имя адаптера, через который сейчас идёт интернет, и туннель ли он.
pub fn default_route() -> Option<(String, bool)> {
    // SAFETY: обнуление — допустимое начальное состояние адреса.
    let mut sa: SOCKADDR_IN = unsafe { std::mem::zeroed() };
    sa.sin_family = AF_INET;
    sa.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
    let mut index = 0u32;
    // SAFETY: адрес и результат — наши переменные.
    let code = unsafe { GetBestInterfaceEx(&sa as *const SOCKADDR_IN as *const SOCKADDR, &mut index) };
    if code != 0 {
        return None;
    }
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceIndex = index;
    // SAFETY: строка наша, индекс заполнен.
    if unsafe { GetIfEntry2(&mut row) } != 0 {
        return None;
    }
    let up = row.OperStatus as i32 == IF_OPER_STATUS_UP;
    Some((from_wide(&row.Alias), up && row.Type == IF_TYPE_TUNNEL))
}

pub fn vpn_up() -> bool {
    default_route().is_some_and(|(_, tunnel)| tunnel)
}

/// Включён системный прокси на этой же машине (так работает VPN-клиент без
/// туннеля). Смотрим настройки текущего пользователя.
pub fn local_proxy() -> bool {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    if crate::incy::reg_dword(HKEY_CURRENT_USER, KEY, "ProxyEnable") != Some(1) {
        return false;
    }
    let server = crate::incy::reg_string(HKEY_CURRENT_USER, KEY, "ProxyServer").unwrap_or_default();
    // Клиент мог закрыться и не убрать за собой настройку — проверяем, что
    // прокси правда слушает.
    local_proxy_port(&server).is_some_and(|port| {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(300)).is_ok()
    })
}

/// Порт локального прокси из `ProxyServer`: `127.0.0.1:10809` или
/// `http=127.0.0.1:10809;https=127.0.0.1:10809`.
fn local_proxy_port(server: &str) -> Option<u16> {
    server.split(';').find_map(|part| {
        let addr = part.rsplit('=').next()?.trim().to_lowercase();
        let addr = addr.strip_prefix("http://").unwrap_or(&addr);
        let (host, port) = addr.rsplit_once(':')?;
        matches!(host, "127.0.0.1" | "localhost").then(|| port.trim_end_matches('/').parse().ok())?
    })
}

#[cfg(test)]
mod tests {
    use super::local_proxy_port;

    #[test]
    fn proxy_port() {
        assert_eq!(local_proxy_port("127.0.0.1:10809"), Some(10809));
        assert_eq!(local_proxy_port("http=127.0.0.1:2080;https=127.0.0.1:2080"), Some(2080));
        assert_eq!(local_proxy_port("localhost:7890"), Some(7890));
        assert_eq!(local_proxy_port("proxy.corp:8080"), None);
        assert_eq!(local_proxy_port(""), None);
    }
}
