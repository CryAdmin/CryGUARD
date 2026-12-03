//! Какой VPN-клиент стоит на машине — для кнопки «Открыть …» в окне.
//!
//! Ищем ярлык в меню «Пуск» (общем и своём): так находится любой клиент,
//! куда бы его ни поставили. Порядок — наш CryVPN первым.

use std::path::{Path, PathBuf};

use crate::incy;

/// (как ищем в имени ярлыка, как показываем).
const KNOWN: [(&str, &str); 7] = [
    ("cryvpn", "CryVPN"),
    ("incy", "incy"),
    ("happ", "Happ"),
    ("hiddify", "Hiddify"),
    ("v2rayn", "v2rayN"),
    ("nekoray", "NekoRay"),
    ("throne", "Throne"),
];

pub struct Client {
    pub name: &'static str,
    /// Ярлык или .exe — открывается через ShellExecute.
    pub target: PathBuf,
}

/// Первый найденный клиент.
pub fn find() -> Option<Client> {
    let mut links = Vec::new();
    for base in [std::env::var_os("ProgramData"), std::env::var_os("APPDATA")].into_iter().flatten() {
        lnks(&Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"), 2, &mut links);
    }
    for (key, name) in KNOWN {
        let hit = links.iter().find(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            matches(&stem, key)
        });
        if let Some(p) = hit {
            return Some(Client { name, target: p.clone() });
        }
    }
    incy::incy_exe().map(|target| Client { name: "incy", target })
}

/// Имя ярлыка — это клиент `key`: «CryVPN», «Happ - Proxy Utility»…, но не
/// наш «CryVPN Guard AI» и не «Удалить …».
fn matches(stem: &str, key: &str) -> bool {
    if ["guard", "uninstall", "удал"].iter().any(|w| stem.contains(w)) {
        return false;
    }
    match stem.strip_prefix(key) {
        Some("") => true,
        Some(rest) => rest.starts_with([' ', '-', '_', '.', '(']),
        None => false,
    }
}

fn lnks(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(t) = e.file_type() else { continue };
        let p = e.path();
        if t.is_dir() {
            if depth > 0 {
                lnks(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn names() {
        assert!(matches("cryvpn", "cryvpn"));
        assert!(!matches("cryvpn guard ai", "cryvpn"));
        assert!(matches("happ - proxy utility", "happ"));
        assert!(!matches("happy new year", "happ"));
        assert!(!matches("uninstall happ", "happ"));
        assert!(matches("incy", "incy"));
    }
}
