import AppKit

enum SettingsTab: String, CaseIterable {
    case general, network, channels, drives, mcp, update, about

    var title: String {
        switch self {
        case .general: return "通用"
        case .network: return "网络"
        case .channels: return "频道"
        case .drives: return "我的网盘"
        case .mcp: return "MCP"
        case .update: return "更新"
        case .about: return "关于"
        }
    }

    var symbol: String {
        switch self {
        case .general: return "gearshape"
        case .network: return "network"
        case .channels: return "dot.radiowaves.left.and.right"
        case .drives: return "externaldrive"
        case .mcp: return "point.3.connected.trianglepath.dotted"
        case .update: return "arrow.down.circle"
        case .about: return "info.circle"
        }
    }
}

/// 设置窗口：680×540，偏好设置式工具栏 7 个标签。改动即时保存。
final class SettingsWindowController: NSWindowController, NSToolbarDelegate, NSWindowDelegate {
    var onChanged: (() -> Void)?
    private var panes: [SettingsTab: SettingsPane] = [:]
    private(set) var current: SettingsTab = .general

    init() {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 680, height: 540),
                         styleMask: [.titled, .closable, .miniaturizable],
                         backing: .buffered, defer: false)
        w.isReleasedWhenClosed = false
        w.isRestorable = false
        w.backgroundColor = Theme.windowBg
        w.toolbarStyle = .preference
        super.init(window: w)
        w.delegate = self
        let tb = NSToolbar(identifier: "LemonTVsSettings")
        tb.delegate = self
        tb.displayMode = .iconAndLabel
        tb.allowsUserCustomization = false
        w.toolbar = tb
        select(.general)
        w.center()
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ tab: SettingsTab?) {
        if let tab { select(tab) } else { pane(current).reload() }
        window?.makeKeyAndOrderFront(nil)
    }

    func pane(_ t: SettingsTab) -> SettingsPane {
        if let p = panes[t] { return p }
        let p: SettingsPane
        switch t {
        case .general: p = GeneralPane()
        case .network: p = NetworkPane()
        case .channels: p = ChannelsPane()
        case .drives: p = DrivesPane()
        case .mcp: p = MCPPane()
        case .update: p = UpdatePane()
        case .about: p = AboutPane()
        }
        p.onChanged = { [weak self] in self?.onChanged?() }
        panes[t] = p
        return p
    }

    func select(_ t: SettingsTab) {
        current = t
        window?.toolbar?.selectedItemIdentifier = NSToolbarItem.Identifier(t.rawValue)
        window?.title = t.title
        let p = pane(t)
        let host = BoxView(fill: Theme.windowBg)
        host.pin(p)
        window?.contentView = host
        window?.setContentSize(NSSize(width: 680, height: 540))
        p.reload()
    }

    @objc private func toolbarClicked(_ sender: NSToolbarItem) {
        if let t = SettingsTab(rawValue: sender.itemIdentifier.rawValue) { select(t) }
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        guard let t = SettingsTab(rawValue: id.rawValue) else { return nil }
        let item = NSToolbarItem(itemIdentifier: id)
        item.label = t.title
        item.image = NSImage(systemSymbolName: t.symbol, accessibilityDescription: t.title)
        item.target = self
        item.action = #selector(toolbarClicked(_:))
        return item
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        SettingsTab.allCases.map { NSToolbarItem.Identifier($0.rawValue) }
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarAllowedItemIdentifiers(toolbar)
    }

    func toolbarSelectableItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarAllowedItemIdentifiers(toolbar)
    }
}

// MARK: - 面板基类与表单工具

