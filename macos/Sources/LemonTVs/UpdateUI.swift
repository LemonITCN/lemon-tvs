import AppKit

// 自动更新（docs/api.md「自动更新」，docs/design.md 设置「更新」与「更新提示」）：
// UpdateState 保存最近一次 UpdateInfo 并转发 update.status 事件；设置的「更新」页与主窗口状态栏胶囊都订阅它。

/// 最近一次 UpdateInfo（主线程）
final class UpdateState {
    static let shared = UpdateState()

    private(set) var info: JSON = [:]
    private var observers: [UUID: (JSON) -> Void] = [:]
    /// 本次运行已提示过（点过或关过）的版本 / 失败记录，不再出现胶囊
    var seen: Set<String> = []

    private init() {
        Kernel.shared.addListener { [weak self] ev in
            if ev["type"] as? String == "update.status", let s = ev["status"] as? JSON { self?.apply(s) }
        }
    }

    func apply(_ d: JSON) {
        info = d
        for f in observers.values { f(d) }
    }

    @discardableResult
    func observe(_ f: @escaping (JSON) -> Void) -> UUID {
        let id = UUID()
        observers[id] = f
        return id
    }

    func remove(_ id: UUID) { observers[id] = nil }

    func refresh() {
        Kernel.shared.call("update.status") { [weak self] r in
            if case .success(let v) = r, let d = v as? JSON { self?.apply(d) }
        }
    }

    /// 内核调用后用返回的 UpdateInfo 刷新；失败交给 onError
    func call(_ method: String, onError: ((String) -> Void)? = nil) {
        Kernel.shared.call(method) { [weak self] r in
            switch r {
            case .success(let v): if let d = v as? JSON { self?.apply(d) }
            case .failure(let e): onError?(e.message)
            }
        }
    }

    /// 状态栏要提示的内容：(键, 文字, 是否失败)；没有要提示的返回 nil
    var prompt: (key: String, text: String, failed: Bool)? {
        if let last = info["last_result"] as? JSON, last["ok"] as? Bool == false {
            let key = "fail:\(last["to"] as? String ?? ""):\(last["at"] as? String ?? "")"
            if !seen.contains(key) { return (key, "更新没有完成", true) }
        }
        if info["available"] as? Bool == true, let v = info["latest"] as? String, !v.isEmpty {
            let key = "new:\(v)"
            if !seen.contains(key) { return (key, "新版本 \(v)", false) }
        }
        return nil
    }
}

enum ByteFmt {
    static func size(_ n: Int64) -> String {
        let f = ByteCountFormatter()
        f.countStyle = .file
        return f.string(fromByteCount: n)
    }
}

/// 状态栏右侧的小胶囊提示（不弹窗、不抢焦点）
final class UpdatePill: NSControl {
    var text = "" { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    var failed = false { didSet { needsDisplay = true } }
    private let pillFont = Theme.font(11, .medium)
    private var hovering = false

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
        toolTip = "打开设置中的「更新」"
    }

    required init?(coder: NSCoder) { fatalError() }

    private var icon: NSImage? { Theme.symbol(failed ? "exclamationmark.triangle" : "arrow.down.circle", 10, .semibold) }

    override var intrinsicContentSize: NSSize {
        let w = (text as NSString).size(withAttributes: [.font: pillFont]).width.rounded(.up)
        return NSSize(width: w + 20 + 14, height: 20)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }
    override func mouseDown(with event: NSEvent) { sendAction(action, to: target) }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }

    override func draw(_ dirtyRect: NSRect) {
        let r = bounds.insetBy(dx: 0.5, dy: 0.5)
        let p = NSBezierPath(roundedRect: r, xRadius: r.height / 2, yRadius: r.height / 2)
        let fg = failed ? Theme.invalid : Theme.accent
        (failed ? Theme.invalid.withAlphaComponent(hovering ? 0.18 : 0.10) : (hovering ? Theme.highlightBg : Theme.selection)).setFill()
        p.fill()
        fg.withAlphaComponent(0.35).setStroke()
        p.lineWidth = 1
        p.stroke()
        var x: CGFloat = 9
        if let img = icon {
            let tinted = NSImage(size: img.size, flipped: false) { rect in
                img.draw(in: rect)
                fg.set()
                rect.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: NSRect(x: x, y: (bounds.height - img.size.height) / 2, width: img.size.width, height: img.size.height))
            x += img.size.width + 4
        }
        let attrs: [NSAttributedString.Key: Any] = [.font: pillFont, .foregroundColor: fg]
        let s = (text as NSString).size(withAttributes: attrs)
        (text as NSString).draw(at: NSPoint(x: x, y: (bounds.height - s.height) / 2), withAttributes: attrs)
    }
}

