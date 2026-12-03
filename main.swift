// CryVPN Guard AI для macOS — окно с большой кнопкой и глаз в строке меню.
//
// Включает и выключает правила фаервола через помощника
// /Library/PrivilegedHelperTools/com.cry.killswitch (sudo без пароля только для него).
// Без VPN закрыты Claude, ChatGPT / Codex и Copilot, остальной интернет работает.
import AppKit
import SwiftUI
import ServiceManagement

let appName = "CryVPN Guard AI"
let helper = "/Library/PrivilegedHelperTools/com.cry.killswitch"
let stateFile = "/var/db/cry-killswitch.on"
let botURL = URL(string: "https://t.me/CryingVPN_bot")!

@discardableResult
func run(_ path: String, _ args: [String]) -> (Int32, String) {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    let pipe = Pipe()
    p.standardOutput = pipe
    p.standardError = pipe
    do { try p.run() } catch { return (-1, "\(error)") }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    p.waitUntilExit()
    return (p.terminationStatus, String(data: data, encoding: .utf8) ?? "")
}

func killSwitchOn() -> Bool { FileManager.default.fileExists(atPath: stateFile) }

/// VPN считаем включённым, если основной маршрут в интернет идёт через туннель utun
/// (так работают CryVPN, incy, Happ, Hiddify и другие в режиме TUN / Network Extension).
func vpnUp() -> Bool {
    let (_, out) = run("/sbin/route", ["-n", "get", "default"])
    for line in out.split(separator: "\n") {
        let t = line.trimmingCharacters(in: .whitespaces)
        if t.hasPrefix("interface:") { return t.contains("utun") }
    }
    return false
}

/// VPN-клиент без туннеля — системным прокси на этой же машине (и он правда слушает).
/// Тогда приложения и браузер идут через VPN, а Claude Code и Codex в терминале — нет.
func localProxyUp() -> Bool {
    let (_, out) = run("/usr/sbin/scutil", ["--proxy"])
    var kv: [String: String] = [:]
    for line in out.split(separator: "\n") {
        let parts = line.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
        if parts.count == 2 { kv[parts[0]] = parts[1] }
    }
    for kind in ["HTTPS", "HTTP", "SOCKS"] where kv["\(kind)Enable"] == "1" {
        guard let host = kv["\(kind)Proxy"], ["127.0.0.1", "localhost"].contains(host),
              let port = kv["\(kind)Port"].flatMap({ UInt16($0) }) else { continue }
        if portOpen(port) { return true }
    }
    return false
}

func portOpen(_ port: UInt16) -> Bool {
    let fd = socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { return false }
    defer { close(fd) }
    var addr = sockaddr_in()
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = port.bigEndian
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    let r = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
    }
    return r == 0
}

/// Какой VPN-клиент стоит — для кнопки «Открыть …». Наш CryVPN первым.
func findClient() -> (name: String, url: URL)? {
    let known: [(String, String)] = [("cryvpn", "CryVPN"), ("incy", "incy"), ("happ", "Happ"), ("hiddify", "Hiddify"),
                                     ("streisand", "Streisand"), ("v2box", "V2Box"), ("foxray", "FoXray"), ("v2rayu", "V2rayU")]
    let dirs = ["/Applications", NSHomeDirectory() + "/Applications"]
    var apps: [URL] = []
    for d in dirs {
        let items = (try? FileManager.default.contentsOfDirectory(atPath: d)) ?? []
        apps += items.filter { $0.hasSuffix(".app") }.map { URL(fileURLWithPath: d).appendingPathComponent($0) }
    }
    for (key, name) in known {
        if let u = apps.first(where: { matches($0.deletingPathExtension().lastPathComponent.lowercased(), key) }) {
            return (name, u)
        }
    }
    return nil
}

/// «CryVPN», «Happ - Proxy Utility» — да; наш «CryVPN Guard AI» — нет.
func matches(_ stem: String, _ key: String) -> Bool {
    if stem.contains("guard") || !stem.hasPrefix(key) { return false }
    let rest = stem.dropFirst(key.count)
    return rest.isEmpty || " -_.(".contains(rest.first!)
}

final class Model: ObservableObject {
    @Published var on = killSwitchOn()
    @Published var vpn = false
    @Published var proxy = false
    @Published var busy = false
    @Published var error: String?
    @Published var client = findClient()
    var onChange: (() -> Void)?

    init() { refresh() }

    func refresh() {
        let o = killSwitchOn(), tunnel = vpnUp()
        let p = !tunnel && localProxyUp()
        let v = tunnel || p
        if o != on || v != vpn || p != proxy { on = o; vpn = v; proxy = p; onChange?() }
    }

