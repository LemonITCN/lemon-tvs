import AppKit

/// 主窗口：顶栏（标志 + 搜索 + 设置）/ 网盘筛选条 / 结果列表 + 详情面板 / 状态栏
final class MainWindowController: NSWindowController, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate, NSTextFieldDelegate, NSMenuDelegate {
    var openSettings: ((SettingsTab?) -> Void)?

    // 状态
    private var query = ""
    private var keywords: [String] = []
    private var searchId: String?
    private var searching = false
    private var store: [String: Resource] = [:]
    private var all: [Resource] = []
    private var shown: [Resource] = []
    private var filter: String? // nil = 全部
    private var channelTotal = 0
    private var channelReturned = 0
    private var channelErrors: [(String, String)] = []
    private var history: [String] = []
    private var listener: UUID?
    // 设置缓存
    private var checkOnOpen = true
    private var activeDrives: [String: String] = [:]

    // 视图
    private let root = BoxView(fill: Theme.windowBg)
    private let logo = NSImageView()
    private let appName = label("柠檬影视库", size: 15, weight: .semibold)
    let searchBox = SearchBox()
    private let gear = FlatButton("", style: .icon, symbol: "gearshape")
    var gearButton: NSView { gear }
    private let filterBar = BoxView(fill: Theme.windowBg)
    private let filterStack = hstack([], spacing: 8)
    private var filterHeight: NSLayoutConstraint!
    private let listArea = BoxView(fill: Theme.card)
    private let banner = BoxView(fill: Theme.highlightBg)
    private let scroll = NSScrollView()
    let table = ResultsTableView()
    private let empty = vstack([], spacing: 14, align: .centerX)
    private let emptyLogo = NSImageView()
    private let emptyTitle = label("搜索网盘里的影视资源", size: 15, weight: .medium, color: Theme.text)
    private let emptyTags = NSStackView()
    private let detail = DetailPanel()
    private var detailWidth: NSLayoutConstraint!
    private let detailSep = separatorLine(vertical: true)
    private let statusSpin = spinner()
    private let statusLabel = label("", size: 12, color: Theme.secondary)
    private let failButton = FlatButton("", style: .link)
    private let toast = label("", size: 12, weight: .medium, color: Theme.accent)
    private let updatePill = UpdatePill()
    private var updatePromptKey: String?
    private var updateObserver: UUID?
    private var toastTimer: Timer?
    private let dropdown = HistoryDropdown()
    private var hideDropdownWork: DispatchWorkItem?

