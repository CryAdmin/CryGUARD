//! Правила в сетевом экране Windows (WFP — Windows Filtering Platform).
//!
//! Почему WFP, а не обычные правила Брандмауэра: у Брандмауэра разрешающее
//! правило любой программы (а их ставят многие установщики) перебивает
//! политику «блокировать исходящие», и такая программа уходила бы мимо VPN.
//! В WFP у нас свой подслой: запрет в нём действует, что бы ни разрешали
//! другие подслои, включая сам Брандмауэр.
//!
//! Фильтры **постоянные** (persistent): Windows хранит их сама, они
//! переживают перезагрузку и сон и действуют с момента запуска сетевого
//! экрана — ещё до входа в систему и до старта нашей службы. Служба только
//! следит, чтобы они были на месте и пропускали актуальный путь ядра incy.
//!
//! Режимов два (см. state::Mode).
//!
//! **Только ИИ** (по умолчанию). Остальной интернет не трогаем, а без VPN
//! закрываем (на выход, IPv4 и IPv6):
//! - адреса Anthropic, ChatGPT / Codex и Copilot (ai.rs) — для любой
//!   программы, в том числе браузера и VS Code;
//! - программы Claude целиком и программы из protect.txt.
//!
//! Через туннель (wintun — тип 53) и внутри машины им можно всё.
//!
//! **Весь интернет** — как Мак-версия. Что пропускаем (на выход и на вход,
//! IPv4 и IPv6):
//! - саму машину (loopback);
//! - всё, что идёт через туннельный адаптер — wintun и подобные
//!   (тип интерфейса 53, IF_TYPE_PROP_VIRTUAL); Wi-Fi (71) и кабель (6) — нет;
//! - ядро VPN-клиента (`incy-worker.exe`) и программы из allow.txt;
//! - локальную сеть: 10/8, 172.16/12, 192.168/16, 169.254/16, мультикаст,
//!   широковещательный; для IPv6 — fe80::/10, fc00::/7, ff00::/8;
//! - DHCP (68→67, для IPv6 546→547);
//! - DNS (удалённый порт 53) — чтобы ядро нашло свой сервер по имени.
//!
//! Всё остальное — запрет.
//!
//! У каждого фильтра свой заранее известный ключ: база + номер. Так снять
//! защиту можно и без этой программы — перебором ключей (emergency-off.ps1).

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::*;

use crate::ai::{ANTHROPIC_V4, ANTHROPIC_V6};
use crate::state::Mode;
use crate::wide;

/// Поставщик правил CryGUARD — под ним наши объекты видно в `netsh wfp show filters`.
pub const PROVIDER: GUID = GUID::from_u128(0x9c4e2f71_3a85_4b6d_8e17_c2a9f0d3b6e4);
/// Свой подслой: запрет в нём не перебить разрешениями из других подслоёв.
pub const SUBLAYER: GUID = GUID::from_u128(0x4b7d1e93_c26a_4f58_a3e0_7d915b2c8f46);
/// Ключ фильтра номер N — эта база плюс N (последние два байта).
pub const FILTER_BASE: u128 = 0x5f1c9a2e_7b3d_4c6a_9e81_2d4f6a8b0000;
/// Сколько ключей перебираем при снятии. Фильтров на деле 40–60.
pub const MAX_FILTERS: u16 = 512;

/// Тип интерфейса туннелей (wintun, Tailscale и т. п.): IF_TYPE_PROP_VIRTUAL.
const IF_TYPE_TUNNEL: u32 = 53;

const LAN_V4: [(u32, u32); 6] = [
    (0x0A00_0000, 0xFF00_0000), // 10.0.0.0/8
    (0xAC10_0000, 0xFFF0_0000), // 172.16.0.0/12
    (0xC0A8_0000, 0xFFFF_0000), // 192.168.0.0/16
    (0xA9FE_0000, 0xFFFF_0000), // 169.254.0.0/16
    (0xE000_0000, 0xF000_0000), // 224.0.0.0/4 — мультикаст
    (0xFFFF_FFFF, 0xFFFF_FFFF), // 255.255.255.255 — широковещательный
];

