import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var main: MainWindowController!
    private var settings: SettingsWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = buildMenu()
        main = MainWindowController()
        main.openSettings = { [weak self] tab in self?.showSettings(tab) }
        main.showWindow(nil)
        main.layoutTrafficLights()
        NSApp.activate(ignoringOtherApps: true)
        // 启动顺序：ltv_init → 注册事件回调（在 start 里）→ mcp.autostart → update.autostart
        Kernel.shared.start(dataDir: nil) { [weak self] r in
            guard let self else { return }
            switch r {
            case .success:
                Kernel.shared.call("mcp.autostart")
                Kernel.shared.call("update.autostart") { r in
                    if case .success(let v) = r, let d = v as? JSON { UpdateState.shared.apply(d) }
                }
                self.main.didInit()
            case .failure(let e):
                let a = NSAlert()
                a.messageText = "柠檬影视库无法启动"
                a.informativeText = e.message
                a.runModal()
                NSApp.terminate(nil)
            }
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    @objc func showSettings(_ tab: Any?) {
        if settings == nil {
            let s = SettingsWindowController()
            s.onChanged = { [weak self] in
                self?.main.refreshSettings()
                self?.main.loadHistory()
            }
            settings = s
        }
        settings?.show(tab as? SettingsTab)
    }

    @objc func openPreferences(_ sender: Any?) { showSettings(nil) }
    @objc func focusSearch(_ sender: Any?) {
        main.window?.makeKeyAndOrderFront(nil)
        main.focusSearch()
    }

    private func buildMenu() -> NSMenu {
        let bar = NSMenu()
        func sub(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
            let top = NSMenuItem(title: title, action: nil, keyEquivalent: "")
            let m = NSMenu(title: title)
            items.forEach { m.addItem($0) }
            top.submenu = m
            bar.addItem(top)
            return top
        }
        func item(_ t: String, _ a: Selector?, _ k: String = "", _ mods: NSEvent.ModifierFlags = .command, target: AnyObject? = nil) -> NSMenuItem {
            let i = NSMenuItem(title: t, action: a, keyEquivalent: k)
            i.keyEquivalentModifierMask = mods
            i.target = target
            return i
        }
        _ = sub("柠檬影视库", [
            item("关于柠檬影视库", #selector(showAbout), target: self),
            .separator(),
            item("设置…", #selector(openPreferences(_:)), ",", target: self),
            .separator(),
            item("隐藏柠檬影视库", #selector(NSApplication.hide(_:)), "h"),
            item("隐藏其他", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            item("全部显示", #selector(NSApplication.unhideAllApplications(_:))),
            .separator(),
            item("退出柠檬影视库", #selector(NSApplication.terminate(_:)), "q"),
        ])
        _ = sub("编辑", [
            item("撤销", Selector(("undo:")), "z"),
            item("重做", Selector(("redo:")), "z", [.command, .shift]),
            .separator(),
            item("剪切", #selector(NSText.cut(_:)), "x"),
            item("复制", #selector(NSText.copy(_:)), "c"),
            item("粘贴", #selector(NSText.paste(_:)), "v"),
            item("全选", #selector(NSText.selectAll(_:)), "a"),
            .separator(),
            item("搜索", #selector(focusSearch(_:)), "f", target: self),
            item("定位到搜索框", #selector(focusSearch(_:)), "l", target: self),
        ])
        let win = sub("窗口", [
            item("最小化", #selector(NSWindow.performMiniaturize(_:)), "m"),
            item("缩放", #selector(NSWindow.performZoom(_:))),
            item("关闭", #selector(NSWindow.performClose(_:)), "w"),
        ])
        NSApp.windowsMenu = win.submenu
        return bar
    }

    @objc private func showAbout() { showSettings(SettingsTab.about) }
}
