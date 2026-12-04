//! CryVpn_Guard_AI.exe — окно «CryVPN Guard AI» и глаз в трее.
//!
//! По умолчанию без VPN закрывает только ИИ: Claude, ChatGPT / Codex и
//! Copilot (их адреса для любой программы и программы Claude), остальной
//! интернет не трогает. Режим «весь интернет» — `cryguard-ctl mode all`.
//!
//! Большая кнопка: зелёная «ВКЛЮЧЕНО» / красная «ВЫКЛЮЧЕНО». Глаз показывает
//! состояние: зелёный — ИИ идёт через VPN, красный — защита включена, а VPN
//! нет (ИИ закрыт), серый перечёркнутый — защита выключена. Сверху —
//! плашка нашего VPN-бота в Telegram; вышла новая версия — на её месте
//! зелёная плашка «Обновить» (см. update.rs).
//!
//! Права администратора окну не нужны: включает и выключает служба CryGUARD
//! (см. ipc.rs). Закрыл окно — глаз остаётся в трее; «Закрыть» в меню трея
//! закрывает только окно, защиту он не трогает.
//!
//! `CryVpn_Guard_AI.exe --tray` — запуститься свёрнутым в трей (так при входе в Windows).

#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(non_snake_case)]

#[cfg(not(windows))]
fn main() {
    eprintln!("CryGUARD для Windows собирается только под Windows");
}