class SettingsPane: NSView, NSTextFieldDelegate {
    var onChanged: (() -> Void)?
    let content = vstack([], spacing: 18)

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        content.edgeInsets = NSEdgeInsets(top: 24, left: 32, bottom: 24, right: 32)
        addSubview(content)
        NSLayoutConstraint.activate([
            content.topAnchor.constraint(equalTo: topAnchor),
            content.leadingAnchor.constraint(equalTo: leadingAnchor),
            content.trailingAnchor.constraint(equalTo: trailingAnchor),
            content.bottomAnchor.constraint(lessThanOrEqualTo: bottomAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    func reload() {}

    /// 表单：左列标签右对齐，右列控件
    func form(_ rows: [(String, NSView)]) -> NSGridView {
        let g = NSGridView(views: rows.map { [formLabel($0.0), $0.1] })
        g.translatesAutoresizingMaskIntoConstraints = false
        g.rowSpacing = 14
        g.columnSpacing = 14
        g.column(at: 0).xPlacement = .trailing
        g.column(at: 0).width = 150
        // 自绘按钮没有可靠的文字基线，统一按垂直居中对齐；多行的行由调用方改成顶端对齐
        g.rowAlignment = .none
        for i in 0..<g.numberOfRows { g.row(at: i).yPlacement = .center }
        return g
    }

    func formLabel(_ s: String) -> NSTextField {
        let l = label(s, size: 13, color: Theme.text)
        l.alignment = .right
        return l
    }

    static func makeError() -> NSTextField {
        let l = label("", size: 12, color: Theme.invalid, lines: 0, selectable: true)
        l.preferredMaxLayoutWidth = 420
        l.isHidden = true
        return l
    }

    func errorLabel() -> NSTextField {
        let l = label("", size: 12, color: Theme.invalid, lines: 0, selectable: true)
        l.preferredMaxLayoutWidth = 420
        l.isHidden = true
        return l
    }

    func note(_ s: String) -> NSTextField {
        let l = label(s, size: 12, color: Theme.secondary, lines: 0)
        l.preferredMaxLayoutWidth = 560
        return l
    }

    func textField(_ placeholder: String, width: CGFloat, secure: Bool = false, mono: Bool = false) -> NSTextField {
        let f: NSTextField = secure ? NSSecureTextField() : NSTextField()
        f.placeholderString = placeholder
        f.font = mono ? Theme.mono(12) : Theme.font(13)
        f.translatesAutoresizingMaskIntoConstraints = false
        f.widthAnchor.constraint(equalToConstant: width).isActive = true
        f.bezelStyle = .roundedBezel
        f.controlSize = .large
        f.lineBreakMode = .byTruncatingTail
        f.cell?.isScrollable = true
        f.cell?.usesSingleLineMode = true
        f.delegate = self
        return f
    }

    func showError(_ l: NSTextField, _ msg: String?) {
        l.stringValue = msg ?? ""
        l.isHidden = (msg ?? "").isEmpty
    }

    /// 文本框失焦 / 回车时保存
    func controlTextDidEndEditing(_ obj: Notification) {
        if let f = obj.object as? NSTextField { fieldCommitted(f) }
    }

    func fieldCommitted(_ f: NSTextField) {}

    func confirm(_ message: String, info: String, button: String, then: @escaping () -> Void) {
        let a = NSAlert()
        a.messageText = message
        a.informativeText = info
        a.addButton(withTitle: button)
        a.addButton(withTitle: "取消")
        a.alertStyle = .warning
        if let w = window {
            a.beginSheetModal(for: w) { r in if r == .alertFirstButtonReturn { then() } }
        } else if a.runModal() == .alertFirstButtonReturn {
            then()
        }
    }
}

// MARK: - 1 通用

final class GeneralPane: SettingsPane {
    private let limit: NSTextField
    private let stepper = NSStepper()
    private let checkOnOpen = NSButton(checkboxWithTitle: "打开资源时自动检测有效性", target: nil, action: nil)
    private let historyButton = FlatButton("清除", style: .secondary)
    private let indexLabel = label("", size: 13)
    private let indexButton = FlatButton("清空索引", style: .danger)
    private let err = SettingsPane.makeError()

    override init() {
        limit = NSTextField()
        super.init()
        limit.font = Theme.font(13)
        limit.bezelStyle = .roundedBezel
        limit.controlSize = .large
        limit.alignment = .right
        limit.translatesAutoresizingMaskIntoConstraints = false
        limit.widthAnchor.constraint(equalToConstant: 80).isActive = true
        limit.delegate = self
        limit.toolTip = "20～2000"
        let fmt = NumberFormatter()
        fmt.allowsFloats = false
        fmt.minimum = 20
        fmt.maximum = 2000
        limit.formatter = fmt
        stepper.minValue = 20
        stepper.maxValue = 2000
        stepper.increment = 50
        stepper.valueWraps = false
        stepper.target = self
        stepper.action = #selector(stepped)
        checkOnOpen.target = self
        checkOnOpen.action = #selector(toggleCheck)
        checkOnOpen.font = Theme.font(13)
        historyButton.target = self
        historyButton.action = #selector(clearHistory)
        historyButton.toolTip = "清除全部搜索历史"
        indexButton.target = self
        indexButton.action = #selector(clearIndex)
        indexButton.toolTip = "删除已缓存到本机的全部资源"
        let g = form([
            ("每次搜索最多显示", hstack([limit, stepper, label("条", size: 13, color: Theme.secondary)], spacing: 6)),
            ("资源详情", checkOnOpen),
            ("搜索历史", historyButton),
            ("本地索引", hstack([indexLabel, indexButton], spacing: 12)),
        ])
        content.addArrangedSubview(g)
        content.addArrangedSubview(err)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func reload() {
        Kernel.shared.call("settings.get") { [weak self] r in
            guard let self, case .success(let v) = r, let d = v as? JSON else { return }
            let n = (d["result_limit"] as? NSNumber)?.intValue ?? 300
            self.limit.integerValue = n
            self.stepper.integerValue = n
            self.checkOnOpen.state = (d["check_on_open"] as? Bool ?? true) ? .on : .off
        }
        loadIndex()
    }

    private func loadIndex() {
        Kernel.shared.call("index.stats") { [weak self] r in
            guard let self, case .success(let v) = r, let d = v as? JSON else { return }
            self.indexLabel.stringValue = "共 \((d["total"] as? NSNumber)?.intValue ?? 0) 条"
        }
    }

    private func save(_ p: JSON) {
        Kernel.shared.call("settings.set", p) { [weak self] r in
            guard let self else { return }
            switch r {
            case .success(let v):
                self.showError(self.err, nil)
                if let d = v as? JSON, let n = (d["result_limit"] as? NSNumber)?.intValue {
                    self.limit.integerValue = n
                    self.stepper.integerValue = n
                }
                self.onChanged?()
            case .failure(let e): self.showError(self.err, e.message)
            }
        }
    }

    override func fieldCommitted(_ f: NSTextField) {
        guard f === limit else { return }
        let n = max(20, min(2000, limit.integerValue))
        save(["result_limit": n])
    }

    /// 自测用：在输入框里填数字并提交
    func testSetLimit(_ n: Int) {
        limit.integerValue = n
        fieldCommitted(limit)
    }

    @objc private func stepped() {
        limit.integerValue = stepper.integerValue
        save(["result_limit": stepper.integerValue])
    }

    @objc private func toggleCheck() {
        save(["check_on_open": checkOnOpen.state == .on])
    }

    @objc private func clearHistory() {
        Kernel.shared.call("history.clear") { [weak self] r in
            guard let self else { return }
            if case .failure(let e) = r { self.showError(self.err, e.message) } else { self.historyButton.flash("已清除"); self.onChanged?() }
        }
    }

    @objc private func clearIndex() {
        confirm("清空本地索引？", info: "本机缓存的资源会全部删除，之后的搜索会重新从频道获取。", button: "清空") { [weak self] in
            Kernel.shared.call("index.clear") { r in
                guard let self else { return }
                switch r {
                case .success: self.indexButton.flash("已清空"); self.loadIndex()
                case .failure(let e): self.showError(self.err, e.message)
                }
            }
        }
    }
}

// MARK: - 2 网络

final class NetworkPane: SettingsPane {
    private let rSystem = NSButton(radioButtonWithTitle: "跟随系统", target: nil, action: nil)
    private let rNone = NSButton(radioButtonWithTitle: "不使用代理", target: nil, action: nil)
    private let rCustom = NSButton(radioButtonWithTitle: "自定义", target: nil, action: nil)
    private var proxy: NSTextField!
    private let systemLabel = label("", size: 13, selectable: true)
    private let effectiveLabel = label("", size: 13, selectable: true)
    private let testButton = FlatButton("测试连接", style: .secondary)
    private let testSpin = spinner()
    private let testResult = label("", size: 12, color: Theme.secondary, lines: 0, selectable: true)
    private let err = SettingsPane.makeError()
    private var proxyRow: NSGridRow!

    override init() {
        super.init()
        proxy = textField("http://127.0.0.1:7890 或 socks5://127.0.0.1:1080", width: 340, mono: true)
        for b in [rSystem, rNone, rCustom] {
            b.target = self
            b.action = #selector(modeChanged(_:))
            b.font = Theme.font(13)
        }
        testButton.target = self
        testButton.action = #selector(test)
        testButton.toolTip = "用第一个启用的频道试一次"
        testResult.preferredMaxLayoutWidth = 380
        let g = form([
            ("代理", vstack([rSystem, rNone, rCustom], spacing: 8)),
            ("代理地址", proxy),
            ("系统代理", systemLabel),
            ("当前生效", effectiveLabel),
            ("", vstack([hstack([testButton, testSpin], spacing: 8), testResult], spacing: 8)),
        ])
        g.row(at: 0).yPlacement = .top
        proxyRow = g.row(at: 1)
        content.addArrangedSubview(g)
        content.addArrangedSubview(err)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func reload() {
        Kernel.shared.call("settings.get") { [weak self] r in
            guard let self, case .success(let v) = r, let d = v as? JSON else { return }
            self.apply(d)
        }
    }

    private func apply(_ d: JSON) {
        let mode = d["proxy_mode"] as? String ?? "system"
        rSystem.state = mode == "system" ? .on : .off
        rNone.state = mode == "none" ? .on : .off
        rCustom.state = mode == "custom" ? .on : .off
        if window?.firstResponder !== proxy.currentEditor() { proxy.stringValue = d["proxy_url"] as? String ?? "" }
        proxyRow.isHidden = mode != "custom"
        systemLabel.stringValue = (d["system_proxy"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "无"
        effectiveLabel.stringValue = (d["effective_proxy"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "直连"
    }

    private func save(_ p: JSON) {
        Kernel.shared.call("settings.set", p) { [weak self] r in
            guard let self else { return }
            switch r {
            case .success(let v):
                self.showError(self.err, nil)
                if let d = v as? JSON { self.apply(d) }
                self.onChanged?()
            case .failure(let e):
                self.showError(self.err, e.message)
            }
        }
    }

    /// 自测用：选「自定义」并填地址；mode 为 nil 时只填地址
    func testSetProxy(mode: String, url: String?) {
        if let url { proxy.stringValue = url }
        let b = mode == "none" ? rNone : mode == "custom" ? rCustom : rSystem
        b.state = .on
        modeChanged(b)
    }
    var testError: String { err.isHidden ? "" : err.stringValue }

    @objc private func modeChanged(_ sender: NSButton) {
        let mode = sender === rNone ? "none" : sender === rCustom ? "custom" : "system"
        proxyRow.isHidden = mode != "custom"
        if mode == "custom" {
            save(["proxy_mode": mode, "proxy_url": proxy.stringValue])
            window?.makeFirstResponder(proxy)
        } else {
            save(["proxy_mode": mode])
        }
    }

    override func fieldCommitted(_ f: NSTextField) {
        guard f === proxy else { return }
        save(["proxy_mode": "custom", "proxy_url": proxy.stringValue])
    }

    @objc private func test() {
        testButton.isEnabled = false
        testSpin.startAnimation(nil)
        testResult.stringValue = ""
        Kernel.shared.call("channels.list") { [weak self] r in
            guard let self else { return }
            let first = ((try? r.get()) as? [JSON])?.first { $0["enabled"] as? Bool == true }
            guard let id = first?["id"] as? String else {
                self.finishTest("没有启用的频道", ok: false)
                return
            }
            Kernel.shared.call("channels.test", ["id": id]) { [weak self] r in
                guard let self else { return }
                switch r {
                case .success(let v):
                    let d = v as? JSON ?? [:]
                    if d["ok"] as? Bool == true {
                        self.finishTest("连接正常：@\(id) 返回 \((d["resources"] as? NSNumber)?.intValue ?? 0) 条资源", ok: true)
                    } else {
                        self.finishTest("@\(id)：\(d["error"] as? String ?? "失败")", ok: false)
                    }
                case .failure(let e): self.finishTest(e.message, ok: false)
                }
            }
        }
    }

    private func finishTest(_ s: String, ok: Bool) {
        testButton.isEnabled = true
        testSpin.stopAnimation(nil)
        testResult.stringValue = s
        testResult.textColor = ok ? Theme.accent : Theme.invalid
    }
}

// MARK: - 3 频道

final class ChannelsPane: SettingsPane, NSTableViewDataSource, NSTableViewDelegate {
    private var channels: [JSON] = []
    private let table = NSTableView()
    private var input: NSTextField!
    private let addButton = FlatButton("添加", style: .primary)
    private let removeButton = FlatButton("删除", style: .secondary)
    private let testButton = FlatButton("测试", style: .secondary)
    private let resetButton = FlatButton("恢复默认", style: .secondary)
    private let testSpin = spinner()
    private let result = label("", size: 12, color: Theme.secondary, lines: 0, selectable: true)

    override init() {
        super.init()
        content.edgeInsets = NSEdgeInsets(top: 20, left: 24, bottom: 20, right: 24)
        content.spacing = 12
        let cols: [(String, String, CGFloat)] = [("enabled", "启用", 44), ("name", "频道", 200), ("count", "已索引", 70), ("last", "上次结果", 260)]
        for (id, title, w) in cols {
            let c = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(id))
            c.title = title
            c.width = w
            c.minWidth = w * 0.6
            if id == "count" { c.headerCell.alignment = .right }
            table.addTableColumn(c)
        }
        table.style = .fullWidth
        table.rowHeight = 28
        table.usesAlternatingRowBackgroundColors = false
        table.backgroundColor = Theme.card
        table.gridStyleMask = []
        table.dataSource = self
        table.delegate = self
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        let sv = NSScrollView()
        sv.documentView = table
        sv.hasVerticalScroller = true
        sv.autohidesScrollers = true
        sv.borderType = .lineBorder
        sv.translatesAutoresizingMaskIntoConstraints = false
        sv.heightAnchor.constraint(equalToConstant: 300).isActive = true
        content.addArrangedSubview(sv)
        sv.widthAnchor.constraint(equalTo: content.widthAnchor, constant: -48).isActive = true

        input = textField("频道名或 t.me 链接", width: 240)
        addButton.target = self
        addButton.action = #selector(add)
        removeButton.target = self
        removeButton.action = #selector(remove)
        testButton.target = self
        testButton.action = #selector(test)
        resetButton.target = self
        resetButton.action = #selector(reset)
        resetButton.toolTip = "删除所有自定义频道，换回内置的默认列表"
        removeButton.isEnabled = false
        testButton.isEnabled = false
        let row = hstack([input, addButton, NSView(), testSpin, removeButton, testButton, resetButton], spacing: 8)
        content.addArrangedSubview(row)
        row.widthAnchor.constraint(equalTo: content.widthAnchor, constant: -48).isActive = true
        result.preferredMaxLayoutWidth = 600
        content.addArrangedSubview(result)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func reload() {
        Kernel.shared.call("channels.list") { [weak self] r in self?.handle(r) }
    }

    private func handle(_ r: Result<Any, KernelError>, success: String? = nil) {
        switch r {
        case .success(let v):
            if let list = v as? [JSON] {
                let sel = table.selectedRow >= 0 && table.selectedRow < channels.count ? channels[table.selectedRow]["id"] as? String : nil
                channels = list
                table.reloadData()
                if let sel, let i = channels.firstIndex(where: { $0["id"] as? String == sel }) {
                    table.selectRowIndexes(IndexSet(integer: i), byExtendingSelection: false)
                }
                updateButtons()
            }
            if let success { setResult(success, ok: true) }
            onChanged?()
        case .failure(let e):
            setResult(e.message, ok: false)
        }
    }

    private func setResult(_ s: String, ok: Bool) {
        result.stringValue = s
        result.textColor = ok ? Theme.accent : Theme.invalid
    }

    private func updateButtons() {
        let has = table.selectedRow >= 0
        removeButton.isEnabled = has
        testButton.isEnabled = has
    }

    func numberOfRows(in tableView: NSTableView) -> Int { channels.count }

    func tableViewSelectionDidChange(_ notification: Notification) { updateButtons() }

    func tableView(_ tableView: NSTableView, viewFor col: NSTableColumn?, row: Int) -> NSView? {
        let c = channels[row]
        let id = c["id"] as? String ?? ""
        switch col?.identifier.rawValue {
        case "enabled":
            let b = NSButton(checkboxWithTitle: "", target: self, action: #selector(toggle(_:)))
            b.state = (c["enabled"] as? Bool ?? false) ? .on : .off
            b.identifier = NSUserInterfaceItemIdentifier(id)
            return centered(b, leading: 14)
        case "name":
            let name = c["name"] as? String ?? id
            let t = label(name == id ? "@\(id)" : "\(name)（@\(id)）", size: 13)
            t.toolTip = "https://t.me/s/\(id)"
            return centered(t)
        case "count":
            let t = label("\((c["resource_count"] as? NSNumber)?.intValue ?? 0)", size: 13, color: Theme.secondary)
            t.alignment = .right
            return centered(t, trailing: true)
        default:
            if let e = c["last_error"] as? String, !e.isEmpty {
                let t = label(e, size: 12, color: Theme.invalid)
                t.toolTip = e
                return centered(t)
            }
            let s = Fmt.dateTime(c["last_synced"] as? String)
            return centered(label(s.isEmpty ? "—" : s, size: 12, color: Theme.secondary))
        }
    }

    private func centered(_ v: NSView, leading: CGFloat = 6, trailing: Bool = false) -> NSView {
        let wrap = NSTableCellView()
        wrap.addSubview(v)
        v.translatesAutoresizingMaskIntoConstraints = false
        var cs = [v.centerYAnchor.constraint(equalTo: wrap.centerYAnchor)]
        if trailing {
            cs.append(v.trailingAnchor.constraint(equalTo: wrap.trailingAnchor, constant: -8))
            cs.append(v.leadingAnchor.constraint(greaterThanOrEqualTo: wrap.leadingAnchor, constant: 4))
        } else {
            cs.append(v.leadingAnchor.constraint(equalTo: wrap.leadingAnchor, constant: leading))
            cs.append(v.trailingAnchor.constraint(lessThanOrEqualTo: wrap.trailingAnchor, constant: -6))
        }
        NSLayoutConstraint.activate(cs)
        return wrap
    }

    @objc private func toggle(_ sender: NSButton) {
        guard let id = sender.identifier?.rawValue else { return }
        Kernel.shared.call("channels.set_enabled", ["id": id, "enabled": sender.state == .on]) { [weak self] r in self?.handle(r) }
    }

    override func fieldCommitted(_ f: NSTextField) {
        // 回车直接添加；单纯失焦不添加
        if f === input, let ev = NSApp.currentEvent, ev.type == .keyDown, ev.keyCode == 36 || ev.keyCode == 76 { add() }
    }

    /// 自测用
    func testAdd(_ id: String) { input.stringValue = id; add() }
    func testRemove(_ id: String) {
        if let i = channels.firstIndex(where: { $0["id"] as? String == id }) {
            table.selectRowIndexes(IndexSet(integer: i), byExtendingSelection: false)
            remove()
        }
    }
    var testResult: String { result.stringValue }

    @objc private func add() {
        let s = input.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty else { return }
        Kernel.shared.call("channels.add", ["id": s]) { [weak self] r in
            guard let self else { return }
            if case .success = r { self.input.stringValue = "" }
            self.handle(r, success: "已添加")
        }
    }

    private var selectedId: String? {
        table.selectedRow >= 0 && table.selectedRow < channels.count ? channels[table.selectedRow]["id"] as? String : nil
    }

    @objc private func remove() {
        guard let id = selectedId else { return }
        Kernel.shared.call("channels.remove", ["id": id]) { [weak self] r in self?.handle(r, success: "已删除 @\(id)") }
    }

    @objc private func test() {
        guard let id = selectedId else { return }
        testSpin.startAnimation(nil)
        testButton.isEnabled = false
        result.stringValue = ""
        Kernel.shared.call("channels.test", ["id": id]) { [weak self] r in
            guard let self else { return }
            self.testSpin.stopAnimation(nil)
            self.updateButtons()
            switch r {
            case .success(let v):
                let d = v as? JSON ?? [:]
                if d["ok"] as? Bool == true {
                    self.setResult("@\(id) 可用，返回 \((d["resources"] as? NSNumber)?.intValue ?? 0) 条资源", ok: true)
                } else {
                    self.setResult("@\(id)：\(d["error"] as? String ?? "失败")", ok: false)
                }
                self.reload()
            case .failure(let e): self.setResult(e.message, ok: false)
            }
        }
    }

    @objc private func reset() {
        confirm("恢复默认频道？", info: "自定义添加的频道会被删除，换回内置的默认列表。", button: "恢复默认") { [weak self] in
            Kernel.shared.call("channels.reset") { r in self?.handle(r, success: "已恢复默认频道") }
        }
    }
}

// MARK: - 4 我的网盘

final class DrivesPane: SettingsPane {
    private var blocks: [String: DriveBlock] = [:]
    private let stack = vstack([], spacing: 14)

    override init() {
        super.init()
        content.edgeInsets = NSEdgeInsets()
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.translatesAutoresizingMaskIntoConstraints = false
        let doc = FlippedView()
        doc.translatesAutoresizingMaskIntoConstraints = false
        scroll.documentView = doc
        doc.addSubview(stack)
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 28, bottom: 24, right: 28)
        NSLayoutConstraint.activate([
            doc.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            doc.trailingAnchor.constraint(equalTo: scroll.contentView.trailingAnchor),
            doc.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            stack.leadingAnchor.constraint(equalTo: doc.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: doc.trailingAnchor),
            stack.topAnchor.constraint(equalTo: doc.topAnchor),
            stack.bottomAnchor.constraint(equalTo: doc.bottomAnchor),
        ])
        content.removeFromSuperview()
        pin(scroll)
        stack.addArrangedSubview(note("配置并启用后，「获取链接」会先转存到自己的网盘再分享。"))
    }

    required init?(coder: NSCoder) { fatalError() }

    /// 自测用：改目标目录并保存
    func testSetFolder(_ provider: String, _ folder: String) {
        blocks[provider]?.testSetFolder(folder)
    }

    override func reload() {
        Kernel.shared.call("drives.list") { [weak self] r in
            guard let self, case .success(let v) = r, let list = v as? [JSON] else { return }
            for d in list {
                guard let p = d["provider"] as? String else { continue }
                let b: DriveBlock
                if let x = self.blocks[p] {
                    b = x
                } else {
                    b = DriveBlock(provider: p, keys: (d["fields"] as? [JSON] ?? []).compactMap { $0["key"] as? String })
                    b.onChanged = { [weak self] in self?.onChanged?() }
                    self.blocks[p] = b
                    self.stack.addArrangedSubview(b)
                    b.widthAnchor.constraint(equalTo: self.stack.widthAnchor, constant: -56).isActive = true
                }
                b.apply(d)
            }
        }
    }
}

private final class DriveBlock: BoxView, NSTextFieldDelegate {
    var onChanged: (() -> Void)?
    let provider: String
    private let title = label("", size: 14, weight: .semibold)
    private let status = label("", size: 12, color: Theme.secondary)
    private let toggle = NSSwitch()
    private var fields: [String: NSTextField] = [:]
    private let folder = NSTextField()
    private let saveButton = FlatButton("保存", style: .primary)
    private let testButton = FlatButton("测试", style: .secondary)
    private let spin = spinner()
    private let result = label("", size: 12, color: Theme.secondary, lines: 0, selectable: true)

    private static let names = ["cookie": "Cookie", "client_id": "Client ID", "device_id": "Device ID", "refresh_token": "Refresh Token"]

    init(provider: String, keys: [String]) {
        self.provider = provider
        super.init(fill: Theme.card, stroke: Theme.separator, radius: 12)
        toggle.target = self
        toggle.action = #selector(toggled)
        toggle.controlSize = .small
        let head = hstack([title, status, NSView(), label("启用", size: 12, color: Theme.secondary), toggle], spacing: 8)
        var rows: [[NSView]] = []
        for k in keys {
            let f = NSSecureTextField()
            setup(f, width: 360)
            fields[k] = f
            rows.append([rowLabel(DriveBlock.names[k] ?? k), f])
        }
        setup(folder, width: 360)
        rows.append([rowLabel("目标目录"), folder])
        let grid = NSGridView(views: rows)
        grid.translatesAutoresizingMaskIntoConstraints = false
        grid.rowSpacing = 10
        grid.columnSpacing = 12
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 0).width = 100
        grid.rowAlignment = .firstBaseline
        saveButton.target = self
        saveButton.action = #selector(save)
        testButton.target = self
        testButton.action = #selector(test)
        testButton.toolTip = "用保存的凭据登录一次，显示账号名"
        result.preferredMaxLayoutWidth = 420
        let buttons = hstack([saveButton, testButton, spin], spacing: 8)
        let col = vstack([head, grid, hstack([spacer(100), buttons], spacing: 12), result], spacing: 12)
        col.setCustomSpacing(4, after: buttons.superview ?? buttons)
        pin(col, insets: NSEdgeInsets(top: 14, left: 16, bottom: 14, right: 16))
        head.widthAnchor.constraint(equalTo: col.widthAnchor).isActive = true
        result.isHidden = true
    }

    required init?(coder: NSCoder) { fatalError() }

    private func spacer(_ w: CGFloat) -> NSView {
        let v = NSView()
        v.translatesAutoresizingMaskIntoConstraints = false
        v.widthAnchor.constraint(equalToConstant: w).isActive = true
        return v
    }

    private func rowLabel(_ s: String) -> NSTextField {
        let l = label(s, size: 13)
        l.alignment = .right
        return l
    }

    private func setup(_ f: NSTextField, width: CGFloat) {
        f.font = Theme.font(13)
        f.bezelStyle = .roundedBezel
        f.controlSize = .large
        f.translatesAutoresizingMaskIntoConstraints = false
        f.widthAnchor.constraint(equalToConstant: width).isActive = true
        f.cell?.isScrollable = true
        f.cell?.usesSingleLineMode = true
        f.delegate = self
    }

    func apply(_ d: JSON) {
        title.stringValue = d["name"] as? String ?? provider
        toggle.state = (d["enabled"] as? Bool ?? false) ? .on : .off
        let configured = d["configured"] as? Bool ?? false
        let active = d["active"] as? Bool ?? false
        status.stringValue = active ? "已启用" : configured ? "已配置，未启用" : "未配置"
        status.textColor = active ? Theme.accent : Theme.secondary
        for f in d["fields"] as? [JSON] ?? [] {
            guard let k = f["key"] as? String, let tf = fields[k] else { continue }
            let set = f["set"] as? Bool ?? false
            tf.placeholderString = set ? "已保存，留空不修改" : "粘贴 \(DriveBlock.names[k] ?? k)"
        }
        if window?.firstResponder !== folder.currentEditor() { folder.stringValue = d["folder"] as? String ?? "" }
        folder.placeholderString = d["folder_hint"] as? String ?? ""
        folder.toolTip = folder.placeholderString
    }

    private func setResult(_ s: String, ok: Bool) {
        result.isHidden = s.isEmpty
        result.stringValue = s
        result.textColor = ok ? Theme.accent : Theme.invalid
    }

    private func call(_ p: JSON, done: String?) {
        Kernel.shared.call("drives.set", p) { [weak self] r in
            guard let self else { return }
            switch r {
            case .success(let v):
                if let list = v as? [JSON], let d = list.first(where: { $0["provider"] as? String == self.provider }) { self.apply(d) }
                if let done { self.setResult(done, ok: true) }
                self.onChanged?()
            case .failure(let e): self.setResult(e.message, ok: false)
            }
        }
    }

    func testSetFolder(_ f: String) {
        folder.stringValue = f
        save()
    }

    @objc private func toggled() {
        call(["provider": provider, "enabled": toggle.state == .on], done: nil)
    }

    @objc private func save() {
        var p: JSON = ["provider": provider, "enabled": toggle.state == .on, "folder": folder.stringValue]
        for (k, f) in fields where !f.stringValue.isEmpty { p[k] = f.stringValue }
        call(p, done: "已保存")
        for f in fields.values { f.stringValue = "" }
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        // 目标目录失焦即保存；凭据要点「保存」
        if (obj.object as? NSTextField) === folder {
            call(["provider": provider, "folder": folder.stringValue], done: nil)
        }
    }

    @objc private func test() {
        spin.startAnimation(nil)
        testButton.isEnabled = false
        setResult("", ok: true)
        Kernel.shared.call("drives.test", ["provider": provider]) { [weak self] r in
            guard let self else { return }
            self.spin.stopAnimation(nil)
            self.testButton.isEnabled = true
            switch r {
            case .success(let v):
                let acc = (v as? JSON)?["account"] as? String ?? ""
                self.setResult(acc.isEmpty ? "连接正常" : "连接正常：\(acc)", ok: true)
            case .failure(let e): self.setResult(e.message, ok: false)
            }
        }
    }
}

// MARK: - 5 MCP

final class MCPPane: SettingsPane {
    private var status: JSON = [:]
    private let stdioField = label("", size: 12, lines: 0, selectable: true)
    private let stdioCopy = FlatButton("复制配置", style: .secondary, symbol: "doc.on.doc")
    private let toggle = NSSwitch()
    private let state = label("", size: 12, color: Theme.secondary)
    private var port: NSTextField!
    private let urlField = label("", size: 12, selectable: true)
    private let tokenField = label("", size: 12, selectable: true)
    private let showToken = FlatButton("显示", style: .link)
    private let copyToken = FlatButton("复制", style: .link)
    private let resetToken = FlatButton("重置", style: .link)
    private let httpCopy = FlatButton("复制配置", style: .secondary, symbol: "doc.on.doc")
    private let err = SettingsPane.makeError()
    private var tokenVisible = false
    private var listener: UUID?

    override init() {
        super.init()
        stdioField.font = Theme.mono(12)
        stdioField.lineBreakMode = .byCharWrapping
        stdioField.preferredMaxLayoutWidth = 440
        urlField.font = Theme.mono(12)
        tokenField.font = Theme.mono(12)
        stdioCopy.target = self
        stdioCopy.action = #selector(copyStdio)
        stdioCopy.toolTip = "复制给 AI 客户端用的 mcpServers 配置"
        toggle.target = self
        toggle.action = #selector(toggled)
        toggle.controlSize = .small
        port = textField("17321", width: 90)
        port.alignment = .right
        showToken.target = self
        showToken.action = #selector(toggleToken)
        copyToken.target = self
        copyToken.action = #selector(copyTokenValue)
        resetToken.target = self
        resetToken.action = #selector(reset)
        resetToken.tint = Theme.invalid
        resetToken.toolTip = "生成新令牌，旧令牌立即失效"
        httpCopy.target = self
        httpCopy.action = #selector(copyHTTP)
        httpCopy.toolTip = "复制给 AI 客户端用的 mcpServers 配置（含令牌）"
        [showToken, copyToken, resetToken].forEach { $0.fontSize = 12 }

        content.addArrangedSubview(section("本机程序（stdio）"))
        let g1 = form([
            ("命令", stdioField),
            ("", stdioCopy),
        ])
        g1.row(at: 0).yPlacement = .top
        content.addArrangedSubview(g1)
        content.addArrangedSubview(section("HTTP 服务"))
        let g2 = form([
            ("开启", hstack([toggle, state], spacing: 10)),
            ("端口", port),
            ("地址", urlField),
            ("令牌", hstack([tokenField, showToken, copyToken, resetToken], spacing: 10)),
            ("", httpCopy),
        ])
        content.addArrangedSubview(g2)
        content.addArrangedSubview(err)
        listener = Kernel.shared.addListener { [weak self] ev in
            if ev["type"] as? String == "mcp.status", let s = ev["status"] as? JSON { self?.apply(s) }
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit {
        if let listener { Kernel.shared.removeListener(listener) }
    }

    private func section(_ s: String) -> NSView {
        let l = label(s, size: 13, weight: .semibold)
        let line = separatorLine()
        let v = vstack([l, line], spacing: 6, align: .leading)
        line.widthAnchor.constraint(equalToConstant: 616).isActive = true
        return v
    }

    override func reload() {
        Kernel.shared.call("mcp.status") { [weak self] r in
            if case .success(let v) = r, let d = v as? JSON { self?.apply(d) }
        }
    }

    private func apply(_ d: JSON) {
        status = d
        let running = d["running"] as? Bool ?? false
        let enabled = d["enabled"] as? Bool ?? false
        stdioField.stringValue = d["stdio_command"] as? String ?? ""
        toggle.state = running ? .on : .off
        state.stringValue = running ? "运行中" : enabled ? "未运行（端口被占用？）" : "已关闭"
        state.textColor = running ? Theme.accent : Theme.secondary
        if window?.firstResponder !== port.currentEditor() { port.stringValue = "\((d["port"] as? NSNumber)?.intValue ?? 17321)" }
        urlField.stringValue = d["url"] as? String ?? ""
        let token = d["token"] as? String ?? ""
        tokenField.stringValue = token.isEmpty ? "（开启后生成）" : tokenVisible ? token : String(repeating: "•", count: 16)
        showToken.title = tokenVisible ? "隐藏" : "显示"
        [showToken, copyToken, resetToken].forEach { $0.isEnabled = !token.isEmpty }
    }

    private func handle(_ r: Result<Any, KernelError>) {
        switch r {
        case .success(let v):
            showError(err, nil)
            if let d = v as? JSON { apply(d) }
        case .failure(let e):
            showError(err, e.message)
            reload()
        }
    }

    @objc private func toggled() {
        if toggle.state == .on {
            Kernel.shared.call("mcp.start", ["port": port.integerValue]) { [weak self] r in self?.handle(r) }
        } else {
            Kernel.shared.call("mcp.stop") { [weak self] r in self?.handle(r) }
        }
    }

    override func fieldCommitted(_ f: NSTextField) {
        guard f === port else { return }
        let p = port.integerValue
        guard p > 0 && p < 65536 else {
            showError(err, "端口要在 1～65535 之间")
            return
        }
        if status["running"] as? Bool == true && (status["port"] as? NSNumber)?.intValue != p {
            Kernel.shared.call("mcp.start", ["port": p]) { [weak self] r in self?.handle(r) }
        }
    }

    /// 自测用：开 / 关 HTTP 服务
    func testToggle(_ on: Bool) {
        toggle.state = on ? .on : .off
        toggled()
    }

    @objc private func toggleToken() {
        tokenVisible.toggle()
        apply(status)
    }

    @objc private func copyTokenValue() {
        Clipboard.copy(status["token"] as? String ?? "")
        copyToken.flash()
    }

    @objc private func reset() {
        confirm("重置令牌？", info: "已经配置了旧令牌的 AI 客户端需要换成新令牌。", button: "重置") { [weak self] in
            Kernel.shared.call("mcp.reset_token") { r in self?.handle(r) }
        }
    }

    private func json(_ o: Any) -> String {
        guard let d = try? JSONSerialization.data(withJSONObject: o, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]) else { return "" }
        return String(data: d, encoding: .utf8) ?? ""
    }

    @objc private func copyStdio() {
        let cmd = status["stdio_command"] as? String ?? ""
        Clipboard.copy(json(["mcpServers": ["lemon-tvs": ["command": cmd, "args": ["mcp"]]]]))
        stdioCopy.flash()
    }

    @objc private func copyHTTP() {
        let url = status["url"] as? String ?? ""
        let token = status["token"] as? String ?? ""
        Clipboard.copy(json(["mcpServers": ["lemon-tvs": ["type": "http", "url": url, "headers": ["Authorization": "Bearer \(token)"]]]]))
        httpCopy.flash()
    }
}

// MARK: - 6 关于

final class AboutPane: SettingsPane {
    private let icon = NSImageView()
    private let version = label("", size: 13, color: Theme.secondary, selectable: true)
    private let dataDir = label("", size: 12, lines: 0, selectable: true)
    private static let repo = "https://github.com/LemonITCN/lemon-tvs"

    override init() {
        super.init()
        content.alignment = .centerX
        content.edgeInsets = NSEdgeInsets(top: 36, left: 40, bottom: 24, right: 40)
        // 打包后的 .app 用程序图标；直接跑可执行文件时没有图标，用界面标志代替
        icon.image = Bundle.main.bundleURL.pathExtension == "app" ? NSApp.applicationIconImage : (Theme.markImage(128) ?? NSApp.applicationIconImage)
        icon.imageScaling = .scaleProportionallyUpOrDown
        icon.translatesAutoresizingMaskIntoConstraints = false
        icon.widthAnchor.constraint(equalToConstant: 96).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 96).isActive = true
        let name = label("柠檬影视库", size: 20, weight: .semibold)
        let en = label("LemonTVs", size: 13, color: Theme.secondary)
        dataDir.font = Theme.mono(11)
        dataDir.alignment = .center
        dataDir.textColor = Theme.secondary
        dataDir.lineBreakMode = .byCharWrapping
        dataDir.preferredMaxLayoutWidth = 520
        let reveal = FlatButton("在访达中显示", style: .secondary, symbol: "folder", target: self, action: #selector(revealData))
        let link = FlatButton(AboutPane.repo, style: .link, target: self, action: #selector(openRepo))
        link.fontSize = 12
        let disclaimer = label("资源均来自公开网络分享，本程序只做检索，不存储任何文件。", size: 12, color: Theme.secondary, lines: 0)
        disclaimer.alignment = .center
        disclaimer.preferredMaxLayoutWidth = 520
        let dataTitle = label("数据目录", size: 12, weight: .semibold, color: Theme.secondary)
        [icon, name, en, version, dataTitle, dataDir, reveal, link, disclaimer].forEach { content.addArrangedSubview($0) }
        content.setCustomSpacing(12, after: icon)
        content.setCustomSpacing(2, after: name)
        content.setCustomSpacing(4, after: en)
        content.setCustomSpacing(28, after: version)
        content.setCustomSpacing(4, after: dataTitle)
        content.setCustomSpacing(10, after: dataDir)
        content.setCustomSpacing(24, after: reveal)
        content.setCustomSpacing(24, after: link)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func reload() {
        let info = Kernel.shared.info
        let v = info["version"] as? String ?? Kernel.version
        let build = Bundle.main.infoDictionary?["CFBundleVersion"] as? String
        version.stringValue = build.map { "版本 \(v)（\($0)）" } ?? "版本 \(v)"
        dataDir.stringValue = info["data_dir"] as? String ?? ""
    }

    @objc private func revealData() {
        let d = Kernel.shared.info["data_dir"] as? String ?? ""
        guard !d.isEmpty else { return }
        NSWorkspace.shared.selectFile(nil, inFileViewerRootedAtPath: d)
    }

    @objc private func openRepo() { openURL(AboutPane.repo) }
}
