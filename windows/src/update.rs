//! Обновление окном: узнать о новой версии и поставить её одной кнопкой.
//!
//! Каждый выпуск на GitHub несёт `version.json` — номер версии и SHA-256
//! установщика. Окно спрашивает его при запуске и раз в несколько часов;
//! есть версия новее — показывает зелёную плашку. По нажатию качает
//! установщик, сверяет сумму и запускает его тихо (`/SILENT /UPDATE=1`):
//! Windows спросит разрешения, установщик закроет окно, поставит новую
//! версию поверх и откроет окно снова.
//!
//! Качает системный `curl.exe` (есть в Windows 10 с 2018 года): так не нужно
//! тащить в программу свою реализацию HTTPS. Нет его — плашки просто не будет.

use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "https://github.com/CryAdmin/CryGUARD/releases";
const SETUP: &str = "CryVpn_Guard_AI.exe";

/// Эта версия.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub sha256: String,
}

/// Есть ли версия новее этой. `None` — нет, или спросить не вышло.
pub fn check() -> Option<Release> {
    latest().filter(|r| newer(&r.version, CURRENT))
}

/// Последний выпуск на GitHub, какой бы он ни был.
pub fn latest() -> Option<Release> {
    parse(&fetch_text(&format!("{REPO}/latest/download/version.json"))?)
}

/// Скачать установщик этой версии во временную папку и сверить сумму.
pub fn download(r: &Release) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("CryGUARD-update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("временная папка: {e}"))?;
    let file = dir.join(format!("CryVpn_Guard_AI-{}.exe", r.version));
    let _ = std::fs::remove_file(&file);
    let url = format!("{REPO}/download/v{}/{SETUP}", r.version);
    if !retry(|| curl(&url, Some(&file)).is_some_and(|o| o.status.success())) {
        let _ = std::fs::remove_file(&file);
        return Err("не удалось скачать обновление — проверь интернет и нажми ещё раз".into());
    }
    let data = std::fs::read(&file).map_err(|e| format!("файл обновления: {e}"))?;
    if hex(&sha256(&data)) != r.sha256.to_ascii_lowercase() {
        let _ = std::fs::remove_file(&file);
        return Err("файл обновления повреждён — попробуй ещё раз".into());
    }
    Ok(file)
}

fn fetch_text(url: &str) -> Option<String> {
    let mut text = None;
    retry(|| {
        text = curl(url, None).filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        text.is_some()
    });
    text
}

/// Три попытки с паузой. Под VPN имя github.com иногда не находится
/// секунду-другую (туннель переподключается, DNS не ответил) — из-за
/// этого не стоит показывать человеку ошибку.
fn retry(mut attempt: impl FnMut() -> bool) -> bool {
    for i in 0..3 {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
        if attempt() {
            return true;
        }
    }
    false
}

fn curl(url: &str, out: Option<&Path>) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut c = Command::new(Path::new(&root).join(r"System32\curl.exe"));
    // Только HTTPS, в том числе после перенаправлений GitHub.
    c.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15", "--max-time", "300"]);
    if let Some(p) = out {
        c.arg("-o").arg(p);
    }
    c.arg(url).creation_flags(NO_WINDOW).output().ok()
}

/// `{"version": "1.2.2", "sha256": "…"}` — без лишних зависимостей.
pub fn parse(text: &str) -> Option<Release> {
    let version = field(text, "version")?;
    let sha256 = field(text, "sha256")?;
    let ok_version = !version.is_empty() && version.split('.').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let ok_sum = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    (ok_version && ok_sum).then(|| Release { version: version.to_string(), sha256: sha256.to_ascii_lowercase() })
}

fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("\"{name}\"");
    let rest = &text[text.find(&key)? + key.len()..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(&rest[..rest.find('"')?])
}

/// `a` новее `b` (номера через точку).
pub fn newer(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut x, mut y) = (n(a), n(b));
    let len = x.len().max(y.len());
    x.resize(len, 0);
    y.resize(len, 0);
    x > y
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// SHA-256 (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
        0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
        0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
        0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_vectors() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha256(long)), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
        assert_eq!(hex(&sha256(&vec![b'a'; 1_000_000])), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn versions() {
        assert!(newer("1.2.2", "1.2.1"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2", "1.9"));
        assert!(!newer("1.2.1", "1.2.1"));
        assert!(!newer("1.2.0", "1.2.1"));
        assert!(!newer("1.2", "1.2.0"));
    }

    #[test]
    fn version_json() {
        let sum = "AB".repeat(32);
        let r = parse(&format!("{{\n  \"version\": \"1.2.2\",\n  \"sha256\": \"{sum}\"\n}}")).unwrap();
        assert_eq!(r, Release { version: "1.2.2".into(), sha256: "ab".repeat(32) });
        assert!(parse("{\"version\":\"1.2.2\"}").is_none());
        assert!(parse(&format!("{{\"version\":\"1.2.2; rm\",\"sha256\":\"{sum}\"}}")).is_none());
        assert!(parse("{\"version\":\"1.2.2\",\"sha256\":\"zz\"}").is_none());
    }
}