// MARK: - 设置「更新」页

final class UpdatePane: SettingsPane {
    private var info: JSON = [:]
    private var observer: UUID?

    // 顶部
    private let currentLabel = label("", size: 13, weight: .semibold)
    private let statusLabel = label("", size: 12, color: Theme.secondary, lines: 2, selectable: true)
    private let checkSpin = spinner()
    private let checkButton = FlatButton("检查更新", style: .secondary, symbol: "arrow.clockwise")
    private let infoButton = FlatButton("", style: .icon, symbol: "info.circle")

    // 上次失败
    private let failBox = BoxView(fill: Theme.invalid.withAlphaComponent(0.08), stroke: Theme.invalid.withAlphaComponent(0.35), radius: 8)
    private let failText = label("", size: 12, color: Theme.invalid, lines: 3, selectable: true)
    private let failClose = FlatButton("", style: .icon, symbol: "xmark")

    // 新版本卡片
    private let card = BoxView(fill: Theme.card, stroke: Theme.separator, radius: 12)
    private let versionLabel = label("", size: 14, weight: .semibold)
    private let dateLabel = label("", size: 12, color: Theme.secondary)
    private let notesView = NSTextView()
    private let notesScroll = NSScrollView()
    private let downloadButton = FlatButton("下载更新", style: .primary, symbol: "arrow.down.circle")
    private let installButton = FlatButton("重启并安装", style: .primary, symbol: "arrow.triangle.2.circlepath")
    private let cancelButton = FlatButton("取消", style: .secondary)
    private let progress = NSProgressIndicator()
    private let progressLabel = label("", size: 12, color: Theme.secondary)
    private let actionError = label("", size: 12, color: Theme.invalid, lines: 3, selectable: true)
    private let reasonLabel = label("", size: 12, color: Theme.secondary, lines: 3, selectable: true)
    private let openPage = FlatButton("打开下载页", style: .secondary, symbol: "safari")
    private let commandBox = BoxView(fill: Theme.windowBg, stroke: Theme.separator, radius: 8)
    private let commandLabel = label("", size: 12, lines: 0, selectable: true)
    private let commandCopy = FlatButton("复制", style: .secondary, symbol: "doc.on.doc")
    private var actionRow: NSStackView!

    // 自动检查
    private let autoSwitch = NSSwitch()
    private let err = SettingsPane.makeError()
    private var popover: NSPopover?
    private var installing = false

