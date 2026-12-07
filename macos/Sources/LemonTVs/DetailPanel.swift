import AppKit

/// 右侧详情面板（宽 360）。只持有当前资源，切换时整体重填。
final class DetailPanel: NSView {
    var onClose: (() -> Void)?
    /// 资源状态变化（检测结果）通知主窗口刷新列表
    var onHealthChanged: ((Resource) -> Void)?
    /// 复制后在状态栏提示
    var onCopied: (() -> Void)?
    /// 设置里的「打开资源时自动检测」
    var checkOnOpen: () -> Bool = { false }
    /// 当前启用了转存的网盘 id
    var activeDrives: () -> [String: String] = { [:] }

    private(set) var resource: Resource?
    private var keywords: [String] = []
    private var listener: UUID?
    private var pollTimer: Timer?
    private var deliveryId: String?

    private let scroll = NSScrollView()
    private let doc = FlippedView()
    private let stack = vstack([], spacing: 16, align: .leading)

    // 1 标题
    private let titleField = label(size: 16, weight: .semibold, lines: 0, selectable: true)
    private let closeButton = FlatButton("", style: .icon, symbol: "xmark")
    // 2 网盘 · 状态 · 检测
    private let dot = DotView(size: 8)
    private let providerLabel = label(size: 13, color: Theme.secondary)
    private let statusTag = TagView()
    private let checkButton = FlatButton("检测", style: .secondary)
    private let checkSpin = spinner()
    // 3 链接卡片
    private let card = BoxView(fill: Theme.card, stroke: Theme.separator, radius: 12)
    private let urlField = label(lines: 0, selectable: true)
    private let urlTitle = label("", size: 12, weight: .semibold, color: Theme.secondary)
    private let pwdRow = NSStackView()
    private let pwdField = label(size: 13, weight: .semibold, selectable: true)
    private let pwdCopy = FlatButton("复制", style: .link, symbol: "doc.on.doc")
    private let copyButton = FlatButton("复制链接", style: .primary)
    private let openButton = FlatButton("打开", style: .secondary, symbol: "arrow.up.right.square")
    // 4 二维码
    private let qr = QRView(side: 160)
    // 5 我的网盘
    private let driveBox = vstack([], spacing: 8)
    private let driveButton = FlatButton("转存", style: .secondary, symbol: "arrow.triangle.2.circlepath")
    private let driveSpin = spinner()
    private let driveStatus = label(size: 12, color: Theme.secondary, lines: 0)
    private let driveResult = vstack([], spacing: 6)
    private let driveURL = label(lines: 0, selectable: true)
    private let drivePwd = label(size: 12, color: Theme.secondary, selectable: true)
    private let driveCopy = FlatButton("复制", style: .primary)
    private let driveOpen = FlatButton("打开", style: .secondary)
    // 6 原文
    private let noteField = label(size: 13, color: Theme.text, lines: 6, selectable: true)
    private let noteToggle = FlatButton("展开", style: .link)
    private var noteExpanded = false
    private let noteBox = vstack([], spacing: 6)
    // 7 来源
    private let sourceButton = FlatButton("", style: .link)
    private let sourcePlain = label(size: 13, color: Theme.text)

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        build()
        listener = Kernel.shared.addListener { [weak self] ev in self?.onEvent(ev) }
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit {
        if let listener { Kernel.shared.removeListener(listener) }
        pollTimer?.invalidate()
    }

    override func draw(_ dirtyRect: NSRect) {
        Theme.windowBg.setFill()
        bounds.fill()
    }

    private func sectionTitle(_ s: String) -> NSTextField {
        label(s, size: 12, weight: .semibold, color: Theme.secondary)
    }

    private func build() {
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.translatesAutoresizingMaskIntoConstraints = false
        doc.translatesAutoresizingMaskIntoConstraints = false
        scroll.documentView = doc
        pin(scroll)
        doc.addSubview(stack)
        stack.edgeInsets = NSEdgeInsets(top: 18, left: 20, bottom: 24, right: 20)
        NSLayoutConstraint.activate([
            doc.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            doc.trailingAnchor.constraint(equalTo: scroll.contentView.trailingAnchor),
            doc.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            stack.leadingAnchor.constraint(equalTo: doc.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: doc.trailingAnchor),
            stack.topAnchor.constraint(equalTo: doc.topAnchor),
            stack.bottomAnchor.constraint(equalTo: doc.bottomAnchor),
        ])

        // 1 标题 + 关闭
        closeButton.toolTip = "关闭详情"
        closeButton.target = self
        closeButton.action = #selector(close)
        titleField.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        titleField.preferredMaxLayoutWidth = 280
        let head = hstack([titleField, closeButton], spacing: 8, align: .top)
        stack.addArrangedSubview(head)
        head.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40).isActive = true

