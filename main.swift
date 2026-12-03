import AppKit
import SwiftUI
import ServiceManagement

let helper = "/usr/local/bin/cry-killswitch"
let stateFile = "/var/db/cry-killswitch.on"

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

/// VPN считаем включённым, если основной маршрут в интернет идёт через туннель utun.
func vpnUp() -> Bool {
    let (_, out) = run("/sbin/route", ["-n", "get", "default"])
    for line in out.split(separator: "\n") {
        let t = line.trimmingCharacters(in: .whitespaces)
        if t.hasPrefix("interface:") { return t.contains("utun") }
    }
    return false
}

final class Model: ObservableObject {
    @Published var on = killSwitchOn()
    @Published var vpn = vpnUp()
    @Published var error: String?
    var onChange: (() -> Void)?

    func refresh() {
        let o = killSwitchOn(), v = vpnUp()
        if o != on || v != vpn { on = o; vpn = v; onChange?() }
    }

    func toggle() {
        let want = on ? "off" : "on"
        let (code, out) = run("/usr/bin/sudo", ["-n", helper, want])
        error = code == 0 ? nil : "Не получилось переключить. Нужна установка (install.sh).\n\(out)"
        on = killSwitchOn(); vpn = vpnUp(); onChange?()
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

struct ContentView: View {
    @ObservedObject var m: Model

    var color: Color { !m.on ? .gray : (m.vpn ? .green : .red) }
    var symbol: String { !m.on ? "eye.slash" : (m.vpn ? "eye.fill" : "eye.trianglebadge.exclamationmark.fill") }
    var title: String { m.on ? "Защита включена" : "Защита выключена" }
    var subtitle: String {
        if !m.on { return "Claude и ИИ работают и без VPN" }
        return m.vpn ? "Claude и ИИ идут только через VPN"
                     : "Claude и ИИ заблокированы — включи VPN в incy.\nОстальной интернет работает."
    }

    var body: some View {
        VStack(spacing: 18) {
            Image(systemName: symbol)
                .font(.system(size: 84, weight: .semibold))
                .foregroundStyle(color)
                .frame(height: 100)
            Text(title).font(.system(size: 26, weight: .bold))
            Text(subtitle).font(.system(size: 15)).foregroundStyle(.secondary).multilineTextAlignment(.center)
            Text("Под защитой: Claude, ChatGPT / Codex, Copilot — в приложениях, VS Code, терминале и браузере")
                .font(.system(size: 11)).foregroundStyle(.tertiary).multilineTextAlignment(.center)

            Button(action: m.toggle) {
                VStack(spacing: 8) {
                    Image(systemName: "power").font(.system(size: 34, weight: .bold))
                    Text(m.on ? "ВКЛЮЧЕНО" : "ВЫКЛЮЧЕНО").font(.system(size: 22, weight: .heavy))
                }
            }
            .buttonStyle(SquareButton(color: m.on ? .green : .red))

            HStack(spacing: 6) {
                Circle().fill(m.vpn ? Color.green : Color.red).frame(width: 9, height: 9)
                Text(m.vpn ? "VPN работает" : "VPN не включён").font(.system(size: 13))
                if !m.vpn {
                    Button("Открыть incy") {
                        NSWorkspace.shared.open(URL(fileURLWithPath: "/Applications/incy.app"))
                    }.buttonStyle(.link)
                }
            }
            if let e = m.error {
                Text(e).font(.system(size: 11)).foregroundStyle(.red).multilineTextAlignment(.center)
            }
        }
        .padding(30)
        .frame(width: 380)
    }
}

final class App: NSObject, NSApplicationDelegate {
    let model = Model()
    var window: NSWindow!
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)

    func applicationDidFinishLaunching(_ n: Notification) {
        window = NSWindow(contentRect: .zero, styleMask: [.titled, .closable, .miniaturizable],
                          backing: .buffered, defer: false)
        window.title = "CryGUARD — ИИ только через VPN"
        window.contentView = NSHostingView(rootView: ContentView(m: model))
        window.isReleasedWhenClosed = false
        window.center()
        showWindow()

        // маленький глаз в строке меню: нажал — открылось окно
        item.button?.target = self
        item.button?.action = #selector(showWindow)
        model.onChange = { [weak self] in self?.updateBarIcon() }
        updateBarIcon()

        // при первом запуске сами ставим приложение в автозапуск
        if !UserDefaults.standard.bool(forKey: "loginSet2") {
            try? SMAppService.mainApp.register()
            UserDefaults.standard.set(true, forKey: "loginSet2")
        }
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in self?.model.refresh() }
    }

    func updateBarIcon() {
        guard let b = item.button else { return }
        let (sym, tint): (String, NSColor?) =
            !model.on ? ("eye.slash", nil) : (model.vpn ? ("eye.fill", .systemGreen) : ("eye.trianglebadge.exclamationmark.fill", .systemRed))
        b.image = NSImage(systemSymbolName: sym, accessibilityDescription: "Блокировка без VPN")
        b.image?.isTemplate = (tint == nil)
        b.contentTintColor = tint
    }

    @objc func showWindow() {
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

let app = NSApplication.shared
let delegate = App()
app.delegate = delegate
app.setActivationPolicy(.regular)
app.run()