    override init() {
        super.init()
        let width: CGFloat = 616

        checkButton.target = self
        checkButton.action = #selector(check)
        infoButton.target = self
        infoButton.action = #selector(showInfo)
        infoButton.tint = Theme.secondary
        infoButton.toolTip = "关于在线更新"
        let header = hstack([currentLabel, infoButton, NSView(), checkSpin, checkButton], spacing: 6)
        header.widthAnchor.constraint(equalToConstant: width).isActive = true
        statusLabel.preferredMaxLayoutWidth = width

        // 失败提示条
        failText.preferredMaxLayoutWidth = width - 70
        failClose.target = self
        failClose.action = #selector(dismissFailure)
        failClose.tint = Theme.invalid
        failClose.toolTip = "关闭"
        let failIcon = NSImageView(image: Theme.symbol("exclamationmark.triangle.fill", 13, .medium) ?? NSImage())
        failIcon.contentTintColor = Theme.invalid
        failIcon.translatesAutoresizingMaskIntoConstraints = false
        failIcon.setContentHuggingPriority(.required, for: .horizontal)
        let failRow = hstack([failIcon, failText, NSView(), failClose], spacing: 8, align: .top)
        failBox.pin(failRow, insets: NSEdgeInsets(top: 10, left: 12, bottom: 10, right: 8))
        failBox.widthAnchor.constraint(equalToConstant: width).isActive = true

        // 卡片：版本 + 日期 + 更新说明 + 操作
        notesView.isEditable = false
        notesView.isSelectable = true
        notesView.drawsBackground = false
        notesView.font = Theme.font(12)
        notesView.textColor = Theme.text
        notesView.textContainerInset = NSSize(width: 0, height: 2)
        notesView.isVerticallyResizable = true
        notesView.autoresizingMask = [.width]
        notesView.textContainer?.widthTracksTextView = true
        notesScroll.documentView = notesView
        notesScroll.hasVerticalScroller = true
        notesScroll.autohidesScrollers = true
        notesScroll.drawsBackground = false
        notesScroll.borderType = .noBorder
        notesScroll.translatesAutoresizingMaskIntoConstraints = false
        notesScroll.heightAnchor.constraint(equalToConstant: 132).isActive = true
        notesScroll.widthAnchor.constraint(equalToConstant: width - 32).isActive = true

        downloadButton.target = self
        downloadButton.action = #selector(download)
        installButton.target = self
        installButton.action = #selector(install)
        cancelButton.target = self
        cancelButton.action = #selector(cancel)
        openPage.target = self
        openPage.action = #selector(openRelease)
        progress.style = .bar
        progress.isIndeterminate = false
        progress.minValue = 0
        progress.maxValue = 1
        progress.controlSize = .small
        progress.translatesAutoresizingMaskIntoConstraints = false
        progress.widthAnchor.constraint(equalToConstant: 220).isActive = true
        progressLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        actionError.preferredMaxLayoutWidth = width - 32
        reasonLabel.preferredMaxLayoutWidth = width - 32
        actionRow = hstack([downloadButton, installButton, progress, progressLabel, cancelButton, openPage], spacing: 10)

        commandLabel.font = Theme.mono(12)
        commandLabel.lineBreakMode = .byCharWrapping
        commandLabel.preferredMaxLayoutWidth = width - 32 - 24 - 90
        commandCopy.target = self
        commandCopy.action = #selector(copyCommand)
        let cmdRow = hstack([commandLabel, NSView(), commandCopy], spacing: 8)
        commandBox.pin(cmdRow, insets: NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 8))
        commandBox.widthAnchor.constraint(equalToConstant: width - 32).isActive = true

        let titleRow = hstack([versionLabel, dateLabel], spacing: 10, align: .firstBaseline)
        let cardStack = vstack([titleRow, notesScroll, separatorLine(), actionRow, reasonLabel, actionError, commandBox], spacing: 10)
        cardStack.arrangedSubviews.forEach { if $0 is BoxView, $0 !== commandBox { $0.widthAnchor.constraint(equalToConstant: width - 32).isActive = true } }
        cardStack.setCustomSpacing(12, after: notesScroll)
        card.pin(cardStack, insets: NSEdgeInsets(top: 14, left: 16, bottom: 14, right: 16))
        card.widthAnchor.constraint(equalToConstant: width).isActive = true

        // 自动检查
        autoSwitch.controlSize = .small
        autoSwitch.target = self
        autoSwitch.action = #selector(toggleAuto)
        let autoRow = hstack([autoSwitch, label("自动检查更新", size: 13)], spacing: 10)
        autoRow.toolTip = "启动后与之后每天检查一次"

        [header, statusLabel, failBox, card, autoRow, err].forEach { content.addArrangedSubview($0) }
        content.setCustomSpacing(4, after: header)
        content.setCustomSpacing(16, after: statusLabel)

        observer = UpdateState.shared.observe { [weak self] d in self?.apply(d) }
        apply(UpdateState.shared.info)
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit {
        if let observer { UpdateState.shared.remove(observer) }
    }