#[cfg(windows)]
fn main() {
    win::main();
}

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use cryguard::state::{self, Mode};
    use cryguard::clients::{self, Client};
    use cryguard::update::{self, Release};
    use cryguard::{ai, ipc, net, wide};
    use windows_sys::core::PCWSTR;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const CLASS: &str = "CryGUARDWindow";
    const WM_TRAY: u32 = WM_APP + 1;
    const WM_SHOW: u32 = WM_APP + 2;
    /// Из фоновых потоков обновления: 0 — узнали о новой версии,
    /// 1 — установщик скачан (или не вышло).
    const WM_UPDATE: u32 = WM_APP + 3;
    const TIMER: usize = 1;
    const TIMER_UPDATE: usize = 2;
    /// Как часто спрашивать о новой версии.
    const UPDATE_EVERY_MS: u32 = 6 * 60 * 60 * 1000;
    /// Мышь ушла из окна (в windows-sys эта константа — в модуле Controls).
    const WM_MOUSELEAVE: u32 = 0x02A3;

    const NAME: &str = "CryVPN Guard AI";
    /// Бот VPN — через наш сервер: он считает нажатия и сразу отправляет
    /// в https://t.me/CryingVPN_bot (сам бот не наш, и кто пришёл из окна,
    /// иначе не узнать).
    const BOT_URL: &str = "https://kassa.cryvpn.top/go/cryguard";

    // Размеры в точках при 100% масштабе.
    const W: i32 = 380;
    const H: i32 = 590;
    const BTN_W: i32 = 230;
    const BTN_H: i32 = 160;
    const BTN_Y: i32 = 282;
    /// Плашка бота сверху: отступ по краям, верх, высота.
    const BAN_X: i32 = 16;
    const BAN_Y: i32 = 14;
    const BAN_H: i32 = 38;

    const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        r as u32 | (g as u32) << 8 | (b as u32) << 16
    }
    const BG: COLORREF = rgb(0x10, 0x14, 0x1C);
    const TEXT: COLORREF = rgb(0xF2, 0xF4, 0xF8);
    const MUTED: COLORREF = rgb(0x9A, 0xA3, 0xB2);
    const GREEN: COLORREF = rgb(0x1F, 0x9D, 0x55);
    const GREEN_HOVER: COLORREF = rgb(0x26, 0xB0, 0x61);
    const RED: COLORREF = rgb(0xD9, 0x3B, 0x3B);
    const RED_HOVER: COLORREF = rgb(0xE8, 0x4C, 0x4C);
    const GRAY: COLORREF = rgb(0x4B, 0x55, 0x63);
    const DOT_GREEN: COLORREF = rgb(0x34, 0xE6, 0x8C);
    const DOT_RED: COLORREF = rgb(0xF0, 0x4E, 0x4E);
    const FAINT: COLORREF = rgb(0x6E, 0x78, 0x89);
    const LINK: COLORREF = rgb(0x6C, 0xB6, 0xFF);
    const ERROR: COLORREF = rgb(0xFF, 0x7A, 0x7A);
    const BANNER: COLORREF = rgb(0x18, 0x1F, 0x2C);
    const BANNER_HOVER: COLORREF = rgb(0x1E, 0x28, 0x39);
    const TELEGRAM: COLORREF = rgb(0x2A, 0xAB, 0xEE);

    const ICON_ON: u16 = 2;
    const ICON_ALERT: u16 = 3;
    const ICON_OFF: u16 = 4;

    struct Ui {
        /// Включена ли защита. `None` — служба не отвечает.
        on: Option<bool>,
        vpn: bool,
        /// VPN-клиент работает системным прокси, без туннеля.
        proxy: bool,
        mode: Mode,
        /// Адреса ChatGPT и Copilot уже найдены (только для «только ИИ»).
        /// Пока нет — закрыт только Claude, и окно говорит об этом прямо.
        ai_ready: bool,
        /// Какой VPN-клиент открывать кнопкой.
        client: Option<Client>,
        error: Option<String>,
        busy: bool,
        hover: bool,
        hover_banner: bool,
        /// Вышла новая версия — её номер; плашка становится зелёной.
        update: Option<String>,
        update_step: Step,
        pressed: bool,
        tracking: bool,
        keyboard: bool,
        link: RECT,
        /// Когда окно последний раз появилось на экране. Нажатия сразу
        /// после этого не считаем: окно могло всплыть поверх, пока человек
        /// печатал, и его пробел или Enter переключили бы защиту.
        shown_at: Option<std::time::Instant>,
        tray_icon: u16,
        icons: HashMap<(u16, i32), HICON>,
    }

    impl Default for Ui {
        fn default() -> Self {
            Ui {
                on: None,
                vpn: false,
                proxy: false,
                mode: Mode::Claude,
                ai_ready: true,
                client: None,
                error: None,
                busy: false,
                hover: false,
                hover_banner: false,
                update: None,
                update_step: Step::Ready,
                pressed: false,
                tracking: false,
                keyboard: false,
                link: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                shown_at: None,
                tray_icon: 0,
                icons: HashMap::new(),
            }
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Step {
        Ready,
        Downloading,
        Failed,
    }

    /// Что принесли фоновые потоки (окно забирает по WM_UPDATE).
    static FOUND: std::sync::Mutex<Option<Release>> = std::sync::Mutex::new(None);
    static FETCHED: std::sync::Mutex<Option<Result<std::path::PathBuf, String>>> = std::sync::Mutex::new(None);

    thread_local! {
        static UI: RefCell<Ui> = RefCell::new(Ui::default());
        static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
        UI.with(|u| f(&mut u.borrow_mut()))
    }

    fn hinstance() -> HINSTANCE {
        // SAFETY: свой модуль.
        unsafe { GetModuleHandleW(std::ptr::null()) }
    }

    fn res(id: u16) -> PCWSTR {
        id as usize as PCWSTR
    }

    pub fn main() {
        let tray_only = std::env::args().any(|a| a == "--tray");
        let args: Vec<String> = std::env::args().collect();
        let snap_dir = args.iter().position(|a| a == "--snapshot").and_then(|i| args.get(i + 1).cloned());
        let class = wide(CLASS);

        // Одна копия: вторая просто показывает окно первой.
        if snap_dir.is_some() {
            return snapshot_main(&class, snap_dir.as_deref().unwrap_or("."));
        }
        let mutex_name = wide("Local\\CryGUARD-window");
        // SAFETY: имя с нулём; мьютекс живёт до конца процесса.
        unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
        // SAFETY: сразу после CreateMutexW.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: имя класса с нулём.
            let other = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
            if !other.is_null() && !tray_only {
                // SAFETY: окно другой копии.
                unsafe { PostMessageW(other, WM_SHOW, 0, 0) };
            }
            return;
        }

        let taskbar = wide("TaskbarCreated");
        // SAFETY: строка с нулём.
        TASKBAR_CREATED.with(|c| c.set(unsafe { RegisterWindowMessageW(taskbar.as_ptr()) }));

        let hi = hinstance();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hi,
            // SAFETY: иконка 1 вшита в .exe.
            hIcon: unsafe { LoadIconW(hi, res(1)) },
            // SAFETY: системный курсор.
            hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        // SAFETY: описание класса живо до конца вызова.
        unsafe { RegisterClassExW(&wc) };

        let title = wide(NAME);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        // SAFETY: класс зарегистрирован выше.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                W,
                H,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hi,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return;
        }
        // Тёмный заголовок окна (Windows 10 20H1+ и 11).
        let dark: i32 = 1;
        // SAFETY: окно наше, значение — 4 байта.
        unsafe { DwmSetWindowAttribute(hwnd, 20, &dark as *const i32 as *const _, 4) };
        fit_and_center(hwnd);

        refresh(hwnd, true);
        tray(hwnd, NIM_ADD);
        // SAFETY: окно наше.
        unsafe {
            SetTimer(hwnd, TIMER, 2000, None);
            SetTimer(hwnd, TIMER_UPDATE, UPDATE_EVERY_MS, None);
        }
        check_update(hwnd);
        if !tray_only {
            show(hwnd);
        }

        // SAFETY: обычный цикл сообщений.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    /// Скрытое окно только для `--snapshot` — без трея, мьютекса и показа.
    fn snapshot_main(class: &[u16], dir: &str) {
        let hi = hinstance();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hi,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        // SAFETY: описание класса живо до конца вызова; окно не показываем.
        let hwnd = unsafe {
            RegisterClassExW(&wc);
            CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED | WS_CAPTION, 0, 0, W, H, std::ptr::null_mut(), std::ptr::null_mut(), hi, std::ptr::null())
        };
        if hwnd.is_null() {
            return;
        }
        fit_and_center(hwnd);
        snapshot(hwnd, dir);
        // SAFETY: окно наше.
        unsafe { DestroyWindow(hwnd) };
    }

    fn dpi(hwnd: HWND) -> i32 {
        // SAFETY: окно наше.
        let d = unsafe { GetDpiForWindow(hwnd) } as i32;
        if d > 0 { d } else { 96 }
    }

    fn sc(hwnd: HWND, v: i32) -> i32 {
        v * dpi(hwnd) / 96
    }

    /// Размер окна под текущий масштаб экрана и по центру рабочей области.
    fn fit_and_center(hwnd: HWND) {
        let d = dpi(hwnd);
        let mut r = RECT { left: 0, top: 0, right: W * d / 96, bottom: H * d / 96 };
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        // SAFETY: прямоугольник наш.
        unsafe { AdjustWindowRectExForDpi(&mut r, style, 0, 0, d as u32) };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut work = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: SPI_GETWORKAREA заполняет RECT.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut RECT as *mut _, 0) };
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + ((work.bottom - work.top) - h) / 2;
        // SAFETY: окно наше.
        unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    fn show(hwnd: HWND) {
        with(|u| {
            u.shown_at = Some(std::time::Instant::now());
            u.keyboard = false;
            u.pressed = false;
            u.client = clients::find();
        });
        // SAFETY: окно наше.
        unsafe {
            ShowWindow(hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(hwnd);
        }
        refresh(hwnd, true);
    }

    /// Спросить службу и сеть; перерисовать, если что-то поменялось.
    fn refresh(hwnd: HWND, force: bool) {
        let on = match ipc::call("status", 1500).as_deref() {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        };
        let tunnel = net::vpn_up();
        let proxy = !tunnel && net::local_proxy();
        let vpn = tunnel || proxy;
        let mode = state::mode();
        let ai_ready = mode != Mode::Claude || !ai::resolved().is_empty();
        let changed = with(|u| {
            let c = u.on != on || u.vpn != vpn || u.proxy != proxy || u.mode != mode || u.ai_ready != ai_ready;
            u.ai_ready = ai_ready;
            u.on = on;
            u.vpn = vpn;
            u.proxy = proxy;
            u.mode = mode;
            c
        });
        if changed || force {
            tray(hwnd, NIM_MODIFY);
            // SAFETY: окно наше.
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
    }

    fn eye_id(on: Option<bool>, vpn: bool) -> u16 {
        match on {
            Some(true) if vpn => ICON_ON,
            Some(true) => ICON_ALERT,
            _ => ICON_OFF,
        }
    }

    fn icon(hwnd: HWND, id: u16, px: i32) -> HICON {
        if let Some(&h) = with(|u| u.icons.get(&(id, px)).copied()).as_ref() {
            return h;
        }
        let _ = hwnd;
        // SAFETY: иконка вшита в .exe; размер выбирает лучший кадр.
        let h = unsafe { LoadImageW(hinstance(), res(id), IMAGE_ICON, px, px, LR_DEFAULTCOLOR) } as HICON;
        with(|u| u.icons.insert((id, px), h));
        h
    }

    fn tooltip(on: Option<bool>, vpn: bool, mode: Mode) -> &'static str {
        match (on, mode) {
            (Some(true), Mode::Claude) if vpn => "CryVPN Guard AI: ИИ только через VPN",
            (Some(true), Mode::Claude) => "CryVPN Guard AI: VPN нет — ИИ закрыт",
            (Some(true), Mode::All) if vpn => "CryVPN Guard AI: интернет только через VPN",
            (Some(true), Mode::All) => "CryVPN Guard AI: VPN нет — интернета нет",
            (Some(false), _) => "CryVPN Guard AI: защита выключена",
            (None, _) => "CryVPN Guard AI: служба не отвечает",
        }
    }

    /// Пояснение под заголовком (переносится на вторую строку).
    fn subtitle(on: Option<bool>, vpn: bool, proxy: bool, mode: Mode, ai_ready: bool) -> &'static str {
        match (on, mode) {
            (Some(true), Mode::Claude) if !vpn && !ai_ready => "VPN нет — Claude закрыт.\nChatGPT и Copilot закрою, как найду их адреса",
            (Some(true), Mode::Claude) if proxy => "ИИ идёт через прокси VPN.\nДля терминала включи в клиенте TUN",
            (Some(true), Mode::Claude) if vpn => "ИИ работает только через VPN",
            (Some(true), Mode::Claude) => "VPN нет — ИИ закрыт.\nОстальной интернет работает",
            (Some(false), Mode::Claude) => "ИИ работает и без VPN",
            (Some(true), Mode::All) if vpn => "Интернет идёт только через VPN",
            (Some(true), Mode::All) => "Интернета нет — подключи VPN",
            (Some(false), Mode::All) => "Интернет работает и без VPN",
            (None, _) => "Переустанови CryVPN Guard AI",
        }
    }

    /// Мелкая строка под кнопкой: что именно под защитой.
    fn coverage(mode: Mode) -> &'static str {
        match mode {
            Mode::Claude => "Под защитой Claude, ChatGPT / Codex и Copilot\nв приложениях, VS Code, терминале и браузере",
            Mode::All => "Под защитой весь интернет,\nкроме локальной сети и ядра VPN",
        }
    }

    fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
        let (on, vpn, mode) = with(|u| (u.on, u.vpn, u.mode));
        let id = eye_id(on, vpn);
        // SAFETY: системная метрика.
        let px = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        // SAFETY: обнуление — допустимое начальное состояние.
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon(hwnd, id, px * dpi(hwnd) / 96);
        let tip: Vec<u16> = tooltip(on, vpn, mode).encode_utf16().take(127).collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        // SAFETY: описание живо до конца вызова.
        let ok = unsafe { Shell_NotifyIconW(action, &nid) } != 0;
        if !ok && action == NIM_MODIFY {
            // Проводник перезапускался и значка нет — добавляем заново.
            // SAFETY: то же.
            unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        }
        with(|u| u.tray_icon = id);
    }

    fn banner_rect(hwnd: HWND) -> RECT {
        RECT { left: sc(hwnd, BAN_X), top: sc(hwnd, BAN_Y), right: sc(hwnd, W - BAN_X), bottom: sc(hwnd, BAN_Y + BAN_H) }
    }

    fn button_rect(hwnd: HWND) -> RECT {
        let (w, h, y) = (sc(hwnd, BTN_W), sc(hwnd, BTN_H), sc(hwnd, BTN_Y));
        let x = (sc(hwnd, W) - w) / 2;
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    fn inside(r: &RECT, x: i32, y: i32) -> bool {
        x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }

    /// Прошло ли с появления окна достаточно, чтобы нажатие было осознанным.
    fn settled(min_ms: u64) -> bool {
        with(|u| u.shown_at.is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(min_ms)))
    }

    fn toggle(hwnd: HWND) {
        let (on, vpn, busy, mode) = with(|u| (u.on, u.vpn, u.busy, u.mode));
        if busy {
            return;
        }
        let want_on = on != Some(true);
        if want_on && !vpn {
            let text = wide(match mode {
                Mode::Claude => "VPN сейчас не подключён.\n\nПосле включения защиты Claude, ChatGPT и Copilot не будут работать, пока не подключишь VPN. Остальной интернет продолжит работать.\n\nВключить защиту?",
                Mode::All => "VPN сейчас не подключён.\n\nПосле включения защиты интернета не будет, пока не подключишь VPN.\n\nВключить защиту?",
            });
            let cap = wide(NAME);
            // SAFETY: строки с нулём.
            let r = unsafe { MessageBoxW(hwnd, text.as_ptr(), cap.as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) };
            if r != IDYES {
                return;
            }
        }
        with(|u| u.busy = true);
        // SAFETY: окно наше.
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            UpdateWindow(hwnd);
        }
        let answer = ipc::call(if want_on { "on" } else { "off" }, 20_000);
        let error = match answer.as_deref() {
            Some("on") | Some("off") => None,
            Some(other) => Some(format!("Не получилось: {}", other.trim_start_matches("err "))),
            None => Some("Служба защиты не отвечает — переустанови программу".to_string()),
        };
        with(|u| {
            u.busy = false;
            u.error = error;
        });
        refresh(hwnd, true);
    }

    fn open(hwnd: HWND, target: &str) {
        let verb = wide("open");
        let file = wide(target);
        // SAFETY: строки с нулём.
        unsafe { ShellExecuteW(hwnd, verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    }

    fn open_client(hwnd: HWND) {
        let target = with(|u| u.client.as_ref().map(|c| c.target.to_string_lossy().into_owned()));
        match target {
            Some(t) => open(hwnd, &t),
            None => {
                with(|u| u.error = Some("VPN-клиент не найден — открой его вручную".into()));
                // SAFETY: окно наше.
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
        }
    }

    /// Спросить о новой версии в фоне; ответ придёт через WM_UPDATE.
    fn check_update(hwnd: HWND) {
        let h = hwnd as isize;
        std::thread::spawn(move || {
            if let Some(r) = update::check() {
                *FOUND.lock().unwrap_or_else(|p| p.into_inner()) = Some(r);
                // SAFETY: окно живёт, пока жив процесс; иначе вызов просто не дойдёт.
                unsafe { PostMessageW(h as HWND, WM_UPDATE, 0, 0) };
            }
        });
    }

    /// Нажали «Обновить»: качаем установщик в фоне.
    fn start_update(hwnd: HWND) {
        if with(|u| u.update_step == Step::Downloading) {
            return;
        }
        let Some(r) = FOUND.lock().unwrap_or_else(|p| p.into_inner()).clone() else { return };
        with(|u| {
            u.update_step = Step::Downloading;
            u.error = None;
        });
        // SAFETY: окно наше.
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        let h = hwnd as isize;
        std::thread::spawn(move || {
            let got = update::download(&r);
            *FETCHED.lock().unwrap_or_else(|p| p.into_inner()) = Some(got);
            // SAFETY: см. check_update.
            unsafe { PostMessageW(h as HWND, WM_UPDATE, 1, 0) };
        });
    }

    /// Установщик скачан и сверен: запускаем. Windows спросит разрешения;
    /// установщик закроет это окно, поставит новую версию и откроет её.
    fn run_update(hwnd: HWND) {
        let got = FETCHED.lock().unwrap_or_else(|p| p.into_inner()).take();
        let error = match got {
            Some(Ok(file)) => {
                let verb = wide("open");
                let f = wide(&file.to_string_lossy());
                let args = wide("/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1");
                // SAFETY: строки с нулём.
                let r = unsafe { ShellExecuteW(hwnd, verb.as_ptr(), f.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) } as isize;
                (r <= 32).then(|| "Обновление не запустилось — нажми ещё раз".to_string())
            }
            Some(Err(e)) => Some(format!("Не получилось: {e}")),
            None => return,
        };
        with(|u| {
            u.update_step = if error.is_some() { Step::Failed } else { Step::Downloading };
            if error.is_some() {
                u.error = error;
            }
        });
        // SAFETY: окно наше.
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }

    fn menu(hwnd: HWND) {
        with(|u| u.client = clients::find());
        let (on, client, upd) = with(|u| (u.on, u.client.as_ref().map(|c| c.name), u.update.clone()));
        // SAFETY: меню создаём и уничтожаем здесь же.
        unsafe {
            let m = CreatePopupMenu();
            let open_ = wide(&format!("Открыть {NAME}"));
            let sw = wide(if on == Some(true) { "Выключить защиту" } else { "Включить защиту" });
            let cl = wide(&format!("Открыть {}", client.unwrap_or("VPN")));
            let bot = wide("Наш VPN-бот в Telegram");
            let quit = wide("Закрыть окно и значок (защита останется)");
            let up = wide(&format!("Обновить до версии {}", upd.as_deref().unwrap_or("")));
            if upd.is_some() {
                AppendMenuW(m, MF_STRING, 6, up.as_ptr());
            }
            AppendMenuW(m, MF_STRING, 1, open_.as_ptr());
            AppendMenuW(m, MF_STRING, 2, sw.as_ptr());
            if client.is_some() {
                AppendMenuW(m, MF_STRING, 3, cl.as_ptr());
            }
            AppendMenuW(m, MF_STRING, 5, bot.as_ptr());
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(m, MF_STRING, 4, quit.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
            DestroyMenu(m);
            match cmd {
                1 => show(hwnd),
                2 => toggle(hwnd),
                3 => open_client(hwnd),
                5 => open(hwnd, BOT_URL),
                6 => start_update(hwnd),
                4 => {
                    DestroyWindow(hwnd);
                }
                _ => {}
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if msg != 0 && msg == TASKBAR_CREATED.with(|c| c.get()) {
            tray(hwnd, NIM_ADD);
            return 0;
        }
        match msg {
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_ERASEBKGND => 1,
            WM_TIMER => {
                if wp == TIMER_UPDATE {
                    check_update(hwnd);
                } else {
                    refresh(hwnd, false);
                }
                0
            }
            WM_UPDATE => {
                if wp == 0 {
                    let v = FOUND.lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|r| r.version.clone());
                    with(|u| u.update = v);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                } else {
                    run_update(hwnd);
                }
                0
            }
            WM_SHOW => {
                show(hwnd);
                0
            }
            WM_TRAY => {
                match (lp as u32) & 0xFFFF {
                    WM_LBUTTONUP => show(hwnd),
                    WM_RBUTTONUP | WM_CONTEXTMENU => menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                let hover = inside(&button_rect(hwnd), x, y);
                let hover_banner = inside(&banner_rect(hwnd), x, y);
                let (changed, tracking) = with(|u| {
                    let c = u.hover != hover || u.hover_banner != hover_banner;
                    u.hover = hover;
                    u.hover_banner = hover_banner;
                    let t = u.tracking;
                    u.tracking = true;
                    (c, t)
                });
                if !tracking {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tme);
                }
                if changed {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_MOUSELEAVE => {
                with(|u| {
                    u.hover = false;
                    u.hover_banner = false;
                    u.tracking = false;
                });
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_SETCURSOR => {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let link = with(|u| u.link);
                if (lp & 0xFFFF) as u32 == HTCLIENT
                    && (inside(&button_rect(hwnd), pt.x, pt.y) || inside(&link, pt.x, pt.y) || inside(&banner_rect(hwnd), pt.x, pt.y))
                {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                if inside(&button_rect(hwnd), x, y) {
                    with(|u| {
                        u.pressed = true;
                        u.keyboard = false;
                    });
                    SetCapture(hwnd);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_LBUTTONUP => {
                let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
                let pressed = with(|u| std::mem::take(&mut u.pressed));
                ReleaseCapture();
                InvalidateRect(hwnd, std::ptr::null(), 0);
                if pressed && inside(&button_rect(hwnd), x, y) && settled(500) {
                    toggle(hwnd);
                } else if inside(&with(|u| u.link), x, y) {
                    open_client(hwnd);
                } else if inside(&banner_rect(hwnd), x, y) && settled(500) {
                    if with(|u| u.update.is_some()) {
                        start_update(hwnd);
                    } else {
                        open(hwnd, BOT_URL);
                    }
                }
                0
            }
            WM_KEYDOWN => {
                match wp as u16 {
                    // С клавиатуры — только когда кнопку сначала выбрали Tab'ом
                    // (видна рамка): случайный пробел в всплывшем окне не
                    // должен включать или выключать защиту.
                    VK_SPACE | VK_RETURN => {
                        if with(|u| u.keyboard) && settled(500) {
                            toggle(hwnd);
                        }
                    }
                    VK_ESCAPE => {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    VK_TAB => {
                        with(|u| u.keyboard = !u.keyboard);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    _ => {}
                }
                0
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                tray(hwnd, NIM_MODIFY);
                InvalidateRect(hwnd, std::ptr::null(), 0);
                0
            }
            WM_CLOSE => {
                // Закрыл окно — CryGUARD остаётся в трее.
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_DESTROY => {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &nid);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    struct Font(HFONT);
    impl Drop for Font {
        fn drop(&mut self) {
            // SAFETY: шрифт создан нами и уже не выбран в контекст.
            unsafe { DeleteObject(self.0) };
        }
    }

    fn font(hwnd: HWND, px: i32, weight: i32, face: &str) -> Font {
        let f = wide(face);
        // SAFETY: строка с нулём.
        Font(unsafe {
            CreateFontW(
                -sc(hwnd, px),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                f.as_ptr(),
            )
        })
    }

    /// Текст в прямоугольнике.
    unsafe fn text(dc: HDC, f: &Font, color: COLORREF, s: &str, r: &mut RECT, flags: DRAW_TEXT_FORMAT) {
        // Пустую строку не рисуем: у пустого Vec указатель «висячий», и
        // DrawTextW падал на нём (1.2.2: окно закрывалось на «Скачиваю…»).
        if s.is_empty() {
            return;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        let old = SelectObject(dc, f.0);
        SetTextColor(dc, color);
        DrawTextW(dc, w.as_ptr(), w.len() as i32, r, flags);
        SelectObject(dc, old);
    }

    unsafe fn text_width(dc: HDC, f: &Font, s: &str) -> i32 {
        if s.is_empty() {
            return 0;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        let old = SelectObject(dc, f.0);
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
        SelectObject(dc, old);
        sz.cx
    }

    unsafe fn fill_round(dc: HDC, r: &RECT, radius: i32, color: COLORREF) {
        let brush = CreateSolidBrush(color);
        let old_b = SelectObject(dc, brush);
        let old_p = SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, radius, radius);
        SelectObject(dc, old_b);
        SelectObject(dc, old_p);
        DeleteObject(brush);
    }

    unsafe fn dot(dc: HDC, cx: i32, cy: i32, rad: i32, color: COLORREF) {
        let brush = CreateSolidBrush(color);
        let old_b = SelectObject(dc, brush);
        let old_p = SelectObject(dc, GetStockObject(NULL_PEN));
        Ellipse(dc, cx - rad, cy - rad, cx + rad + 1, cy + rad + 1);
        SelectObject(dc, old_b);
        SelectObject(dc, old_p);
        DeleteObject(brush);
    }

    fn paint(hwnd: HWND) {
        // SAFETY: всё рисование — в WM_PAINT между BeginPaint и EndPaint,
        // через свой контекст в памяти (без мерцания).
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut client);
            let (cw, ch) = (client.right, client.bottom);
            let dc = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, cw, ch);
            let old_bmp = SelectObject(dc, bmp);
            draw(hwnd, dc, &client);
            BitBlt(hdc, 0, 0, cw, ch, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(hwnd, &ps);
        }
    }

    /// Нарисовать всё окно в контекст `dc` (в памяти).
    unsafe fn draw(hwnd: HWND, dc: HDC, client: &RECT) {
        {
            let (cw, ch) = (client.right, client.bottom);
            SetBkMode(dc, TRANSPARENT as i32);

            let bg = CreateSolidBrush(BG);
            FillRect(dc, client, bg);
            DeleteObject(bg);

            let (upd, upd_step, ai_ready) = with(|u| (u.update.clone(), u.update_step, u.ai_ready));
            let (on, vpn, proxy, busy, hover, hover_banner, pressed, keyboard, error, mode, client) = with(|u| {
                (
                    u.on,
                    u.vpn,
                    u.proxy,
                    u.busy,
                    u.hover,
                    u.hover_banner,
                    u.pressed,
                    u.keyboard,
                    u.error.clone(),
                    u.mode,
                    u.client.as_ref().map(|c| c.name),
                )
            });

            let ban = banner_rect(hwnd);
            let pad = sc(hwnd, 12);
            if let Some(v) = upd {
                // Вышла новая версия: зелёная плашка на месте плашки бота.
                let busy_upd = upd_step == Step::Downloading;
                fill_round(dc, &ban, sc(hwnd, 14), if hover_banner && !busy_upd { GREEN_HOVER } else { GREEN });
                let f_icon = font(hwnd, 15, 400, "Segoe MDL2 Assets");
                let mut r = RECT { left: ban.left + pad, top: ban.top, right: ban.left + pad + sc(hwnd, 20), bottom: ban.bottom };
                text(dc, &f_icon, TEXT, "\u{E896}", &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
                let f_ban = font(hwnd, 13, 400, "Segoe UI");
                let left = if busy_upd { format!("Скачиваю версию {v}…") } else { format!("Вышла версия {v}") };
                let mut r = RECT { left: ban.left + pad + sc(hwnd, 28), top: ban.top, right: ban.right - pad, bottom: ban.bottom };
                text(dc, &f_ban, TEXT, &left, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                let right = match upd_step {
                    Step::Ready => "Обновить  \u{203A}",
                    Step::Failed => "Ещё раз  \u{203A}",
                    Step::Downloading => "",
                };
                let f_ban_link = font(hwnd, 13, 700, "Segoe UI");
                let mut r = RECT { left: ban.left + pad, top: ban.top, right: ban.right - pad, bottom: ban.bottom };
                text(dc, &f_ban_link, TEXT, right, &mut r, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            } else {
            // Плашка бота: спокойная, но заметная.
            fill_round(dc, &ban, sc(hwnd, 14), if hover_banner { BANNER_HOVER } else { BANNER });
            let f_plane = font(hwnd, 15, 400, "Segoe MDL2 Assets");
            let mut r = RECT { left: ban.left + pad, top: ban.top, right: ban.left + pad + sc(hwnd, 20), bottom: ban.bottom };
            text(dc, &f_plane, TELEGRAM, "\u{E724}", &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            let f_ban = font(hwnd, 13, 400, "Segoe UI");
            let mut r = RECT { left: ban.left + pad + sc(hwnd, 28), top: ban.top, right: ban.right - pad, bottom: ban.bottom };
            text(dc, &f_ban, MUTED, "Наш VPN-бот", &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
            let f_ban_link = font(hwnd, 13, 600, "Segoe UI");
            let mut r = RECT { left: ban.left + pad, top: ban.top, right: ban.right - pad, bottom: ban.bottom };
            text(dc, &f_ban_link, LINK, "@CryingVPN_bot  \u{203A}", &mut r, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
            }

            // Глаз.
            let eye = sc(hwnd, 104);
            let ex = (cw - eye) / 2;
            DrawIconEx(dc, ex, sc(hwnd, 68), icon(hwnd, eye_id(on, vpn), eye), eye, eye, 0, std::ptr::null_mut(), DI_NORMAL);

            // Заголовок и пояснение (до двух строк).
            let title = match on {
                Some(true) => "Защита включена",
                Some(false) => "Защита выключена",
                None => "Служба не отвечает",
            };
            let f_title = font(hwnd, 26, 700, "Segoe UI");
            let f_sub = font(hwnd, 15, 400, "Segoe UI");
            let mut r = RECT { left: 0, top: sc(hwnd, 180), right: cw, bottom: sc(hwnd, 218) };
            text(dc, &f_title, TEXT, title, &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            let mut r = RECT { left: sc(hwnd, 22), top: sc(hwnd, 222), right: cw - sc(hwnd, 22), bottom: sc(hwnd, 272) };
            text(dc, &f_sub, MUTED, subtitle(on, vpn, proxy, mode, ai_ready), &mut r, DT_CENTER | DT_WORDBREAK);

            // Кнопка.
            let b = button_rect(hwnd);
            let color = match (on, hover && !busy) {
                (Some(true), false) => GREEN,
                (Some(true), true) => GREEN_HOVER,
                (Some(false), false) => RED,
                (Some(false), true) => RED_HOVER,
                (None, _) => GRAY,
            };
            let inset = if pressed { sc(hwnd, 3) } else { 0 };
            let br = RECT { left: b.left + inset, top: b.top + inset, right: b.right - inset, bottom: b.bottom - inset };
            if keyboard {
                let ring = RECT { left: br.left - sc(hwnd, 4), top: br.top - sc(hwnd, 4), right: br.right + sc(hwnd, 4), bottom: br.bottom + sc(hwnd, 4) };
                fill_round(dc, &ring, sc(hwnd, 26), TEXT);
                let gap = RECT { left: br.left - sc(hwnd, 2), top: br.top - sc(hwnd, 2), right: br.right + sc(hwnd, 2), bottom: br.bottom + sc(hwnd, 2) };
                fill_round(dc, &gap, sc(hwnd, 24), BG);
            }
            fill_round(dc, &br, sc(hwnd, 22), color);
            // Значок питания из системного шрифта значков Windows.
            let f_icon = font(hwnd, 38, 400, "Segoe MDL2 Assets");
            let mut r = RECT { left: br.left, top: br.top + sc(hwnd, 30), right: br.right, bottom: br.top + sc(hwnd, 84) };
            text(dc, &f_icon, TEXT, "\u{E7E8}", &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
            let label = if busy {
                "…"
            } else {
                match on {
                    Some(true) => "ВКЛЮЧЕНО",
                    Some(false) => "ВЫКЛЮЧЕНО",
                    None => "НЕТ СЛУЖБЫ",
                }
            };
            let f_btn = font(hwnd, 24, 900, "Segoe UI Black");
            let mut r = RECT { left: br.left, top: br.top + sc(hwnd, 92), right: br.right, bottom: br.top + sc(hwnd, 128) };
            text(dc, &f_btn, TEXT, label, &mut r, DT_CENTER | DT_SINGLELINE | DT_VCENTER);

            // Что под защитой — мелко.
            let f_note = font(hwnd, 12, 400, "Segoe UI");
            let mut r = RECT { left: sc(hwnd, 34), top: sc(hwnd, 456), right: cw - sc(hwnd, 34), bottom: sc(hwnd, 494) };
            text(dc, &f_note, FAINT, coverage(mode), &mut r, DT_CENTER | DT_WORDBREAK);

            // Строка о VPN: точка, текст, ссылка «Открыть <клиент>».
            let f_small = font(hwnd, 14, 400, "Segoe UI");
            let vpn_text = match (vpn, proxy) {
                (true, true) => "VPN работает (прокси)",
                (true, false) => "VPN работает",
                _ => "VPN не включён",
            };
            let link_text = client.filter(|_| !vpn).map(|n| format!("Открыть {n}"));
            let gap = sc(hwnd, 10);
            let dot_d = sc(hwnd, 10);
            let tw = text_width(dc, &f_small, vpn_text);
            let f_link = font(hwnd, 14, 600, "Segoe UI");
            let lw = link_text.as_deref().map_or(0, |t| gap + text_width(dc, &f_link, t));
            let total = dot_d + sc(hwnd, 8) + tw + lw;
            let x0 = (cw - total) / 2;
            let y = sc(hwnd, 506);
            let line_h = sc(hwnd, 22);
            dot(dc, x0 + dot_d / 2, y + line_h / 2, dot_d / 2, if vpn { DOT_GREEN } else { DOT_RED });
            let tx = x0 + dot_d + sc(hwnd, 8);
            let mut r = RECT { left: tx, top: y, right: tx + tw + 2, bottom: y + line_h };
            text(dc, &f_small, TEXT, vpn_text, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
            let link = match link_text.as_deref() {
                Some(t) => {
                    let lx = tx + tw + gap;
                    let mut r = RECT { left: lx, top: y, right: lx + lw, bottom: y + line_h };
                    text(dc, &f_link, LINK, t, &mut r, DT_LEFT | DT_SINGLELINE | DT_VCENTER);
                    r
                }
                None => RECT { left: 0, top: 0, right: 0, bottom: 0 },
            };
            with(|u| u.link = link);

            // Ошибка, если была.
            if let Some(e) = error {
                let f_err = font(hwnd, 12, 400, "Segoe UI");
                let mut r = RECT { left: sc(hwnd, 20), top: sc(hwnd, 538), right: cw - sc(hwnd, 20), bottom: ch - sc(hwnd, 6) };
                text(dc, &f_err, ERROR, &e, &mut r, DT_CENTER | DT_WORDBREAK);
            }
        }
    }

    /// `--snapshot <папка>`: нарисовать окно в нескольких состояниях в .bmp,
    /// не показывая его на экране (для проверки вёрстки).
    fn snapshot(hwnd: HWND, dir: &str) {
        let states: [(&str, Option<bool>, bool, bool, Option<&str>); 9] = [
            ("on-vpn", Some(true), true, false, None),
            ("on-novpn", Some(true), false, false, Some("CryVPN")),
            ("off", Some(false), false, false, Some("CryVPN")),
            ("on-proxy", Some(true), true, true, None),
            ("noservice", None, false, false, None),
            ("update", Some(true), true, false, None),
            ("noaddr", Some(true), false, false, Some("CryVPN")),
            ("update-failed", Some(true), true, false, None),
            ("updating", Some(true), true, false, None),
        ];
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: окно наше (скрытое).
        unsafe { GetClientRect(hwnd, &mut client) };
        let (w, h) = (client.right, client.bottom);
        for (name, on, vpn, proxy, cl) in states {
            with(|u| {
                u.on = on;
                u.vpn = vpn;
                u.proxy = proxy;
                u.mode = Mode::Claude;
                u.client = cl.map(|n| Client { name: if n == "CryVPN" { "CryVPN" } else { "VPN" }, target: Default::default() });
                u.error = (name == "noservice").then(|| "Служба защиты не отвечает — переустанови программу".to_string());
                u.update = name.starts_with("updat").then(|| "1.2.2".to_string());
                u.update_step = match name {
                    "updating" => Step::Downloading,
                    "update-failed" => Step::Failed,
                    _ => Step::Ready,
                };
                u.ai_ready = name != "noaddr";
            });
            // SAFETY: контексты и картинку создаём и освобождаем здесь же.
            unsafe {
                let screen = GetDC(std::ptr::null_mut());
                let dc = CreateCompatibleDC(screen);
                let bmp = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(dc, bmp);
                draw(hwnd, dc, &client);
                SelectObject(dc, old);
                save_bmp(dc, bmp, w, h, &format!("{dir}\\{name}.bmp"));
                DeleteObject(bmp);
                DeleteDC(dc);
                ReleaseDC(std::ptr::null_mut(), screen);
            }
        }
    }

    unsafe fn save_bmp(dc: HDC, bmp: HBITMAP, w: i32, h: i32, path: &str) {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut px = vec![0u8; (w * h * 4) as usize];
        GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
        let mut f = Vec::with_capacity(54 + px.len());
        f.extend_from_slice(b"BM");
        f.extend_from_slice(&((54 + px.len()) as u32).to_le_bytes());
        f.extend_from_slice(&[0; 4]);
        f.extend_from_slice(&54u32.to_le_bytes());
        f.extend_from_slice(&40u32.to_le_bytes());
        f.extend_from_slice(&w.to_le_bytes());
        f.extend_from_slice(&(-h).to_le_bytes());
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&32u16.to_le_bytes());
        f.extend_from_slice(&[0; 24]);
        f.extend_from_slice(&px);
        let _ = std::fs::write(path, f);
    }
}
