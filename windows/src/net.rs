//! Работает ли VPN: основной путь в интернет идёт через туннельный адаптер.
//!
//! Спрашиваем у Windows, через какой адаптер она отправила бы пакет на
//! 1.1.1.1. Если это туннель (wintun — тип 53) и он поднят, значит VPN
//! включён. Это то же, что `route get default` в Мак-версии.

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