    override func reload() {
        UpdateState.shared.refresh()
        Kernel.shared.call("settings.get") { [weak self] r in
            guard let self, case .success(let v) = r, let d = v as? JSON else { return }
            self.autoSwitch.state = (d["update_auto_check"] as? Bool ?? true) ? .on : .off
        }
        // 打开过「更新」页就不再在状态栏提示当前这一条
        if let p = UpdateState.shared.prompt { UpdateState.shared.seen.insert(p.key) }
    }

    private func str(_ k: String) -> String { info[k] as? String ?? "" }

    private func apply(_ d: JSON) {
        info = d
        let current = (d["current"] as? String) ?? (Kernel.shared.info["version"] as? String ?? Kernel.version)
        currentLabel.stringValue = "当前版本 \(current)"
        let checking = d["checking"] as? Bool ?? false
        if checking { checkSpin.startAnimation(nil) } else { checkSpin.stopAnimation(nil) }
        checkButton.isEnabled = !checking
        let available = d["available"] as? Bool ?? false
        let latest = str("latest")
        let error = str("error")
        let status: String
        if checking {
            status = "正在检查…"
        } else if !error.isEmpty {
            status = "检查失败：\(error)"
        } else if available {
            status = "发现新版本 \(latest)"
        } else if !latest.isEmpty {
            status = "已是最新版本"
        } else if d["checked_at"] as? String == nil {
            status = "还没有检查过更新"
        } else {
            status = "已是最新版本"
        }
        var line = status
        if !checking, let at = d["checked_at"] as? String {
            let t = Fmt.dateTime(at)
            if !t.isEmpty { line += " · 上次检查 \(t)" }
        }
        statusLabel.stringValue = line
        statusLabel.textColor = (!error.isEmpty && !checking) ? Theme.invalid : Theme.secondary

        // 上次失败
        if let last = d["last_result"] as? JSON, last["ok"] as? Bool == false {
            let to = last["to"] as? String ?? ""
            let msg = last["message"] as? String ?? ""
            failText.stringValue = "上次更新到 \(to) 没有完成：\(msg)"
            failBox.isHidden = false
        } else {
            failBox.isHidden = true
        }

        if let a = d["auto_check"] as? Bool { autoSwitch.state = a ? .on : .off }

        // 新版本卡片
        card.isHidden = !available
        guard available else { return }
        versionLabel.stringValue = "版本 \(latest)"
        let pub = str("published_at")
        dateLabel.stringValue = pub.isEmpty ? "" : Fmt.dateTime(pub)
        let notes = str("notes").trimmingCharacters(in: .whitespacesAndNewlines)
        if notesView.string != notes { notesView.string = notes.isEmpty ? "没有更新说明" : notes }
        notesView.textColor = notes.isEmpty ? Theme.secondary : Theme.text

        let canInstall = d["can_install"] as? Bool ?? false
        let action = str("action")
        let dl = d["download"] as? JSON ?? [:]
        let state = dl["state"] as? String ?? "idle"
        let done = (dl["done"] as? NSNumber)?.int64Value ?? 0
        var total = (dl["total"] as? NSNumber)?.int64Value ?? 0
        if total <= 0 { total = (d["size"] as? NSNumber)?.int64Value ?? 0 }
        let size = (d["size"] as? NSNumber)?.int64Value ?? 0

        downloadButton.isHidden = true
        installButton.isHidden = true
        progress.isHidden = true
        progressLabel.isHidden = true
        cancelButton.isHidden = true
        openPage.isHidden = true
        reasonLabel.isHidden = true
        actionError.isHidden = true
        if state != "ready" || action != "manual" { commandBox.isHidden = true }

        if !canInstall {
            let reason = str("reason")
            reasonLabel.stringValue = reason
            reasonLabel.isHidden = reason.isEmpty
            openPage.isHidden = str("release_url").isEmpty
            return
        }
        switch state {
        case "downloading":
            progress.isHidden = false
            progressLabel.isHidden = false
            cancelButton.isHidden = false
            progress.doubleValue = total > 0 ? Double(done) / Double(total) : 0
            progress.isIndeterminate = total <= 0
            if total <= 0 { progress.startAnimation(nil) } else { progress.stopAnimation(nil) }
            progressLabel.stringValue = total > 0 ? "\(ByteFmt.size(done)) / \(ByteFmt.size(total))" : ByteFmt.size(done)
        case "ready":
            installButton.isHidden = false
            installButton.title = action == "manual" ? "安装" : "重启并安装"
            installButton.isEnabled = !installing
        default:
            downloadButton.isHidden = false
            downloadButton.title = size > 0 ? "下载更新（\(ByteFmt.size(size))）" : "下载更新"
            if state == "failed", let e = dl["error"] as? String, !e.isEmpty {
                actionError.stringValue = e
                actionError.isHidden = false
            }
        }
    }