    /// remember：记住窗口位置（自测时关掉，免得把屏幕外的位置写进偏好设置）
    init(remember: Bool = true) {
        let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1080, height: 720),
                         styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                         backing: .buffered, defer: false)
        w.title = "柠檬影视库"
        w.titleVisibility = .hidden
        w.titlebarAppearsTransparent = true
        w.minSize = NSSize(width: 760, height: 520)
        w.isReleasedWhenClosed = false
        w.backgroundColor = Theme.windowBg
        w.isRestorable = false
        if remember {
            if !w.setFrameUsingName("LemonTVsMain") { w.center() }
            w.setFrameAutosaveName("LemonTVsMain")
        }
        super.init(window: w)
        w.delegate = self
        w.contentView = root
        build()
        listener = Kernel.shared.addListener { [weak self] ev in self?.onEvent(ev) }
        updateObserver = UpdateState.shared.observe { [weak self] _ in self?.refreshUpdatePill() }
        updateEmpty()
        updateStatus()
    }

    required init?(coder: NSCoder) { fatalError() }

    // MARK: 布局

    private func build() {
        // 顶栏 64
        let top = NSView()
        top.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(top)
        logo.image = Theme.markImage(64)
        logo.imageScaling = .scaleProportionallyUpOrDown
        logo.translatesAutoresizingMaskIntoConstraints = false
        logo.isHidden = logo.image == nil
        let brand = hstack([logo, appName], spacing: 8)
        top.addSubview(brand)
        top.addSubview(searchBox)
        gear.toolTip = "设置（⌘,）"
        gear.target = self
        gear.action = #selector(showSettings)
        gear.fixedHeight = 30
        gear.symbol = Theme.symbol("gearshape", 16)
        top.addSubview(gear)
        searchBox.field.delegate = self
        searchBox.field.onFocus = { [weak self] in self?.searchFocused() }
        searchBox.clearButton.target = self
        searchBox.clearButton.action = #selector(clearSearch)
        let wantWidth = searchBox.widthAnchor.constraint(equalToConstant: 640)
        wantWidth.priority = .defaultLow
        let center = searchBox.centerXAnchor.constraint(equalTo: top.centerXAnchor)
        center.priority = .defaultHigh
        NSLayoutConstraint.activate([
            top.topAnchor.constraint(equalTo: root.topAnchor),
            top.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            top.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            top.heightAnchor.constraint(equalToConstant: 64),
            logo.widthAnchor.constraint(equalToConstant: 28),
            logo.heightAnchor.constraint(equalToConstant: 28),
            // 左侧让出红绿灯（重新放在顶栏垂直居中处）
            brand.leadingAnchor.constraint(equalTo: top.leadingAnchor, constant: 88),
            brand.centerYAnchor.constraint(equalTo: top.centerYAnchor),
            searchBox.centerYAnchor.constraint(equalTo: top.centerYAnchor),
            center, wantWidth,
            searchBox.widthAnchor.constraint(lessThanOrEqualToConstant: 640),
            searchBox.leadingAnchor.constraint(greaterThanOrEqualTo: brand.trailingAnchor, constant: 24),
            searchBox.trailingAnchor.constraint(lessThanOrEqualTo: gear.leadingAnchor, constant: -24),
            gear.trailingAnchor.constraint(equalTo: top.trailingAnchor, constant: -16),
            gear.centerYAnchor.constraint(equalTo: top.centerYAnchor),
        ])

        // 筛选条 44（无结果时收起）
        filterBar.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(filterBar)
        let fscroll = NSScrollView()
        fscroll.drawsBackground = false
        fscroll.hasHorizontalScroller = false
        fscroll.hasVerticalScroller = false
        fscroll.translatesAutoresizingMaskIntoConstraints = false
        let fdoc = FlippedView()
        fdoc.translatesAutoresizingMaskIntoConstraints = false
        fscroll.documentView = fdoc
        fdoc.addSubview(filterStack)
        filterBar.addSubview(fscroll)
        filterHeight = filterBar.heightAnchor.constraint(equalToConstant: 0)
        NSLayoutConstraint.activate([
            filterBar.topAnchor.constraint(equalTo: top.bottomAnchor),
            filterBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            filterBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            filterHeight,
            fscroll.leadingAnchor.constraint(equalTo: filterBar.leadingAnchor, constant: 16),
            fscroll.trailingAnchor.constraint(equalTo: filterBar.trailingAnchor, constant: -16),
            fscroll.topAnchor.constraint(equalTo: filterBar.topAnchor),
            fscroll.heightAnchor.constraint(equalToConstant: 44),
            fdoc.topAnchor.constraint(equalTo: fscroll.contentView.topAnchor),
            fdoc.leadingAnchor.constraint(equalTo: fscroll.contentView.leadingAnchor),
            fdoc.heightAnchor.constraint(equalToConstant: 44),
            filterStack.leadingAnchor.constraint(equalTo: fdoc.leadingAnchor),
            filterStack.trailingAnchor.constraint(equalTo: fdoc.trailingAnchor),
            filterStack.centerYAnchor.constraint(equalTo: fdoc.centerYAnchor),
        ])
        filterBar.clipsToBounds = true

        let topSep = separatorLine()
        root.addSubview(topSep)

        // 状态栏 28
        let status = BoxView(fill: Theme.windowBg)
        root.addSubview(status)
        let statusSep = separatorLine()
        root.addSubview(statusSep)
        failButton.tint = Theme.invalid
        failButton.fontSize = 12
        failButton.target = self
        failButton.action = #selector(showFailures)
        failButton.toolTip = "查看不可用的频道"
        failButton.isHidden = true
        statusSpin.controlSize = .mini
        let left = hstack([statusSpin, statusLabel, failButton], spacing: 6)
        status.addSubview(left)
        updatePill.target = self
        updatePill.action = #selector(updatePillClicked)
        updatePill.isHidden = true
        let right = hstack([toast, updatePill], spacing: 10)
        status.addSubview(right)
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        // 列表区
        listArea.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(listArea)
        root.addSubview(detailSep)
        root.addSubview(detail)

        NSLayoutConstraint.activate([
            topSep.topAnchor.constraint(equalTo: filterBar.bottomAnchor),
            topSep.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            topSep.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            listArea.topAnchor.constraint(equalTo: topSep.bottomAnchor),
            listArea.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            listArea.bottomAnchor.constraint(equalTo: statusSep.topAnchor),
            detailSep.leadingAnchor.constraint(equalTo: listArea.trailingAnchor),
            detailSep.topAnchor.constraint(equalTo: listArea.topAnchor),
            detailSep.bottomAnchor.constraint(equalTo: listArea.bottomAnchor),
            detail.leadingAnchor.constraint(equalTo: detailSep.trailingAnchor),
            detail.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            detail.topAnchor.constraint(equalTo: listArea.topAnchor),
            detail.bottomAnchor.constraint(equalTo: listArea.bottomAnchor),
            statusSep.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            statusSep.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            statusSep.bottomAnchor.constraint(equalTo: status.topAnchor),
            status.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            status.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            status.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            status.heightAnchor.constraint(equalToConstant: 28),
            left.leadingAnchor.constraint(equalTo: status.leadingAnchor, constant: 16),
            left.centerYAnchor.constraint(equalTo: status.centerYAnchor),
            left.trailingAnchor.constraint(lessThanOrEqualTo: right.leadingAnchor, constant: -12),
            right.trailingAnchor.constraint(equalTo: status.trailingAnchor, constant: -12),
            right.centerYAnchor.constraint(equalTo: status.centerYAnchor),
        ])
        detailWidth = detail.widthAnchor.constraint(equalToConstant: 0)
        detailWidth.isActive = true
        detail.isHidden = true
        detailSep.isHidden = true
        detail.onClose = { [weak self] in self?.table.deselectAll(nil) }
        detail.onCopied = { [weak self] in self?.showToast("已复制") }
        detail.checkOnOpen = { [weak self] in self?.checkOnOpen ?? false }
        detail.activeDrives = { [weak self] in self?.activeDrives ?? [:] }
        detail.onHealthChanged = { [weak self] r in self?.resourceChanged(r) }

        // 提示条（全部频道失败）
        let bannerText = label("连不上 Telegram，检查网络或在设置里配置代理", size: 13, weight: .medium, color: Theme.text)
        let bannerIcon = NSImageView(image: Theme.symbol("wifi.exclamationmark", 14, .medium) ?? NSImage())
        bannerIcon.contentTintColor = Theme.invalid
        let bannerButton = FlatButton("打开网络设置", style: .secondary, target: self, action: #selector(openNetwork))
        bannerButton.fixedHeight = 26
        bannerButton.fontSize = 12
        let bannerRow = hstack([bannerIcon, bannerText, NSView(), bannerButton], spacing: 8)
        banner.pin(bannerRow, insets: NSEdgeInsets(top: 8, left: 16, bottom: 8, right: 16))
        banner.isHidden = true
        listArea.addSubview(banner)

        // 表格
        table.headerView = nil
        table.backgroundColor = Theme.card
        table.rowHeight = 64
        table.intercellSpacing = .zero
        table.style = .plain
        table.selectionHighlightStyle = .regular
        table.usesAutomaticRowHeights = false
        table.focusRingType = .none
        table.allowsEmptySelection = true
        table.allowsMultipleSelection = false
        let col = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("main"))
        col.resizingMask = .autoresizingMask
        table.addTableColumn(col)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(doubleClick)
        table.onActivate = { [weak self] row in self?.copy(row: row) }
        table.onCopy = { [weak self] row in self?.copy(row: row) }
        table.onEscape = { [weak self] in self?.escape() }
        table.onUpAtTop = { [weak self] in self?.focusSearch() }
        let menu = NSMenu()
        menu.delegate = self
        table.menu = menu
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.translatesAutoresizingMaskIntoConstraints = false
        listArea.addSubview(scroll)
        let bannerTop = banner.topAnchor.constraint(equalTo: listArea.topAnchor)
        scrollTopToBanner = scroll.topAnchor.constraint(equalTo: banner.bottomAnchor)
        scrollTopToArea = scroll.topAnchor.constraint(equalTo: listArea.topAnchor)
        NSLayoutConstraint.activate([
            bannerTop,
            banner.leadingAnchor.constraint(equalTo: listArea.leadingAnchor),
            banner.trailingAnchor.constraint(equalTo: listArea.trailingAnchor),
            scrollTopToArea,
            scroll.leadingAnchor.constraint(equalTo: listArea.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: listArea.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: listArea.bottomAnchor),
        ])

        // 空状态
        emptyLogo.image = Theme.markImage(128)
        emptyLogo.isHidden = emptyLogo.image == nil
        emptyLogo.imageScaling = .scaleProportionallyUpOrDown
        emptyLogo.translatesAutoresizingMaskIntoConstraints = false
        emptyLogo.widthAnchor.constraint(equalToConstant: 72).isActive = true
        emptyLogo.heightAnchor.constraint(equalToConstant: 72).isActive = true
        emptyTags.orientation = .horizontal
        emptyTags.spacing = 8
        emptyTags.translatesAutoresizingMaskIntoConstraints = false
        [emptyLogo, emptyTitle, emptyTags].forEach { empty.addArrangedSubview($0) }
        empty.setCustomSpacing(18, after: emptyTitle)
        listArea.addSubview(empty)
        NSLayoutConstraint.activate([
            empty.centerXAnchor.constraint(equalTo: listArea.centerXAnchor),
            empty.centerYAnchor.constraint(equalTo: listArea.centerYAnchor, constant: -20),
            empty.widthAnchor.constraint(lessThanOrEqualTo: listArea.widthAnchor, constant: -48),
        ])

        // 最近搜索下拉（最上层）
        dropdown.isHidden = true
        dropdown.onPick = { [weak self] k in self?.pickHistory(k) }
        dropdown.onDelete = { [weak self] k in self?.deleteHistory(k) }
        dropdown.onClear = { [weak self] in self?.clearHistory() }
        root.addSubview(dropdown)
        NSLayoutConstraint.activate([
            dropdown.topAnchor.constraint(equalTo: searchBox.bottomAnchor, constant: 6),
            dropdown.leadingAnchor.constraint(equalTo: searchBox.leadingAnchor),
            dropdown.trailingAnchor.constraint(equalTo: searchBox.trailingAnchor),
        ])
    }

    private var scrollTopToBanner: NSLayoutConstraint!
    private var scrollTopToArea: NSLayoutConstraint!

    private func setBanner(_ on: Bool) {
        banner.isHidden = !on
        scrollTopToArea.isActive = !on
        scrollTopToBanner.isActive = on
    }

    // MARK: 红绿灯放到顶栏垂直居中

    func windowDidResize(_ notification: Notification) { layoutTrafficLights() }
    func windowDidBecomeKey(_ notification: Notification) { layoutTrafficLights() }
    func windowDidExitFullScreen(_ notification: Notification) { layoutTrafficLights() }

    func layoutTrafficLights() {
        guard let w = window, !w.styleMask.contains(.fullScreen),
              let close = w.standardWindowButton(.closeButton),
              let titlebar = close.superview, let container = titlebar.superview else { return }
        let barH: CGFloat = 64
        var f = container.frame
        f.size.height = barH
        f.origin.y = w.frame.height - barH
        container.frame = f
        titlebar.frame = container.bounds
        let kinds: [NSWindow.ButtonType] = [.closeButton, .miniaturizeButton, .zoomButton]
        for (i, k) in kinds.enumerated() {
            guard let b = w.standardWindowButton(k) else { continue }
            var bf = b.frame
            bf.origin.x = 20 + CGFloat(i) * 20
            bf.origin.y = ((barH - bf.height) / 2).rounded()
            b.setFrameOrigin(bf.origin)
        }
    }

    // MARK: 启动

    func didInit() {
        refreshSettings()
        loadHistory()
        focusSearch()
    }

    func refreshSettings() {
        Kernel.shared.call("settings.get") { [weak self] r in
            if case .success(let v) = r, let d = v as? JSON { self?.checkOnOpen = d["check_on_open"] as? Bool ?? true }
        }
        Kernel.shared.call("drives.list") { [weak self] r in
            guard let self, case .success(let v) = r, let list = v as? [JSON] else { return }
            var m: [String: String] = [:]
            for d in list where d["active"] as? Bool == true {
                if let p = d["provider"] as? String { m[p] = d["name"] as? String ?? p }
            }
            self.activeDrives = m
        }
    }

    func focusSearch() {
        window?.makeFirstResponder(searchBox.field)
    }

    // MARK: 搜索

    func startSearch(_ text: String) {
        let q = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !q.isEmpty else { return }
        if searchBox.field.stringValue != q { searchBox.field.stringValue = q }
        searchBox.clearButton.isHidden = false
        hideDropdown()
        cancelSearch()
        query = q
        keywords = q.split(whereSeparator: { $0 == " " || $0 == "\u{3000}" }).map(String.init)
        store = [:]
        all = []
        filter = nil
        channelReturned = 0
        channelErrors = []
        channelTotal = 0
        searching = true
        setBanner(false)
        table.deselectAll(nil)
        applyFilter(keepSelection: false)
        updateStatus()
        let started = q
        // 先拿启用的频道数（状态栏要显示「已返回 x/y」），再开始
        Kernel.shared.call("channels.list") { [weak self] r in
            guard let self, self.query == started, self.searching else { return }
            if case .success(let v) = r, let list = v as? [JSON] {
                self.channelTotal = list.filter { $0["enabled"] as? Bool == true }.count
            }
            Kernel.shared.call("search.start", ["query": started]) { [weak self] r in
                guard let self else { return }
                switch r {
                case .success(let v):
                    let id = (v as? JSON)?["search_id"] as? String
                    if self.query == started && self.searching {
                        self.searchId = id
                        self.flushPending()
                    } else if let id {
                        Kernel.shared.call("search.cancel", ["search_id": id])
                    }
                case .failure(let e):
                    self.searching = false
                    self.statusLabel.stringValue = e.message
                    self.updateStatus()
                }
            }
        }
    }

    /// search.start 返回前到达的事件先暂存
    private var pending: [JSON] = []

    private func flushPending() {
        let p = pending
        pending = []
        for ev in p { onEvent(ev) }
    }

    private func cancelSearch() {
        if let id = searchId {
            Kernel.shared.call("search.cancel", ["search_id": id])
        }
        searchId = nil
        pending = []
        searching = false
    }

    private func onEvent(_ ev: JSON) {
        guard let type = ev["type"] as? String else { return }
        switch type {
        case "search.batch", "search.done":
            guard searching else { return }
            guard let sid = ev["search_id"] as? String else { return }
            if searchId == nil {
                pending.append(ev) // 结果先于 search.start 的返回到达
                return
            }
            guard sid == searchId else { return }
            if type == "search.batch" { onBatch(ev) } else { onDone(ev) }
        default:
            break
        }
    }

    private func onBatch(_ ev: JSON) {
        let source = ev["source"] as? String ?? ""
        if source != "local" {
            channelReturned += 1
            if let err = ev["error"] as? String, !err.isEmpty {
                channelErrors.append((Fmt.source(source), err))
            }
        }
        let items = (ev["items"] as? [JSON] ?? []).compactMap(Resource.init)
        if !items.isEmpty {
            for r in items { store[r.id] = r }
            all = store.values.sorted { $0.updatedAt == $1.updatedAt ? $0.id < $1.id : $0.updatedAt > $1.updatedAt }
            applyFilter(keepSelection: true)
        } else {
            updateEmpty()
        }
        updateStatus()
    }

    private func onDone(_ ev: JSON) {
        searching = false
        searchId = nil
        if channelTotal > 0 && channelErrors.count >= channelTotal {
            setBanner(true)
        }
        updateEmpty()
        updateStatus()
    }

    /// 重新过滤 / 排序后刷新表格；保持选中的资源不变，并尽量保持它在屏幕上的位置
    private func applyFilter(keepSelection: Bool) {
        let selectedId = table.selectedRow >= 0 && table.selectedRow < shown.count ? shown[table.selectedRow].id : nil
        var offset: CGFloat = 0
        if let _ = selectedId {
            let rect = table.rect(ofRow: table.selectedRow)
            offset = rect.minY - scroll.contentView.bounds.minY
        }
        if filter == MainWindowController.downloadKey {
            // 下载分区：做种多的在前
            shown = all.filter { $0.isDownload }.sorted {
                let a = $0.seeders ?? -1, b = $1.seeders ?? -1
                return a != b ? a > b : $0.updatedAt > $1.updatedAt
            }
        } else {
            shown = filter.map { f in all.filter { $0.provider == f } } ?? all
        }
        table.reloadData()
        if keepSelection, let id = selectedId, let idx = shown.firstIndex(where: { $0.id == id }) {
            suppressSelectionChange = true
            table.selectRowIndexes(IndexSet(integer: idx), byExtendingSelection: false)
            suppressSelectionChange = false
            let y = max(0, table.rect(ofRow: idx).minY - offset)
            scroll.contentView.scroll(to: NSPoint(x: 0, y: y))
            scroll.reflectScrolledClipView(scroll.contentView)
            detail.update(shown[idx])
        } else if selectedId != nil {
            table.deselectAll(nil)
        }
        rebuildFilterBar()
        updateEmpty()
    }

    private var suppressSelectionChange = false

    private func rebuildFilterBar() {
        filterStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        guard !all.isEmpty else {
            filterHeight.constant = 0
            return
        }
        filterHeight.constant = 44
        var counts: [String: Int] = [:]
        var downloads = 0
        for r in all {
            if r.isDownload { downloads += 1 } else { counts[r.provider, default: 0] += 1 }
        }
        let allChip = ChipButton(key: "", text: "全部 \(all.count)", dot: nil)
        allChip.selected = filter == nil
        allChip.target = self
        allChip.action = #selector(chipClicked(_:))
        filterStack.addArrangedSubview(allChip)
        let order = Kernel.shared.providerOrder
        let sorted = counts.sorted { a, b in
            a.value != b.value ? a.value > b.value : (order.firstIndex(of: a.key) ?? 99) < (order.firstIndex(of: b.key) ?? 99)
        }
        for (p, n) in sorted {
            let prov = Kernel.shared.provider(p)
            let chip = ChipButton(key: p, text: "\(prov.name) \(n)", dot: prov.color)
            chip.selected = filter == p
            chip.toolTip = prov.fullName
            chip.target = self
            chip.action = #selector(chipClicked(_:))
            filterStack.addArrangedSubview(chip)
        }
        if downloads > 0 {
            let chip = ChipButton(key: MainWindowController.downloadKey, text: "下载 \(downloads)", dot: Kernel.shared.provider("magnet").color)
            chip.selected = filter == MainWindowController.downloadKey
            chip.toolTip = "磁力 / ED2K 下载地址，用迅雷、qBittorrent 等下载工具打开"
            chip.target = self
            chip.action = #selector(chipClicked(_:))
            filterStack.addArrangedSubview(chip)
        }
    }

    /// 自测用：切换分区（nil 为全部）
    func testSetFilter(_ key: String?) {
        filter = key
        applyFilter(keepSelection: false)
        updateStatus()
    }

    /// 「下载」分区的筛选键（不是网盘 id）
    static let downloadKey = "@download"

    private func filterName(_ f: String) -> String {
        f == MainWindowController.downloadKey ? "下载" : Kernel.shared.provider(f).name
    }

    @objc private func chipClicked(_ sender: ChipButton) {
        filter = sender.key.isEmpty ? nil : sender.key
        applyFilter(keepSelection: true)
        updateStatus()
    }

    private func updateEmpty() {
        let hasRows = !shown.isEmpty
        scroll.isHidden = !hasRows
        empty.isHidden = hasRows
        emptyTags.arrangedSubviews.forEach { $0.removeFromSuperview() }
        if hasRows { return }
        if query.isEmpty {
            emptyLogo.isHidden = emptyLogo.image == nil
            emptyTitle.stringValue = "搜索网盘里的影视资源"
            emptyTitle.textColor = Theme.text
            for k in history.prefix(6) {
                let chip = ChipButton(key: k, text: k, dot: nil)
                chip.target = self
                chip.action = #selector(tagClicked(_:))
                chip.toolTip = "搜索「\(k)」"
                emptyTags.addArrangedSubview(chip)
            }
            emptyTags.isHidden = emptyTags.arrangedSubviews.isEmpty
        } else if searching {
            emptyLogo.isHidden = true
            emptyTitle.stringValue = "正在搜索「\(query)」…"
            emptyTitle.textColor = Theme.secondary
            emptyTags.isHidden = true
        } else {
            emptyLogo.isHidden = true
            emptyTitle.stringValue = "没有找到「\(query)」"
            emptyTitle.textColor = Theme.text
            emptyTags.isHidden = true
        }
    }

    @objc private func tagClicked(_ sender: ChipButton) {
        startSearch(sender.key)
    }

    private func updateStatus() {
        if searching { statusSpin.startAnimation(nil) } else { statusSpin.stopAnimation(nil) }
        statusSpin.isHidden = !searching
        if query.isEmpty {
            statusLabel.stringValue = "就绪"
            failButton.isHidden = true
            return
        }
        var parts: [String] = []
        if let f = filter {
            parts.append("共 \(all.count) 条（\(filterName(f)) \(shown.count) 条）")
        } else {
            parts.append("共 \(all.count) 条")
        }
        if searching {
            parts.append(channelTotal > 0 ? "已返回 \(channelReturned)/\(channelTotal) 个频道" : "正在搜索…")
        } else if channelTotal > 0 {
            parts.append("\(channelTotal) 个频道")
        }
        statusLabel.stringValue = parts.joined(separator: " · ") + (channelErrors.isEmpty ? "" : " ·")
        failButton.isHidden = channelErrors.isEmpty
        failButton.title = "\(channelErrors.count) 个频道不可用"
    }

    @objc private func showFailures() {
        let vc = NSViewController()
        let list = vstack([], spacing: 10)
        list.edgeInsets = NSEdgeInsets(top: 14, left: 16, bottom: 14, right: 16)
        list.addArrangedSubview(label("不可用的频道", size: 13, weight: .semibold))
        for (ch, err) in channelErrors {
            let name = label(ch, size: 12, weight: .medium)
            let e = label(err, size: 12, color: Theme.invalid, lines: 0, selectable: true)
            e.preferredMaxLayoutWidth = 300
            list.addArrangedSubview(vstack([name, e], spacing: 2))
        }
        vc.view = list
        let pop = NSPopover()
        pop.behavior = .transient
        pop.contentViewController = vc
        pop.show(relativeTo: failButton.bounds, of: failButton, preferredEdge: .maxY)
    }

    @objc private func openNetwork() { openSettings?(.network) }
    @objc func showSettings() { openSettings?(nil) }

    // MARK: 搜索框

    func controlTextDidChange(_ obj: Notification) {
        let empty = searchBox.field.stringValue.isEmpty
        searchBox.clearButton.isHidden = empty
        if empty { showDropdownIfNeeded() } else { hideDropdown() }
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        searchBox.focused = false
        // 点下拉里的条目不会让输入框失焦；这里延迟一下再收，避免点击还没处理完就消失
        let work = DispatchWorkItem { [weak self] in self?.hideDropdown() }
        hideDropdownWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy sel: Selector) -> Bool {
        switch sel {
        case #selector(NSResponder.insertNewline(_:)):
            startSearch(searchBox.field.stringValue)
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            escape()
            return true
        case #selector(NSResponder.moveDown(_:)):
            if !shown.isEmpty {
                hideDropdown()
                window?.makeFirstResponder(table)
                if table.selectedRow < 0 { table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false) }
                return true
            }
            return false
        default:
            return false
        }
    }

    private func searchFocused() {
        searchBox.focused = true
        hideDropdownWork?.cancel()
        // 历史可能被别处（命令行 / MCP）改过：每次聚焦都刷新
        loadHistory { [weak self] in self?.showDropdownIfNeeded() }
    }

    private func showDropdownIfNeeded() {
        guard searchBox.focused, searchBox.field.stringValue.isEmpty, !history.isEmpty else {
            hideDropdown()
            return
        }
        dropdown.set(Array(history.prefix(10)))
        dropdown.isHidden = false
    }

    private func hideDropdown() {
        dropdown.isHidden = true
    }

    func loadHistory(_ then: (() -> Void)? = nil) {
        Kernel.shared.call("history.list", ["limit": 10]) { [weak self] r in
            guard let self else { return }
            if case .success(let v) = r, let list = v as? [JSON] {
                self.history = list.compactMap { $0["keyword"] as? String }
            }
            if self.query.isEmpty && self.shown.isEmpty { self.updateEmpty() }
            then?()
        }
    }

    private func pickHistory(_ k: String) {
        startSearch(k)
    }

    private func deleteHistory(_ k: String) {
        history.removeAll { $0 == k }
        showDropdownIfNeeded()
        Kernel.shared.call("history.clear", ["keyword": k]) { [weak self] _ in self?.loadHistory() }
    }

    private func clearHistory() {
        history = []
        hideDropdown()
        Kernel.shared.call("history.clear") { [weak self] _ in self?.loadHistory() }
    }

    @objc private func clearSearch() {
        cancelSearch()
        resetToEmpty()
        focusSearch()
    }

    private func resetToEmpty() {
        searchBox.field.stringValue = ""
        searchBox.clearButton.isHidden = true
        query = ""
        keywords = []
        store = [:]
        all = []
        filter = nil
        channelErrors = []
        setBanner(false)
        table.deselectAll(nil)
        applyFilter(keepSelection: false)
        updateStatus()
        loadHistory()
    }

    /// Esc：正在搜索 → 取消；否则清空
    func escape() {
        if !dropdown.isHidden {
            hideDropdown()
            return
        }
        if searching {
            cancelSearch()
            updateEmpty()
            updateStatus()
            return
        }
        if !searchBox.field.stringValue.isEmpty || !query.isEmpty {
            resetToEmpty()
        }
        focusSearch()
    }

    // MARK: 表格

    func numberOfRows(in tableView: NSTableView) -> Int { shown.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = (tableView.makeView(withIdentifier: ResultCell.id, owner: nil) as? ResultCell) ?? ResultCell(frame: .zero)
        cell.configure(shown[row], keywords: keywords)
        return cell
    }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        ResultRowView()
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        if suppressSelectionChange { return }
        let row = table.selectedRow
        if row >= 0 && row < shown.count {
            detail.show(shown[row], keywords: keywords)
            setDetailVisible(true)
        } else {
            setDetailVisible(false)
        }
    }

    private func setDetailVisible(_ on: Bool) {
        detail.isHidden = !on
        detailSep.isHidden = !on
        detailWidth.constant = on ? 360 : 0
    }

    @objc private func doubleClick() {
        let row = table.clickedRow
        if row >= 0 { copy(row: row) }
    }

    private func copy(row: Int) {
        guard row < shown.count else { return }
        Clipboard.copy(shown[row].copyText)
        showToast("已复制")
    }

    // MARK: 更新提示

    /// 状态栏胶囊：有新版本或上次更新失败时出现，同一条本次运行只提示一次
    func refreshUpdatePill() {
        guard let p = UpdateState.shared.prompt else {
            updatePill.isHidden = true
            updatePromptKey = nil
            return
        }
        updatePromptKey = p.key
        updatePill.text = p.text
        updatePill.failed = p.failed
        updatePill.isHidden = false
    }

    @objc private func updatePillClicked() {
        if let k = updatePromptKey { UpdateState.shared.seen.insert(k) }
        updatePill.isHidden = true
        openSettings?(.update)
    }

    func showToast(_ s: String) {
        toast.stringValue = s
        toast.isHidden = false
        toastTimer?.invalidate()
        toastTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: false) { [weak self] _ in self?.toast.isHidden = true }
    }

    private func resourceChanged(_ nr: Resource) {
        guard var r = store[nr.id] else { return }
        r.health = nr.health
        r.seeders = nr.seeders
        r.leechers = nr.leechers
        let id = r.id
        store[id] = r
        if let i = all.firstIndex(where: { $0.id == id }) { all[i] = r }
        if let i = shown.firstIndex(where: { $0.id == id }) {
            shown[i] = r
            table.reloadData(forRowIndexes: IndexSet(integer: i), columnIndexes: IndexSet(integer: 0))
        }
    }

    // 右键菜单
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let row = table.clickedRow >= 0 ? table.clickedRow : table.selectedRow
        guard row >= 0 && row < shown.count else { return }
        let r = shown[row]
        func item(_ t: String, _ sym: String, _ f: @escaping () -> Void) {
            let i = ClosureMenuItem(title: t, action: f)
            i.image = Theme.symbol(sym, 13)
            menu.addItem(i)
        }
        item("复制链接", "doc.on.doc") { [weak self] in self?.copy(row: row) }
        item("在浏览器打开", "safari") { openURL(r.url) }
        if r.provider != "ed2k" {
            item(r.provider == "magnet" ? "查询做种人数" : "检测有效性", "checkmark.shield") { [weak self] in self?.checkResource(r.id) }
        }
        if !r.sourceURL.isEmpty && r.source != "local" {
            item("打开来源消息", "paperplane") { openURL(r.sourceURL) }
        }
    }

    private func checkResource(_ id: String) {
        showToast("正在检测…")
        Kernel.shared.call("resource.check", ["id": id]) { [weak self] res in
            guard let self else { return }
            switch res {
            case .success(let v):
                let d = v as? JSON ?? [:]
                let st = d["health_status"] as? String ?? "UNKNOWN"
                guard var r = self.store[id] else { return }
                r.health = st
                if let s = d["seeders"] as? NSNumber { r.seeders = s.intValue }
                if let l = d["leechers"] as? NSNumber { r.leechers = l.intValue }
                self.resourceChanged(r)
                if let i = self.shown.firstIndex(where: { $0.id == id }) { self.detail.update(self.shown[i]) }
                if r.provider == "magnet" {
                    self.showToast(st == "UNKNOWN" ? "查不到做种人数" : r.swarmText ?? "")
                } else {
                    self.showToast(st == "VALID" ? "链接有效" : st == "INVALID" ? "链接已失效" : "无法判断")
                }
            case .failure(let e):
                self.showToast(e.message)
            }
        }
    }

    // MARK: 窗口

    func windowWillClose(_ notification: Notification) {
        NSApp.terminate(nil)
    }

    // MARK: 自测用

    /// 直接灌入一组资源（自测截图用）
    func loadForPreview(query q: String, items: [Resource], channels: Int, errors: [(String, String)], selectIndex: Int?) {
        query = q
        searchBox.field.stringValue = q
        searchBox.clearButton.isHidden = false
        keywords = [q]
        store = Dictionary(uniqueKeysWithValues: items.map { ($0.id, $0) })
        all = items.sorted { $0.updatedAt > $1.updatedAt }
        channelTotal = channels
        channelReturned = channels
        channelErrors = errors
        searching = false
        applyFilter(keepSelection: false)
        updateStatus()
        if let i = selectIndex, i < shown.count {
            table.selectRowIndexes(IndexSet(integer: i), byExtendingSelection: false)
        }
    }

    var isSearching: Bool { searching }
    var resultCount: Int { all.count }
    var channelSummary: JSON { ["total": channelTotal, "returned": channelReturned, "errors": channelErrors.map { "\($0.0)：\($0.1)" }] }
    var shownResources: [Resource] { shown }

    func previewBanner() {
        query = "星港往事"
        searchBox.field.stringValue = query
        searchBox.clearButton.isHidden = false
        channelTotal = 8
        channelReturned = 8
        channelErrors = (1...8).map { ("@channel\($0)", "连接超时（检查网络或代理设置）") }
        searching = false
        setBanner(true)
        updateEmpty()
        updateStatus()
    }

    func previewDropdown(_ items: [String]) {
        history = items
        searchBox.focused = true
        dropdown.set(items)
        dropdown.isHidden = false
    }

    func previewEmpty(_ items: [String]) {
        history = items
        updateEmpty()
    }

    func previewReset() {
        dropdown.isHidden = true
        searchBox.focused = false
        resetToEmpty()
    }
}

/// 带闭包的菜单项
final class ClosureMenuItem: NSMenuItem {
    private let handler: () -> Void
    init(title: String, action: @escaping () -> Void) {
        handler = action
        super.init(title: title, action: #selector(run), keyEquivalent: "")
        target = self
    }
    required init(coder: NSCoder) { fatalError() }
    @objc private func run() { handler() }
}