    func toggle() {
        guard !busy else { return }
        let want = on ? "off" : "on"
        if want == "on" && !vpn {
            let a = NSAlert()
            a.messageText = "VPN сейчас не подключён"
            a.informativeText = "После включения защиты Claude, ChatGPT и Copilot не будут работать, пока не подключишь VPN. Остальной интернет продолжит работать."
            a.addButton(withTitle: "Включить")
            a.addButton(withTitle: "Отмена")
            if a.runModal() != .alertFirstButtonReturn { return }
        }
        busy = true
        DispatchQueue.global().async {
            let (code, out) = run("/usr/bin/sudo", ["-n", helper, want])
            DispatchQueue.main.async {
                self.busy = false
                self.error = code == 0 ? nil : "Не получилось переключить — переустанови программу\n\(out)"
                self.on = killSwitchOn()
                self.refresh()
                self.onChange?()
            }
        }
    }
}

/// Почти квадратная кнопка: зелёная — включено, красная — выключено.
struct SquareButton: ButtonStyle {
    let color: Color
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(.white)
            .frame(width: 210, height: 150)
            .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(color))
            .opacity(configuration.isPressed ? 0.75 : 1)
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .contentShape(Rectangle())
    }
}

/// Плашка нашего VPN-бота сверху: спокойная, но заметная.
struct BotBanner: View {
    @State private var hover = false
    var body: some View {
        Button(action: { NSWorkspace.shared.open(botURL) }) {
            HStack(spacing: 8) {
                Image(systemName: "paperplane.fill")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(red: 0.16, green: 0.67, blue: 0.93))
                Text("Наш VPN-бот").font(.system(size: 13)).foregroundStyle(.secondary)
                Spacer()
                Text("@CryingVPN_bot  ›").font(.system(size: 13, weight: .semibold)).foregroundStyle(Color.accentColor)
            }
            .padding(.horizontal, 12)
            .frame(height: 34)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(Color.primary.opacity(hover ? 0.10 : 0.06)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help("Открыть @CryingVPN_bot в Telegram")
    }
}

struct ContentView: View {
    @ObservedObject var m: Model

    var color: Color { !m.on ? .gray : (m.vpn ? .green : .red) }
    var symbol: String { !m.on ? "eye.slash" : (m.vpn ? "eye.fill" : "eye.trianglebadge.exclamationmark.fill") }
    var title: String { m.on ? "Защита включена" : "Защита выключена" }
    var subtitle: String {
        if !m.on { return "ИИ работает и без VPN" }
        if m.proxy { return "ИИ идёт через прокси VPN.\nДля терминала включи в клиенте TUN" }
        return m.vpn ? "ИИ работает только через VPN" : "VPN нет — ИИ закрыт.\nОстальной интернет работает"
    }

    var body: some View {
        VStack(spacing: 16) {
            BotBanner()
            Image(systemName: symbol)
                .font(.system(size: 84, weight: .semibold))
                .foregroundStyle(color)
                .frame(height: 100)
                .padding(.top, 6)
            Text(title).font(.system(size: 26, weight: .bold))
            Text(subtitle).font(.system(size: 15)).foregroundStyle(.secondary)
                .multilineTextAlignment(.center).frame(minHeight: 40, alignment: .top)

            Button(action: m.toggle) {
                VStack(spacing: 8) {
                    Image(systemName: "power").font(.system(size: 34, weight: .bold))
                    Text(m.busy ? "…" : (m.on ? "ВКЛЮЧЕНО" : "ВЫКЛЮЧЕНО")).font(.system(size: 22, weight: .heavy))
                }
            }
            .buttonStyle(SquareButton(color: m.on ? .green : .red))

            Text("Под защитой Claude, ChatGPT / Codex и Copilot\nв приложениях, VS Code, терминале и браузере")
                .font(.system(size: 11)).foregroundStyle(.tertiary).multilineTextAlignment(.center)

            HStack(spacing: 6) {
                Circle().fill(m.vpn ? Color.green : Color.red).frame(width: 9, height: 9)
                Text(m.vpn ? (m.proxy ? "VPN работает (прокси)" : "VPN работает") : "VPN не включён").font(.system(size: 13))
                if !m.vpn, let c = m.client {
                    Button("Открыть \(c.name)") { NSWorkspace.shared.open(c.url) }.buttonStyle(.link)
                }
            }
            if let e = m.error {
                Text(e).font(.system(size: 11)).foregroundStyle(.red).multilineTextAlignment(.center)
            }
        }
        .padding(.horizontal, 22)
        .padding(.top, 14)
        .padding(.bottom, 26)
        .frame(width: 380)
    }
}

final class App: NSObject, NSApplicationDelegate {
    let model = Model()
    var window: NSWindow!
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    var atLogin = false

    func applicationWillFinishLaunching(_ n: Notification) {
        // Запущены как объект входа — окно не показываем, только глаз в строке меню.
        let ev = NSAppleEventManager.shared().currentAppleEvent
        atLogin = ev?.eventID == AEEventID(kAEOpenApplication)
            && ev?.paramDescriptor(forKeyword: AEKeyword(keyAEPropData))?.enumCodeValue == OSType(keyAELaunchedAsLogInItem)
    }