    private func fail(_ msg: String) { showError(err, msg) }

    @objc private func check() {
        showError(err, nil)
        checkButton.isEnabled = false
        checkSpin.startAnimation(nil)
        UpdateState.shared.call("update.check", onError: { [weak self] m in
            self?.fail(m)
            self?.checkButton.isEnabled = true
            self?.checkSpin.stopAnimation(nil)
        })
    }

    @objc private func download() {
        showError(err, nil)
        UpdateState.shared.call("update.download", onError: { [weak self] m in self?.fail(m) })
    }

    @objc private func cancel() {
        UpdateState.shared.call("update.cancel", onError: { [weak self] m in self?.fail(m) })
    }

    @objc private func install() {
        showError(err, nil)
        installing = true
        installButton.isEnabled = false
        Kernel.shared.call("update.install") { [weak self] r in
            guard let self else { return }
            self.installing = false
            switch r {
            case .success(let v):
                let d = v as? JSON ?? [:]
                if d["action"] as? String == "quit" {
                    // 替换程序在等本进程退出
                    NSApp.terminate(nil)
                    return
                }
                self.installButton.isEnabled = true
                let cmd = d["command"] as? String ?? ""
                self.commandLabel.stringValue = cmd
                self.commandBox.isHidden = cmd.isEmpty
                if let m = d["message"] as? String, !m.isEmpty { self.reasonLabel.stringValue = m; self.reasonLabel.isHidden = false }
            case .failure(let e):
                self.installButton.isEnabled = true
                self.fail(e.message)
                UpdateState.shared.refresh()
            }
        }
    }

    @objc private func copyCommand() {
        Clipboard.copy(commandLabel.stringValue)
        commandCopy.flash()
    }

    @objc private func openRelease() { openURL(str("release_url")) }

    @objc private func dismissFailure() {
        if let p = UpdateState.shared.prompt, p.failed { UpdateState.shared.seen.insert(p.key) }
        UpdateState.shared.call("update.dismiss", onError: { [weak self] m in self?.fail(m) })
    }

    @objc private func toggleAuto() {
        let on = autoSwitch.state == .on
        Kernel.shared.call("settings.set", ["update_auto_check": on]) { [weak self] r in
            guard let self else { return }
            switch r {
            case .success: self.showError(self.err, nil); self.onChanged?(); UpdateState.shared.refresh()
            case .failure(let e): self.fail(e.message); self.autoSwitch.state = on ? .off : .on
            }
        }
    }

    @objc private func showInfo() {
        if let p = popover, p.isShown { p.close(); return }
        let text = label("新版本的安装包先经官方 Ed25519 签名清单验签、再核对 SHA-256，全部一致才会安装；macOS 还要求新程序与当前程序是同一张证书签名。安装失败会保留原来的程序，原因在下次启动时显示。", size: 12, lines: 0)
        text.preferredMaxLayoutWidth = 280
        let vc = NSViewController()
        let box = NSView()
        box.pin(text, insets: NSEdgeInsets(top: 12, left: 14, bottom: 12, right: 14))
        vc.view = box
        let p = NSPopover()
        p.behavior = .transient
        p.contentViewController = vc
        p.show(relativeTo: infoButton.bounds, of: infoButton, preferredEdge: .maxY)
        popover = p
    }
}