const LAN_V6: [([u8; 16], u8); 3] = [
    ([0xFE, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 10), // fe80::/10
    ([0xFC, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 7),     // fc00::/7
    ([0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 8),     // ff00::/8
];

const FWP_E_ALREADY_EXISTS: u32 = 0x8032_0009;
const FWP_E_FILTER_NOT_FOUND: u32 = 0x8032_0003;
const FWP_E_SUBLAYER_NOT_FOUND: u32 = 0x8032_0007;
const FWP_E_PROVIDER_NOT_FOUND: u32 = 0x8032_0005;
const FWP_E_IN_USE: u32 = 0x8032_0006;

pub fn filter_key(n: u16) -> GUID {
    GUID::from_u128(FILTER_BASE | n as u128)
}

fn err(what: &str, code: u32) -> String {
    match code {
        5 | 0x8007_0005 => format!("{what}: нет прав (нужен администратор или служба CryGUARD)"),
        _ => format!("{what}: код 0x{code:08X}"),
    }
}

/// Открытый сеанс с сетевым экраном. Не «динамический»: всё, что мы в нём
/// создаём, остаётся после закрытия.
struct Engine(HANDLE);

impl Engine {
    fn open() -> Result<Self, String> {
        let mut h: HANDLE = std::ptr::null_mut();
        // SAFETY: все указатели — на живые переменные; сеанс по умолчанию.
        let code = unsafe {
            FwpmEngineOpen0(
                std::ptr::null(),
                windows_sys::Win32::System::Rpc::RPC_C_AUTHN_WINNT,
                std::ptr::null(),
                std::ptr::null(),
                &mut h,
            )
        };
        if code != 0 {
            return Err(err("сетевой экран Windows не открылся", code));
        }
        Ok(Engine(h))
    }

    /// Всё внутри — одной сделкой: либо целиком, либо ничего.
    fn transaction<T>(&self, f: impl FnOnce(&Engine) -> Result<T, String>) -> Result<T, String> {
        // SAFETY: ручка открыта.
        let code = unsafe { FwpmTransactionBegin0(self.0, 0) };
        if code != 0 {
            return Err(err("сделка не началась", code));
        }
        match f(self) {
            Ok(v) => {
                // SAFETY: сделка открыта выше.
                let code = unsafe { FwpmTransactionCommit0(self.0) };
                if code != 0 {
                    return Err(err("сделка не прошла", code));
                }
                Ok(v)
            }
            Err(e) => {
                // SAFETY: сделка открыта выше.
                unsafe { FwpmTransactionAbort0(self.0) };
                Err(e)
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: ручка от FwpmEngineOpen0, закрывается один раз.
        unsafe { FwpmEngineClose0(self.0) };
    }
}

/// Стоят ли наши правила (по первому фильтру и подслою).
pub fn present() -> bool {
    let Ok(e) = Engine::open() else { return false };
    let key = filter_key(0);
    let mut f: *mut FWPM_FILTER0 = std::ptr::null_mut();
    // SAFETY: ключ и указатель живы; память отдаём системе ниже.
    let code = unsafe { FwpmFilterGetByKey0(e.0, &key, &mut f) };
    if code == 0 && !f.is_null() {
        // SAFETY: память выделена системой в FwpmFilterGetByKey0.
        unsafe { FwpmFreeMemory0(&mut f as *mut *mut FWPM_FILTER0 as *mut *mut core::ffi::c_void) };
        return true;
    }
    false
}

/// Поставить (или переставить) правила. `apps` — ядро VPN и программы,
/// которым можно напрямую. Возвращает число фильтров.
///
/// Старые фильтры снимаются и новые ставятся в одной сделке: между ними
/// нет ни мгновения без защиты.
/// В режиме «только ИИ» `apps` — программы, которым без VPN нельзя, `ips` —
/// найденные по именам адреса сервисов; в режиме «весь интернет» `apps` —
/// программы, которым можно напрямую, `ips` не нужны.
pub fn apply(mode: Mode, apps: &[PathBuf], ips: &[IpAddr]) -> Result<usize, String> {
    let e = Engine::open()?;
    e.transaction(|e| {
        ensure_provider_and_sublayer(e)?;
        delete_filters(e)?;
        match mode {
            Mode::Claude => add_ai_filters(e, apps, ips),
            Mode::All => add_filters(e, apps),
        }
    })
}

/// Снять правила полностью: фильтры, подслой, поставщика.
pub fn remove() -> Result<(), String> {
    let e = Engine::open()?;
    e.transaction(|e| {
        delete_filters(e)?;
        // SAFETY: ключи — константы.
        let code = unsafe { FwpmSubLayerDeleteByKey0(e.0, &SUBLAYER) };
        if code != 0 && code != FWP_E_SUBLAYER_NOT_FOUND {
            return Err(err("подслой не снялся", code));
        }
        // SAFETY: ключ — константа.
        let code = unsafe { FwpmProviderDeleteByKey0(e.0, &PROVIDER) };
        if code != 0 && code != FWP_E_PROVIDER_NOT_FOUND && code != FWP_E_IN_USE {
            return Err(err("поставщик не снялся", code));
        }
        Ok(())
    })
}

fn delete_filters(e: &Engine) -> Result<(), String> {
    for n in 0..MAX_FILTERS {
        let key = filter_key(n);
        // SAFETY: ключ жив до конца вызова.
        let code = unsafe { FwpmFilterDeleteByKey0(e.0, &key) };
        if code != 0 && code != FWP_E_FILTER_NOT_FOUND {
            return Err(err("старое правило не снялось", code));
        }
    }
    Ok(())
}

fn ensure_provider_and_sublayer(e: &Engine) -> Result<(), String> {
    let name = wide("CryGUARD");
    let descr = wide("Блокировка интернета без VPN");

    // SAFETY: обнуление — допустимое начальное состояние описаний.
    let mut p: FWPM_PROVIDER0 = unsafe { std::mem::zeroed() };
    p.providerKey = PROVIDER;
    p.displayData.name = name.as_ptr() as *mut u16;
    p.displayData.description = descr.as_ptr() as *mut u16;
    p.flags = FWPM_PROVIDER_FLAG_PERSISTENT;
    // SAFETY: описание живо до конца вызова.
    let code = unsafe { FwpmProviderAdd0(e.0, &p, std::ptr::null_mut()) };
    if code != 0 && code != FWP_E_ALREADY_EXISTS {
        return Err(err("поставщик правил не добавился", code));
    }

    let mut provider = PROVIDER;
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut s: FWPM_SUBLAYER0 = unsafe { std::mem::zeroed() };
    s.subLayerKey = SUBLAYER;
    s.displayData.name = name.as_ptr() as *mut u16;
    s.displayData.description = descr.as_ptr() as *mut u16;
    s.flags = FWPM_SUBLAYER_FLAG_PERSISTENT;
    s.providerKey = &mut provider;
    s.weight = 0xFFFF;
    // SAFETY: описание и всё, на что оно указывает, живы до конца вызова.
    let code = unsafe { FwpmSubLayerAdd0(e.0, &s, std::ptr::null_mut()) };
    if code != 0 && code != FWP_E_ALREADY_EXISTS {
        return Err(err("подслой не добавился", code));
    }
    Ok(())
}

/// Идентификатор программы для фильтра (по пути к .exe).
struct AppId(*mut FWP_BYTE_BLOB);

impl Drop for AppId {
    fn drop(&mut self) {
        // SAFETY: память выделила система в FwpmGetAppIdFromFileName0.
        unsafe { FwpmFreeMemory0(&mut self.0 as *mut *mut FWP_BYTE_BLOB as *mut *mut core::ffi::c_void) };
    }
}

fn app_id(path: &Path) -> Option<AppId> {
    let p = wide(&path.to_string_lossy());
    let mut blob: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
    // SAFETY: строка с нулём, указатель на результат — наш.
    let code = unsafe { FwpmGetAppIdFromFileName0(p.as_ptr(), &mut blob) };
    (code == 0 && !blob.is_null()).then_some(AppId(blob))
}

/// Значения условий указывают на данные — они должны жить, пока фильтр
/// добавляется.
#[derive(Default)]
struct Keep {
    v4: Vec<Box<FWP_V4_ADDR_AND_MASK>>,
    v6: Vec<Box<FWP_V6_ADDR_AND_MASK>>,
}

fn cond_u32(field: GUID, match_type: FWP_MATCH_TYPE, v: u32) -> FWPM_FILTER_CONDITION0 {
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
    c.fieldKey = field;
    c.matchType = match_type;
    c.conditionValue.r#type = FWP_UINT32;
    c.conditionValue.Anonymous.uint32 = v;
    c
}

fn cond_port(field: GUID, port: u16) -> FWPM_FILTER_CONDITION0 {
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
    c.fieldKey = field;
    c.matchType = FWP_MATCH_EQUAL;
    c.conditionValue.r#type = FWP_UINT16;
    c.conditionValue.Anonymous.uint16 = port;
    c
}

fn cond_app(blob: *mut FWP_BYTE_BLOB) -> FWPM_FILTER_CONDITION0 {
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
    c.fieldKey = FWPM_CONDITION_ALE_APP_ID;
    c.matchType = FWP_MATCH_EQUAL;
    c.conditionValue.r#type = FWP_BYTE_BLOB_TYPE;
    c.conditionValue.Anonymous.byteBlob = blob;
    c
}

fn cond_v4(field: GUID, (addr, mask): (u32, u32), keep: &mut Keep) -> FWPM_FILTER_CONDITION0 {
    keep.v4.push(Box::new(FWP_V4_ADDR_AND_MASK { addr, mask }));
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
    c.fieldKey = field;
    c.matchType = FWP_MATCH_EQUAL;
    c.conditionValue.r#type = FWP_V4_ADDR_MASK;
    c.conditionValue.Anonymous.v4AddrMask = &mut **keep.v4.last_mut().expect("только что положили");
    c
}

fn cond_v6(field: GUID, addr: [u8; 16], prefix: u8, keep: &mut Keep) -> FWPM_FILTER_CONDITION0 {
    keep.v6.push(Box::new(FWP_V6_ADDR_AND_MASK { addr, prefixLength: prefix }));
    // SAFETY: обнуление — допустимое начальное состояние.
    let mut c: FWPM_FILTER_CONDITION0 = unsafe { std::mem::zeroed() };
    c.fieldKey = field;
    c.matchType = FWP_MATCH_EQUAL;
    c.conditionValue.r#type = FWP_V6_ADDR_MASK;
    c.conditionValue.Anonymous.v6AddrMask = &mut **keep.v6.last_mut().expect("только что положили");
    c
}

/// Сколько адресов кладём в один фильтр (условия об одном поле — «или»).
const IPS_PER_FILTER: usize = 100;

/// Только ИИ: через туннель и внутри машины — можно, программам Claude и
/// адресам сервисов ИИ мимо туннеля — нельзя, остальным — всё как было.
fn add_ai_filters(e: &Engine, apps: &[PathBuf], ips: &[IpAddr]) -> Result<usize, String> {
    let ids: Vec<AppId> = apps.iter().filter_map(|p| app_id(p)).collect();
    let mut n: u16 = 0;
    for (layer, v6) in [(FWPM_LAYER_ALE_AUTH_CONNECT_V4, false), (FWPM_LAYER_ALE_AUTH_CONNECT_V6, true)] {
        let mut keep = Keep::default();
        let mut add = |weight: u8, permit: bool, conds: &[FWPM_FILTER_CONDITION0], what: &str| {
            add_filter(e, &mut n, layer, weight, permit, conds, what)
        };
        add(15, true, &[cond_u32(FWPM_CONDITION_FLAGS, FWP_MATCH_FLAGS_ALL_SET, FWP_CONDITION_FLAG_IS_LOOPBACK)], "loopback")?;
        add(14, true, &[cond_u32(FWPM_CONDITION_INTERFACE_TYPE, FWP_MATCH_EQUAL, IF_TYPE_TUNNEL)], "туннель VPN")?;
        for id in &ids {
            add(2, false, &[cond_app(id.0)], "Claude без VPN")?;
        }
        let anthropic: Vec<FWPM_FILTER_CONDITION0> = if v6 {
            ANTHROPIC_V6.iter().map(|&(a, p)| cond_v6(FWPM_CONDITION_IP_REMOTE_ADDRESS, a, p, &mut keep)).collect()
        } else {
            ANTHROPIC_V4.iter().map(|&net| cond_v4(FWPM_CONDITION_IP_REMOTE_ADDRESS, net, &mut keep)).collect()
        };
        add(2, false, &anthropic, "сети Anthropic без VPN")?;
        let found: Vec<IpAddr> = ips.iter().copied().filter(|ip| ip.is_ipv6() == v6).collect();
        for chunk in found.chunks(IPS_PER_FILTER) {
            let conds: Vec<FWPM_FILTER_CONDITION0> = chunk
                .iter()
                .map(|ip| match ip {
                    IpAddr::V4(a) => cond_v4(FWPM_CONDITION_IP_REMOTE_ADDRESS, (u32::from(*a), u32::MAX), &mut keep),
                    IpAddr::V6(a) => cond_v6(FWPM_CONDITION_IP_REMOTE_ADDRESS, a.octets(), 128, &mut keep),
                })
                .collect();
            add(2, false, &conds, "ChatGPT, Copilot и Claude без VPN")?;
        }
        drop(keep);
    }
    Ok(n as usize)
}

fn add_filters(e: &Engine, apps: &[PathBuf]) -> Result<usize, String> {
    let ids: Vec<AppId> = apps.iter().filter_map(|p| app_id(p)).collect();
    let mut n: u16 = 0;

    for (layer, v6, outbound) in [
        (FWPM_LAYER_ALE_AUTH_CONNECT_V4, false, true),
        (FWPM_LAYER_ALE_AUTH_CONNECT_V6, true, true),
        (FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V4, false, false),
        (FWPM_LAYER_ALE_AUTH_RECV_ACCEPT_V6, true, false),
    ] {
        let mut keep = Keep::default();
        let mut add = |weight: u8, permit: bool, conds: &[FWPM_FILTER_CONDITION0], what: &str| {
            add_filter(e, &mut n, layer, weight, permit, conds, what)
        };

        // 15: сама машина.
        add(15, true, &[cond_u32(FWPM_CONDITION_FLAGS, FWP_MATCH_FLAGS_ALL_SET, FWP_CONDITION_FLAG_IS_LOOPBACK)], "loopback")?;

        // 14: всё через туннельный адаптер (wintun) — это уже VPN.
        add(14, true, &[cond_u32(FWPM_CONDITION_INTERFACE_TYPE, FWP_MATCH_EQUAL, IF_TYPE_TUNNEL)], "туннель VPN")?;

        // 13: ядро VPN и программы из allow.txt.
        for id in &ids {
            add(13, true, &[cond_app(id.0)], "ядро VPN / allow.txt")?;
        }

        // 12: локальная сеть. Несколько условий об одном поле — это «или».
        let lan: Vec<FWPM_FILTER_CONDITION0> = if v6 {
            LAN_V6.iter().map(|&(a, p)| cond_v6(FWPM_CONDITION_IP_REMOTE_ADDRESS, a, p, &mut keep)).collect()
        } else {
            LAN_V4.iter().map(|&net| cond_v4(FWPM_CONDITION_IP_REMOTE_ADDRESS, net, &mut keep)).collect()
        };
        add(12, true, &lan, "локальная сеть")?;

        // 11: DHCP. Разные поля в одном фильтре — это «и».
        let (client, server) = if v6 { (546, 547) } else { (68, 67) };
        add(
            11,
            true,
            &[cond_port(FWPM_CONDITION_IP_LOCAL_PORT, client), cond_port(FWPM_CONDITION_IP_REMOTE_PORT, server)],
            "DHCP",
        )?;

        // 10: DNS наружу — чтобы ядро нашло сервер VPN по имени.
        if outbound {
            add(10, true, &[cond_port(FWPM_CONDITION_IP_REMOTE_PORT, 53)], "DNS")?;
        }

        // 0: остальное — нельзя.
        add(0, false, &[], "блокировать всё остальное")?;
        drop(keep);
    }
    Ok(n as usize)
}

fn add_filter(
    e: &Engine,
    n: &mut u16,
    layer: GUID,
    weight: u8,
    permit: bool,
    conds: &[FWPM_FILTER_CONDITION0],
    what: &str,
) -> Result<(), String> {
    if *n >= MAX_FILTERS {
        return Err("слишком много правил (программ в allow.txt или адресов)".into());
    }
    let name = wide(&format!("CryGUARD — {what}"));
    let mut conds = conds.to_vec();
    let mut provider = PROVIDER;
    // SAFETY: обнуление — допустимое начальное состояние фильтра.
    let mut f: FWPM_FILTER0 = unsafe { std::mem::zeroed() };
    f.filterKey = filter_key(*n);
    f.displayData.name = name.as_ptr() as *mut u16;
    f.flags = FWPM_FILTER_FLAG_PERSISTENT;
    f.providerKey = &mut provider;
    f.layerKey = layer;
    f.subLayerKey = SUBLAYER;
    f.weight.r#type = FWP_UINT8;
    f.weight.Anonymous.uint8 = weight;
    f.numFilterConditions = conds.len() as u32;
    f.filterCondition = if conds.is_empty() { std::ptr::null_mut() } else { conds.as_mut_ptr() };
    f.action.r#type = if permit { FWP_ACTION_PERMIT } else { FWP_ACTION_BLOCK };
    let mut id = 0u64;
    // SAFETY: фильтр и всё, на что он указывает, живы до конца вызова.
    let code = unsafe { FwpmFilterAdd0(e.0, &f, std::ptr::null_mut(), &mut id) };
    if code != 0 {
        return Err(err(&format!("правило «{what}» не добавилось"), code));
    }
    *n += 1;
    Ok(())
}