        // 2 网盘 · 状态 · 检测
        checkButton.fixedHeight = 24
        checkButton.fontSize = 12
        checkButton.toolTip = "检测分享链接是否还有效"
        checkButton.target = self
        checkButton.action = #selector(check)
        let meta = hstack([dot, providerLabel, statusTag, NSView(), checkSpin, checkButton], spacing: 6)
        stack.addArrangedSubview(meta)
        meta.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40).isActive = true

        // 3 链接卡片
        let cardStack = vstack([], spacing: 10)
        urlField.font = Theme.mono(12)
        urlField.textColor = Theme.text
        urlField.lineBreakMode = .byCharWrapping
        urlField.preferredMaxLayoutWidth = 286
        urlTitle.stringValue = "分享地址"
        pwdRow.orientation = .horizontal
        pwdRow.spacing = 8
        pwdRow.alignment = .centerY
        pwdCopy.fontSize = 12
        pwdCopy.toolTip = "复制提取码"
        pwdCopy.target = self
        pwdCopy.action = #selector(copyPassword)
        pwdField.font = Theme.mono(13)
        [label("提取码", size: 12, weight: .semibold, color: Theme.secondary), pwdField, pwdCopy].forEach { pwdRow.addArrangedSubview($0) }
        copyButton.target = self
        copyButton.action = #selector(copyLink)
        copyButton.toolTip = "复制分享地址"
        openButton.target = self
        openButton.action = #selector(openLink)
        openButton.toolTip = "在浏览器中打开"
        let buttons = hstack([copyButton, openButton], spacing: 8)
        [urlTitle, urlField, pwdRow, buttons].forEach { cardStack.addArrangedSubview($0) }
        cardStack.setCustomSpacing(4, after: urlTitle)
        cardStack.setCustomSpacing(14, after: pwdRow)
        cardStack.setCustomSpacing(14, after: urlField)
        card.pin(cardStack, insets: NSEdgeInsets(top: 14, left: 16, bottom: 16, right: 16))
        stack.addArrangedSubview(card)
        card.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40).isActive = true

        // 4 二维码（居中）
        let qrWrap = NSView()
        qrWrap.translatesAutoresizingMaskIntoConstraints = false
        qrWrap.addSubview(qr)
        NSLayoutConstraint.activate([
            qr.topAnchor.constraint(equalTo: qrWrap.topAnchor),
            qr.centerXAnchor.constraint(equalTo: qrWrap.centerXAnchor),
            qr.bottomAnchor.constraint(equalTo: qrWrap.bottomAnchor),
        ])
        stack.addArrangedSubview(qrWrap)
        qrWrap.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40).isActive = true

        // 5 我的网盘
        driveButton.target = self
        driveButton.action = #selector(transfer)
        driveStatus.preferredMaxLayoutWidth = 300
        driveURL.font = Theme.mono(12)
        driveURL.lineBreakMode = .byCharWrapping
        driveURL.preferredMaxLayoutWidth = 300
        driveCopy.target = self
        driveCopy.action = #selector(copyDelivery)
        driveOpen.target = self
        driveOpen.action = #selector(openDelivery)
        [driveURL, drivePwd, hstack([driveCopy, driveOpen], spacing: 8)].forEach { driveResult.addArrangedSubview($0) }
        [sectionTitle("我的网盘"), hstack([driveButton, driveSpin], spacing: 8), driveStatus, driveResult].forEach { driveBox.addArrangedSubview($0) }
        stack.addArrangedSubview(driveBox)

        // 6 原文
        noteField.preferredMaxLayoutWidth = 320
        noteToggle.fontSize = 12
        noteToggle.target = self
        noteToggle.action = #selector(toggleNote)
        [sectionTitle("原文"), noteField, noteToggle].forEach { noteBox.addArrangedSubview($0) }
        stack.addArrangedSubview(noteBox)

        // 7 来源
        sourceButton.target = self
        sourceButton.action = #selector(openSource)
        sourceButton.toolTip = "在浏览器中打开来源消息"
        stack.addArrangedSubview(vstack([sectionTitle("来源"), sourceButton, sourcePlain], spacing: 6))
    }

    // MARK: 填充

    func show(_ r: Resource, keywords: [String]) {
        let same = resource?.id == r.id
        resource = r
        self.keywords = keywords
        titleField.attributedStringValue = highlight(r.title, keywords: keywords, font: Theme.font(16, .semibold), color: Theme.text, truncate: false)
        let p = Kernel.shared.provider(r.provider)
        dot.color = p.color
        providerLabel.stringValue = r.size.isEmpty ? p.fullName : "\(p.fullName) · \(r.size)"
        statusTag.set(r.health, swarm: r.swarmText)
        // 下载类：地址叫「下载地址」，打开交给系统里的下载工具（迅雷、qBittorrent 等）
        urlTitle.stringValue = r.isDownload ? "下载地址" : "分享地址"
        copyButton.toolTip = r.isDownload ? "复制下载地址" : "复制分享地址"
        openButton.title = r.isDownload ? "用下载工具打开" : "打开"
        openButton.toolTip = r.isDownload ? "交给系统默认的下载工具（迅雷、qBittorrent 等）" : "在浏览器中打开"
        checkButton.isHidden = r.provider == "ed2k"
        checkButton.toolTip = r.provider == "magnet" ? "向公共 Tracker 查询做种人数" : "检测分享链接是否还有效"
        urlField.stringValue = r.url
        pwdRow.isHidden = r.password.isEmpty
        pwdField.stringValue = r.password
        qr.rows = []
        noteExpanded = false
        noteField.stringValue = r.note.trimmingCharacters(in: .whitespacesAndNewlines)
        noteBox.isHidden = noteField.stringValue.isEmpty
        updateNote()
        let src = r.sourceLabel
        let hasLink = !r.sourceURL.isEmpty && r.source != "local"
        sourceButton.title = src
        sourceButton.isHidden = !hasLink
        sourcePlain.stringValue = src
        sourcePlain.isHidden = hasLink
        if !same {
            scroll.contentView.scroll(to: .zero)
            setChecking(false)
            loadQR(r)
            resetDrive(r)
            if checkOnOpen() && r.health == "UNKNOWN" { check() }
        } else {
            loadQR(r)
        }
    }

    /// 列表里的资源被更新（检测结果、追加批次覆盖）
    func update(_ r: Resource) {
        guard resource?.id == r.id else { return }
        resource = r
        statusTag.set(r.health, swarm: r.swarmText)
    }

    private func loadQR(_ r: Resource) {
        let id = r.id
        Kernel.shared.call("qr.encode", ["text": r.url]) { [weak self] res in
            guard let self, self.resource?.id == id, case .success(let v) = res, let d = v as? JSON else { return }
            self.qr.rows = d["rows"] as? [String] ?? []
        }
    }

    private func updateNote() {
        noteField.maximumNumberOfLines = noteExpanded ? 0 : 6
        noteToggle.title = noteExpanded ? "收起" : "展开"
        // 估算是否超过 6 行，短文本不显示展开按钮
        let h = (noteField.stringValue as NSString).boundingRect(with: NSSize(width: 320, height: 10000), options: [.usesLineFragmentOrigin], attributes: [.font: noteField.font!]).height
        noteToggle.isHidden = h < noteField.font!.boundingRectForFont.height * 6.5 && !noteExpanded
        noteField.invalidateIntrinsicContentSize()
    }

    // MARK: 检测

    private func setChecking(_ on: Bool) {
        if on { checkSpin.startAnimation(nil) } else { checkSpin.stopAnimation(nil) }
        checkButton.isHidden = on || resource?.provider == "ed2k"
    }

    @objc private func check() {
        guard let r = resource else { return }
        setChecking(true)
        Kernel.shared.call("resource.check", ["id": r.id]) { [weak self] res in
            guard let self else { return }
            if self.resource?.id == r.id { self.setChecking(false) }
            switch res {
            case .success(let v):
                let d = v as? JSON ?? [:]
                var nr = r
                nr.health = d["health_status"] as? String ?? "UNKNOWN"
                if let s = d["seeders"] as? NSNumber { nr.seeders = s.intValue }
                if let l = d["leechers"] as? NSNumber { nr.leechers = l.intValue }
                if self.resource?.id == r.id {
                    self.resource = nr
                    self.statusTag.set(nr.health, swarm: nr.swarmText)
                    if nr.health == "UNKNOWN" { self.checkButton.flash("无法判断") }
                }
                self.onHealthChanged?(nr)
            case .failure(let e):
                if self.resource?.id == r.id { self.checkButton.toolTip = e.message; self.checkButton.flash("检测失败") }
            }
        }
    }

    // MARK: 复制 / 打开

    /// 自测用：等同点「复制链接」
    func testCopyLink() { copyLink() }

    @objc private func copyLink() {
        guard let r = resource else { return }
        Clipboard.copy(r.copyText)
        copyButton.flash()
        onCopied?()
    }

    @objc private func copyPassword() {
        guard let r = resource else { return }
        Clipboard.copy(r.password)
        pwdCopy.flash()
    }

    @objc private func openLink() {
        if let r = resource { openURL(r.url) }
    }

    @objc private func openSource() {
        if let r = resource { openURL(r.sourceURL) }
    }

    @objc private func toggleNote() {
        noteExpanded.toggle()
        updateNote()
    }

    @objc private func close() { onClose?() }

    // MARK: 我的网盘（转存）

    private var delivery: JSON?

    private func resetDrive(_ r: Resource) {
        pollTimer?.invalidate()
        deliveryId = nil
        delivery = nil
        let drives = activeDrives()
        guard let name = drives[r.provider] else {
            driveBox.isHidden = true
            return
        }
        driveBox.isHidden = false
        driveButton.title = "转存到我的\(name)并分享"
        driveButton.isEnabled = true
        driveSpin.stopAnimation(nil)
        driveStatus.isHidden = true
        driveResult.isHidden = true
        // 同一资源已有转存记录：直接显示
        let id = r.id
        Kernel.shared.call("delivery.list", ["limit": 200]) { [weak self] res in
            guard let self, self.resource?.id == id, case .success(let v) = res, let list = v as? [JSON] else { return }
            if let d = list.first(where: { ($0["resource_id"] as? String) == id && !(($0["id"] as? String) ?? "").hasPrefix("direct-") }) {
                self.render(d)
            }
        }
    }

    @objc private func transfer() {
        guard let r = resource else { return }
        driveButton.isEnabled = false
        driveSpin.startAnimation(nil)
        driveStatus.isHidden = false
        driveStatus.textColor = Theme.secondary
        driveStatus.stringValue = "正在转存…"
        driveResult.isHidden = true
        let id = r.id
        Kernel.shared.call("link.get", ["id": id]) { [weak self] res in
            guard let self, self.resource?.id == id else { return }
            switch res {
            case .success(let v): self.render(v as? JSON ?? [:])
            case .failure(let e):
                self.driveSpin.stopAnimation(nil)
                self.driveButton.isEnabled = true
                self.driveStatus.textColor = Theme.invalid
                self.driveStatus.stringValue = e.message
            }
        }
    }

    private func render(_ d: JSON) {
        delivery = d
        deliveryId = d["id"] as? String
        let status = d["status"] as? String ?? ""
        pollTimer?.invalidate()
        driveStatus.isHidden = false
        driveResult.isHidden = true
        switch status {
        case "RUNNING":
            driveButton.isEnabled = false
            driveSpin.startAnimation(nil)
            driveStatus.textColor = Theme.secondary
            driveStatus.stringValue = (d["message"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "正在转存…"
            // 事件为主，每 3 秒兜底查一次
            pollTimer = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] _ in self?.poll() }
        case "READY":
            driveSpin.stopAnimation(nil)
            driveButton.isEnabled = true
            driveStatus.isHidden = true
            driveResult.isHidden = false
            driveURL.stringValue = d["url"] as? String ?? ""
            let pwd = d["password"] as? String ?? ""
            drivePwd.stringValue = pwd.isEmpty ? "无提取码" : "提取码：\(pwd)"
        default:
            driveSpin.stopAnimation(nil)
            driveButton.isEnabled = true
            driveStatus.textColor = status == "FAILED" ? Theme.invalid : Theme.secondary
            let msg = d["message"] as? String ?? ""
            driveStatus.stringValue = msg.isEmpty ? (status == "FAILED" ? "转存失败" : "结果不确定，请到自己的网盘里确认") : msg
        }
    }

    private func poll() {
        guard let id = deliveryId, let rid = resource?.id else { return }
        Kernel.shared.call("delivery.get", ["id": id]) { [weak self] res in
            guard let self, self.resource?.id == rid, self.deliveryId == id, case .success(let v) = res, let d = v as? JSON else { return }
            if (d["status"] as? String) != "RUNNING" { self.render(d) }
        }
    }

    private func onEvent(_ ev: JSON) {
        guard ev["type"] as? String == "delivery.update", let d = ev["delivery"] as? JSON else { return }
        if let id = d["id"] as? String, id == deliveryId || (d["resource_id"] as? String) == resource?.id, !driveBox.isHidden {
            render(d)
        }
    }

    @objc private func copyDelivery() {
        guard let d = delivery, let u = d["url"] as? String else { return }
        Clipboard.copy(u)
        driveCopy.flash()
        onCopied?()
    }

    @objc private func openDelivery() {
        if let u = delivery?["url"] as? String { openURL(u) }
    }
}
