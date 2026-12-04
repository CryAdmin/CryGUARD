//! Узнать настоящие адреса сервисов ИИ у 1.1.1.1 и 8.8.8.8 напрямую.
//!
//! Системный DNS под VPN часто отдаёт подставные адреса (198.18.x, 240.x),
//! а нам нужны те, куда программа пойдёт без VPN. Поэтому спрашиваем
//! публичные серверы сами, простыми UDP-запросами: все сразу, ответы ждём
//! не дольше пары секунд.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub const SERVERS: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(8, 8, 8, 8)];

const TYPE_A: u16 = 1;
const TYPE_AAAA: u16 = 28;

/// Адреса всех имён (A и AAAA) у всех серверов. Только настоящие
/// публичные адреса, без повторов, по порядку.
pub fn resolve(names: &[&str], timeout: Duration) -> Vec<IpAddr> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else { return Vec::new() };
    let mut queries: Vec<Vec<u8>> = Vec::new();
    for name in names {
        for t in [TYPE_A, TYPE_AAAA] {
            if let Some(q) = query(queries.len() as u16, name, t) {
                queries.push(q);
            }
        }
    }
    let mut sent = 0usize;
    for server in SERVERS {
        for q in &queries {
            if sock.send_to(q, (server, 53)).is_ok() {
                sent += 1;
            }
        }
    }
    let mut out: Vec<IpAddr> = Vec::new();
    let deadline = Instant::now() + timeout;
    let mut got = 0usize;
    let mut buf = [0u8; 1500];
    while got < sent {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || sock.set_read_timeout(Some(left)).is_err() {
            break;
        }
        let Ok((n, from)) = sock.recv_from(&mut buf) else { break };
        if !matches!(from, SocketAddr::V4(a) if a.port() == 53 && SERVERS.contains(a.ip())) {
            continue;
        }
        let Some((id, ips)) = parse(&buf[..n]) else { continue };
        if id as usize >= queries.len() {
            continue;
        }
        got += 1;
        out.extend(ips.into_iter().filter(usable));
    }
    out.sort();
    out.dedup();
    out
}

/// Адреса имён у системного DNS — все имена сразу, каждое в своём потоке,
/// ждём не дольше `timeout` (зависший запрос просто не попадёт в ответ).
pub fn resolve_system(names: &[&str], timeout: Duration) -> Vec<IpAddr> {
    use std::net::ToSocketAddrs;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<IpAddr>>();
    for name in names {
        let (tx, name) = (tx.clone(), name.to_string());
        std::thread::spawn(move || {
            let ips = (name.as_str(), 443).to_socket_addrs().map(|a| a.map(|s| s.ip()).collect()).unwrap_or_default();
            let _ = tx.send(ips);
        });
    }
    drop(tx);
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    for _ in names {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(ips) => out.extend(ips.into_iter().filter(usable)),
            Err(_) => break,
        }
    }
    out.sort();
    out.dedup();
    out
}

/// DNS-запрос: заголовок, одно имя, тип, класс IN.
fn query(id: u16, name: &str, qtype: u16) -> Option<Vec<u8>> {
    let mut q = Vec::with_capacity(32 + name.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00]); // RD — пусть сервер ищет сам
    q.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]); // 1 вопрос
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 || !label.is_ascii() {
            return None;
        }
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&[0, 1]);
    Some(q)
}

/// Номер запроса и адреса из ответа (A и AAAA; CNAME и прочее пропускаем).
fn parse(b: &[u8]) -> Option<(u16, Vec<IpAddr>)> {
    if b.len() < 12 || b[2] & 0x80 == 0 {
        return None;
    }
    let id = u16::from_be_bytes([b[0], b[1]]);
    let qd = u16::from_be_bytes([b[4], b[5]]);
    let an = u16::from_be_bytes([b[6], b[7]]);
    let mut p = 12;
    for _ in 0..qd {
        p = skip_name(b, p)? + 4;
    }
    let mut ips = Vec::new();
    for _ in 0..an {
        p = skip_name(b, p)?;
        let h = b.get(p..p + 10)?;
        let t = u16::from_be_bytes([h[0], h[1]]);
        let len = u16::from_be_bytes([h[8], h[9]]) as usize;
        p += 10;
        let data = b.get(p..p + len)?;
        match (t, len) {
            (TYPE_A, 4) => ips.push(IpAddr::V4(Ipv4Addr::new(data[0], data[1], data[2], data[3]))),
            (TYPE_AAAA, 16) => {
                let mut a = [0u8; 16];
                a.copy_from_slice(data);
                ips.push(IpAddr::V6(Ipv6Addr::from(a)));
            }
            _ => {}
        }
        p += len;
    }
    Some((id, ips))
}

/// Конец имени: метки или ссылка на уже встреченное имя (сжатие).
fn skip_name(b: &[u8], mut p: usize) -> Option<usize> {
    loop {
        let len = *b.get(p)? as usize;
        if len & 0xC0 == 0xC0 {
            return Some(p + 2);
        }
        if len == 0 {
            return Some(p + 1);
        }
        p += 1 + len;
    }
}

/// Только настоящие адреса в интернете: без локальных, служебных и
/// подставных (198.18/15 и 240/4 — их раздают VPN-клиенты под fake-ip).
pub fn usable(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, ..] = a.octets();
            !(a.is_private()
                || a.is_loopback()
                || a.is_link_local()
                || a.is_multicast()
                || a.is_broadcast()
                || a.is_unspecified()
                || x == 0
                || x >= 240
                || (x == 198 && (y & 0xFE) == 18)
                || (x == 100 && (y & 0xC0) == 64))
        }
        // Только глобальные одноадресные 2000::/3.
        IpAddr::V6(a) => a.segments()[0] & 0xE000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_bytes() {
        let q = query(7, "claude.ai", TYPE_A).unwrap();
        assert_eq!(&q[..2], &[0, 7]);
        assert_eq!(&q[12..], b"\x06claude\x02ai\x00\x00\x01\x00\x01");
        assert!(query(0, "bad..name", TYPE_A).is_none());
    }

    #[test]
    fn parse_answer() {
        // Ответ: вопрос claude.ai A, CNAME (сжатое имя) и два A.
        let mut r = vec![0, 7, 0x81, 0x80, 0, 1, 0, 3, 0, 0, 0, 0];
        r.extend_from_slice(b"\x06claude\x02ai\x00\x00\x01\x00\x01");
        r.extend_from_slice(&[0xC0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 4, 1, b'x', 0xC0, 12]);
        r.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 160, 79, 104, 10]);
        r.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 104, 18, 32, 47]);
        let (id, ips) = parse(&r).unwrap();
        assert_eq!(id, 7);
        assert_eq!(ips, vec!["160.79.104.10".parse::<IpAddr>().unwrap(), "104.18.32.47".parse().unwrap()]);
        // Обрезанный ответ — не падаем.
        assert!(parse(&r[..r.len() - 3]).is_none());
        // Запрос, а не ответ.
        assert!(parse(&query(1, "a.b", TYPE_A).unwrap()).is_none());
    }

    #[test]
    fn fake_addresses_dropped() {
        for bad in ["198.18.0.5", "198.19.255.1", "240.0.0.1", "10.1.1.1", "127.0.0.1", "100.100.1.1", "0.1.2.3", "fd00::1", "fe80::1", "::1"] {
            assert!(!usable(&bad.parse().unwrap()), "{bad}");
        }
        for good in ["160.79.104.10", "104.18.32.47", "198.20.0.1", "2606:4700::6810:202f"] {
            assert!(usable(&good.parse().unwrap()), "{good}");
        }
    }
}