    func applicationDidFinishLaunching(_ n: Notification) {
        buildMenu()
        window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable, .miniaturizable],
                          backing: .buffered, defer: false)
        window.title = appName
        window.contentView = NSHostingView(rootView: ContentView(m: model))
        window.isReleasedWhenClosed = false
        window.center()
        if !atLogin && !CommandLine.arguments.contains("--tray") { showWindow() }

        // маленький глаз в строке меню: нажал — открылось окно
        item.button?.target = self
        item.button?.action = #selector(showWindow)
        model.onChange = { [weak self] in self?.updateBarIcon() }
        updateBarIcon()

        // при первом запуске сами ставим приложение в автозапуск
        if !UserDefaults.standard.bool(forKey: "loginSet3") {
            try? SMAppService.mainApp.register()
            UserDefaults.standard.set(true, forKey: "loginSet3")
        }
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.model.refresh() }
    }

    func buildMenu() {
        let main = NSMenu()
        let appItem = NSMenuItem()
        main.addItem(appItem)
        let m = NSMenu()
        m.addItem(withTitle: "Наш VPN-бот в Telegram", action: #selector(openBot), keyEquivalent: "").target = self
        m.addItem(.separator())
        m.addItem(withTitle: "Удалить \(appName)…", action: #selector(uninstall), keyEquivalent: "").target = self
        m.addItem(.separator())
        m.addItem(withTitle: "Скрыть окно", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        m.addItem(withTitle: "Закрыть окно и глаз (защита останется)", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = m
        NSApp.mainMenu = main
    }

    @objc func openBot() { NSWorkspace.shared.open(botURL) }

    @objc func uninstall() {
        let a = NSAlert()
        a.messageText = "Удалить \(appName)?"
        a.informativeText = "Защита выключится, правила фаервола снимутся, программа удалится. Всё будет работать как без неё."
        a.addButton(withTitle: "Удалить")
        a.addButton(withTitle: "Отмена")
        guard a.runModal() == .alertFirstButtonReturn else { return }
        try? SMAppService.mainApp.unregister()
        let (code, out) = run("/usr/bin/sudo", ["-n", helper, "uninstall"])
        if code == 0 {
            NSApp.terminate(nil)
        } else {
            model.error = "Не получилось удалить: \(out)"
        }
    }

    func updateBarIcon() {
        guard let b = item.button else { return }
        let (sym, tint): (String, NSColor?) =
            !model.on ? ("eye.slash", nil) : (model.vpn ? ("eye.fill", .systemGreen) : ("eye.trianglebadge.exclamationmark.fill", .systemRed))
        b.image = NSImage(systemSymbolName: sym, accessibilityDescription: appName)
        b.image?.isTemplate = (tint == nil)
        b.contentTintColor = tint
    }

    @objc func showWindow() {
        model.client = findClient()
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }

    // клик по иконке в Доке — снова показать окно
    func applicationShouldHandleReopen(_ s: NSApplication, hasVisibleWindows: Bool) -> Bool {
        showWindow(); return true
    }

    // закрыл окно — приложение продолжает жить (глаз в строке меню)
    func applicationShouldTerminateAfterLastWindowClosed(_ s: NSApplication) -> Bool { false }
}

// `--snapshot <папка>` — нарисовать окно в нескольких состояниях в .png, не показывая его
// (для проверки вёрстки).
if let i = CommandLine.arguments.firstIndex(of: "--snapshot"), i + 1 < CommandLine.arguments.count {
    let dir = CommandLine.arguments[i + 1]
    _ = NSApplication.shared
    let states: [(String, Bool, Bool, Bool)] = [("off", false, false, false), ("on-novpn", true, false, false),
                                                ("on-vpn", true, true, false), ("on-proxy", true, true, true)]
    for appearance in [NSAppearance.Name.darkAqua, .aqua] {
        NSApp.appearance = NSAppearance(named: appearance)
        for (name, on, vpn, proxy) in states {
            let m = Model()
            m.on = on; m.vpn = vpn; m.proxy = proxy
            m.client = ("CryVPN", URL(fileURLWithPath: "/Applications"))
            let v = NSHostingView(rootView: ContentView(m: m).background(Color(nsColor: .windowBackgroundColor)))
            v.appearance = NSAppearance(named: appearance)
            v.frame = NSRect(origin: .zero, size: v.fittingSize)
            v.layoutSubtreeIfNeeded()
            if let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) {
                v.cacheDisplay(in: v.bounds, to: rep)
                let suffix = appearance == .darkAqua ? "dark" : "light"
                try? rep.representation(using: .png, properties: [:])?
                    .write(to: URL(fileURLWithPath: "\(dir)/\(name)-\(suffix).png"))
            }
        }
    }
    exit(0)
}

let app = NSApplication.shared
let delegate = App()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
