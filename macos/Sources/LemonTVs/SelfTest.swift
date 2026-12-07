import AppKit

/// 离屏自测：`LemonTVs --selftest <输出目录>`
/// 用临时数据目录初始化内核，跑几个本地方法，把主窗口 / 详情面板 / 设置各标签渲染成 PNG（浅色 + 深色），写 report.json 后退出。
final class SelfTest: NSObject, NSApplicationDelegate {
    private let out: URL
    private var checks: [JSON] = []
    private var shots: [String] = []
    private var ok = true
    private var tempDir: URL!

    /// 非空时跑联网实测（真实搜索这个关键词），否则只跑离屏自测
    private let liveQuery: String?

    init(outDir: String, liveQuery: String? = nil) {
        out = URL(fileURLWithPath: outDir, isDirectory: true)
        self.liveQuery = liveQuery
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // 不能放进 DispatchQueue.main.async：自测里要转 runloop 等主队列上的回调，主队列块里嵌套转不动
        perform(#selector(run), with: nil, afterDelay: 0)
    }

    private func record(_ name: String, _ pass: Bool, _ detail: Any) {
        if !pass { ok = false }
        checks.append(["name": name, "ok": pass, "detail": detail])
        FileHandle.standardError.write("[selftest] \(pass ? "通过" : "失败") \(name)\n".data(using: .utf8)!)
    }

    /// 转主线程 runloop 等后台调用（界面刷新也要跑起来）
    private func spin(_ seconds: Double) {
        RunLoop.main.run(until: Date().addingTimeInterval(seconds))
    }

    private func waitIdle(timeout: Double = 10) {
        let end = Date().addingTimeInterval(timeout)
        repeat { spin(0.05) } while Kernel.shared.inFlight > 0 && Date() < end
        spin(0.15)
    }

    private func callSync(_ m: String, _ p: JSON = [:]) -> Result<Any, KernelError> {
        var res: Result<Any, KernelError>?
        Kernel.shared.call(m, p) { res = $0 }
        let end = Date().addingTimeInterval(20)
        while res == nil && Date() < end { spin(0.02) }
        return res ?? .failure(KernelError(message: "超时"))
    }

    @objc private func run() {
        do {
            try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        } catch {
            FileHandle.standardError.write("无法创建输出目录：\(error)\n".data(using: .utf8)!)
            exit(1)
        }
        tempDir = FileManager.default.temporaryDirectory.appendingPathComponent("lemontvs-selftest-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        setenv("LEMON_TVS_DATA_DIR", tempDir.path, 1)

        // 1 内核初始化 + 本地方法
        var initRes: Result<JSON, KernelError>?
        Kernel.shared.start(dataDir: tempDir.path) { initRes = $0 }
        let end = Date().addingTimeInterval(20)
        while initRes == nil && Date() < end { spin(0.02) }
        switch initRes {
        case .success(let info)?:
            record("init", true, ["data_dir": info["data_dir"] ?? ""])
        case .failure(let e)?:
            record("init", false, e.message)
            finish()
            return
        case nil:
            record("init", false, "超时")
            finish()
            return
        }

        switch callSync("app.info") {
        case .success(let v):
            let d = v as? JSON ?? [:]
            let version = d["version"] as? String ?? ""
            let providers = (d["providers"] as? [JSON])?.count ?? 0
            record("app.info", !version.isEmpty && providers > 0 && version == Kernel.version, ["version": version, "ltv_version": Kernel.version, "providers": providers])
        case .failure(let e): record("app.info", false, e.message)
        }

        switch callSync("link.parse", ["text": "星港往事 4K 链接：https://pan.quark.cn/s/b5578950b8ac 提取码：ab12\n百度 https://pan.baidu.com/s/1abcDEFghiJKL?pwd=x7k9"]) {
        case .success(let v):
            let links = (v as? JSON)?["links"] as? [JSON] ?? []
            let quark = links.first { $0["provider"] as? String == "quark" }
            let pass = links.count >= 2 && quark != nil
            record("link.parse", pass, ["count": links.count, "providers": links.compactMap { $0["provider"] }, "quark_password": quark?["password"] ?? ""])
        case .failure(let e): record("link.parse", false, e.message)
        }

        switch callSync("qr.encode", ["text": "https://pan.quark.cn/s/b5578950b8ac"]) {
        case .success(let v):
            let d = v as? JSON ?? [:]
            let size = (d["size"] as? NSNumber)?.intValue ?? 0
            let rows = d["rows"] as? [String] ?? []
            record("qr.encode", size > 0 && rows.count == size && rows.allSatisfy { $0.count == size }, ["size": size])
        case .failure(let e): record("qr.encode", false, e.message)
        }

        switch callSync("channels.list") {
        case .success(let v):
            let list = v as? [JSON] ?? []
            record("channels.list", !list.isEmpty, ["count": list.count, "enabled": list.filter { $0["enabled"] as? Bool == true }.count])
        case .failure(let e): record("channels.list", false, e.message)
        }

        if let q = liveQuery {
            runLive(q)
        } else {
            // 2 截图
            for dark in [false, true] {
                renderAll(dark: dark)
            }
        }
        finish()
    }

    // MARK: 联网实测（--livetest）：真实搜索 + 详情复制 + 设置各页读写

    private func get(_ m: String, _ p: JSON = [:]) -> Any? {
        if case .success(let v) = callSync(m, p) { return v }
        return nil
    }

    private func runLive(_ q: String) {
        let ap = appearance(false)
        let main = MainWindowController(remember: false)
        main.window?.appearance = ap
        main.window?.setFrame(NSRect(x: -20000, y: -20000, width: 1080, height: 720), display: false)
        main.window?.delegate = nil
        main.didInit()
        waitIdle()

        // 1 搜索：记录结果数随时间的变化
        let t0 = Date()
        main.startSearch(q)
        var samples: [JSON] = []
        var early = false
        while Date().timeIntervalSince(t0) < 120 {
            spin(0.2)
            let t = Date().timeIntervalSince(t0)
            let c = main.resultCount
            if (samples.last?["count"] as? Int) != c {
                samples.append(["t": (t * 10).rounded() / 10, "count": c, "channels_returned": main.channelSummary["returned"] ?? 0])
            }
            if !early && c > 0 && main.isSearching {
                snap(main.window!, "live-1-searching")
                early = true
            }
            if !main.isSearching && t > 0.5 { break }
        }
        let elapsed = Date().timeIntervalSince(t0)
        waitIdle()
        snap(main.window!, "live-2-done")
        let grew = Set(samples.compactMap { $0["count"] as? Int }).count >= 2
        record("search 结果陆续出现", main.resultCount > 0 && grew && !main.isSearching,
               ["query": q, "total": main.resultCount, "seconds": (elapsed * 10).rounded() / 10, "samples": samples, "channels": main.channelSummary])

        // 2 详情 + 复制
        if !main.shownResources.isEmpty {
            main.table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            main.table.scrollRowToVisible(0)
            waitIdle(timeout: 25)
            snap(main.window!, "live-3-detail")
            let r = main.shownResources[0]
            let pb = NSPasteboard.general
            let saved = pb.string(forType: .string)
            if let panel = main.window?.contentView?.subviews.first(where: { $0 is DetailPanel }) as? DetailPanel {
                panel.testCopyLink()
                let got = pb.string(forType: .string) ?? ""
                record("详情 复制链接", got == r.copyText, ["copied": got, "title": r.title])
                snap(main.window!, "live-4-copied")
            } else {
                record("详情 复制链接", false, "找不到详情面板")
            }
            // 还原用户的剪贴板
            pb.clearContents()
            if let saved { pb.setString(saved, forType: .string) }
        }

        // 2b「下载」分区：磁力 / ED2K，做种多的在前
        main.testSetFilter(MainWindowController.downloadKey)
        waitIdle()
        let dl = main.shownResources
        snap(main.window!, "live-5-downloads")
        if !dl.isEmpty {
            main.table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            waitIdle(timeout: 25)
            snap(main.window!, "live-6-download-detail")
        }
        let sortedBySeeders = zip(dl, dl.dropFirst()).allSatisfy { ($0.seeders ?? -1) >= ($1.seeders ?? -1) }
        record("下载分区", !dl.isEmpty && dl.allSatisfy { $0.isDownload } && sortedBySeeders,
               ["count": dl.count, "top": dl.prefix(5).map { ["title": $0.title, "seeders": $0.seeders ?? -1, "size": $0.size] }])
        main.testSetFilter(nil)
        main.window?.orderOut(nil)

        // 3 设置各页读写
        let sw = SettingsWindowController()
        sw.window?.appearance = ap
        sw.window?.setFrameOrigin(NSPoint(x: -20000, y: -20000))

        sw.select(.general); waitIdle()
        (sw.pane(.general) as? GeneralPane)?.testSetLimit(500); waitIdle()
        let lim = ((get("settings.get") as? JSON)?["result_limit"] as? NSNumber)?.intValue
        snap(sw.window!, "live-settings-general")
        (sw.pane(.general) as? GeneralPane)?.testSetLimit(300); waitIdle()
        record("设置 通用 读写", lim == 500, ["result_limit_after_set": lim ?? -1])

        sw.select(.network); waitIdle()
        let net = sw.pane(.network) as? NetworkPane
        net?.testSetProxy(mode: "custom", url: "这不是地址::"); waitIdle()
        let errShown = net?.testError ?? ""
        snap(sw.window!, "live-settings-network-error")
        net?.testSetProxy(mode: "custom", url: "http://127.0.0.1:7890"); waitIdle()
        let st1 = get("settings.get") as? JSON ?? [:]
        snap(sw.window!, "live-settings-network-custom")
        net?.testSetProxy(mode: "system", url: nil); waitIdle()
        let st2 = get("settings.get") as? JSON ?? [:]
        record("设置 网络 读写", !errShown.isEmpty && st1["proxy_mode"] as? String == "custom" && st1["proxy_url"] as? String == "http://127.0.0.1:7890" && st2["proxy_mode"] as? String == "system",
               ["error_shown": errShown, "custom": st1["proxy_url"] ?? "", "after": st2["proxy_mode"] ?? ""])

        sw.select(.channels); waitIdle()
        let ch = sw.pane(.channels) as? ChannelsPane
        ch?.testAdd("LemonTvsSelfTest"); waitIdle()
        let added = (get("channels.list") as? [JSON] ?? []).contains { $0["id"] as? String == "LemonTvsSelfTest" }
        snap(sw.window!, "live-settings-channels")
        ch?.testRemove("LemonTvsSelfTest"); waitIdle()
        let removed = !(get("channels.list") as? [JSON] ?? []).contains { $0["id"] as? String == "LemonTvsSelfTest" }
        record("设置 频道 读写", added && removed, ["added": added, "removed": removed, "message": ch?.testResult ?? ""])

        sw.select(.drives); waitIdle()
        (sw.pane(.drives) as? DrivesPane)?.testSetFolder("quark", "selftest-folder"); waitIdle()
        let folder = (get("drives.list") as? [JSON] ?? []).first { $0["provider"] as? String == "quark" }?["folder"] as? String
        snap(sw.window!, "live-settings-drives")
        (sw.pane(.drives) as? DrivesPane)?.testSetFolder("quark", ""); waitIdle()
        record("设置 我的网盘 读写", folder == "selftest-folder", ["folder": folder ?? ""])

        sw.select(.mcp); waitIdle()
        let mcp = sw.pane(.mcp) as? MCPPane
        mcp?.testToggle(true); waitIdle()
        let running = (get("mcp.status") as? JSON)?["running"] as? Bool ?? false
        snap(sw.window!, "live-settings-mcp")
        mcp?.testToggle(false); waitIdle()
        let stopped = !((get("mcp.status") as? JSON)?["running"] as? Bool ?? true)
        record("设置 MCP 开关", running && stopped, ["running_after_start": running, "stopped": stopped])

        sw.select(.about); waitIdle()
        snap(sw.window!, "live-settings-about")
        sw.window?.orderOut(nil)
    }

    /// 顶栏在透明标题栏区域里：确认点击确实落到搜索框 / 设置按钮上，而不是被标题栏吃掉
    private func checkTitlebarHits(_ main: MainWindowController) {
        guard let w = main.window, let frameView = w.contentView?.superview else { return }
        func hit(_ v: NSView, dy: CGFloat) -> NSView? {
            let r = v.convert(v.bounds, to: nil)
            return frameView.hitTest(NSPoint(x: r.midX, y: r.midY + dy))
        }
        func inside(_ h: NSView?, _ target: NSView) -> Bool {
            guard let h else { return false }
            return h === target || h.isDescendant(of: target) || (h as? NSTextView)?.delegate === main.searchBox.field
        }
        let box = main.searchBox
        let gear = main.gearButton
        let r1 = hit(box, dy: 10), r2 = hit(box, dy: -10), r3 = hit(gear, dy: 0)
        let pass = inside(r1, box) && inside(r2, box) && inside(r3, gear)
        record("顶栏点击命中", pass, ["search_top": "\(r1.map { type(of: $0) } as Any)", "search_bottom": "\(r2.map { type(of: $0) } as Any)", "gear": "\(r3.map { type(of: $0) } as Any)"])
    }

    private func appearance(_ dark: Bool) -> NSAppearance {
        NSAppearance(named: dark ? .darkAqua : .aqua)!
    }

    private func renderAll(dark: Bool) {
        let suffix = dark ? "dark" : "light"
        let ap = appearance(dark)

        // 主窗口：空状态
        let main = MainWindowController(remember: false)
        main.window?.appearance = ap
        main.window?.setFrame(NSRect(x: -20000, y: -20000, width: 1080, height: 720), display: false)
        main.window?.delegate = nil // 自测时关窗口不退出
        main.didInit()
        waitIdle()
        main.previewEmpty(SelfTest.historySample)
        snap(main.window!, "main-empty-\(suffix)")
        if !dark { checkTitlebarHits(main) }

        // 最近搜索下拉
        main.previewDropdown(SelfTest.historySample)
        snap(main.window!, "main-history-\(suffix)")
        main.previewReset()

        // 结果 + 详情
        main.loadForPreview(query: "星港往事", items: SelfTest.sample(), channels: 8, errors: [("@wpan8", "连接超时（检查网络或代理设置）")], selectIndex: 0)
        waitIdle()
        snap(main.window!, "main-results-\(suffix)")
        if let root = main.window?.contentView, let panel = root.subviews.first(where: { $0 is DetailPanel }) {
            snapView(panel, ap, "detail-\(suffix)")
        }

        // 全部频道失败的提示条
        main.previewReset()
        waitIdle()
        main.previewBanner()
        waitIdle()
        snap(main.window!, "main-offline-\(suffix)")
        main.window?.orderOut(nil)

        // 设置窗口各标签
        let settings = SettingsWindowController()
        settings.window?.appearance = ap
        settings.window?.setFrameOrigin(NSPoint(x: -20000, y: -20000))
        for t in SettingsTab.allCases {
            settings.select(t)
            waitIdle()
            if t == .update {
                // 更新页：用一份示例状态把新版本卡片、下载进度与上次失败都画出来
                UpdateState.shared.apply([
                    "current": "1.0.20", "latest": "1.0.21", "available": true, "checking": false,
                    "checked_at": "2026-12-05T06:00:00.000Z", "published_at": "2026-12-05T05:00:00Z",
                    "notes": "- 新增客户端自动更新\n- 修复若干问题", "can_install": true, "action": "restart", "size": 12_345_678,
                    "release_url": "https://github.com/LemonITCN/lemon-tvs/releases", "auto_check": true,
                    "download": ["state": "downloading", "done": 4_000_000, "total": 12_345_678],
                    "last_result": ["ok": false, "from": "1.0.19", "to": "1.0.20", "message": "新版本的代码签名与当前程序不是同一签名身份"],
                ])
                waitIdle()
            }
            snap(settings.window!, "settings-\(t.rawValue)-\(suffix)")
        }
        settings.window?.orderOut(nil)
    }

    /// 整个窗口（含标题栏 / 工具栏）离屏渲染
    private func snap(_ w: NSWindow, _ name: String) {
        // 放到屏幕外再 orderFront，保证表格等懒加载的视图都布局好
        let f = w.frame
        w.setFrameOrigin(NSPoint(x: -20000, y: -20000))
        w.orderFront(nil)
        if let main = w.windowController as? MainWindowController { main.layoutTrafficLights() }
        w.contentView?.layoutSubtreeIfNeeded()
        w.displayIfNeeded()
        spin(0.2)
        _ = f
        let view = w.contentView?.superview ?? w.contentView!
        snapView(view, w.appearance ?? NSAppearance.currentDrawing(), name)
    }

    private func snapView(_ view: NSView, _ ap: NSAppearance, _ name: String) {
        var data: Data?
        ap.performAsCurrentDrawingAppearance {
            view.layoutSubtreeIfNeeded()
            guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
            view.cacheDisplay(in: view.bounds, to: rep)
            data = rep.representation(using: .png, properties: [:])
        }
        let url = out.appendingPathComponent("\(name).png")
        if let data, (try? data.write(to: url)) != nil {
            shots.append(url.lastPathComponent)
        } else {
            record("screenshot \(name)", false, "渲染失败")
        }
    }

    private func finish() {
        let report: JSON = [
            "ok": ok,
            "version": Kernel.version,
            "checks": checks,
            "screenshots": shots,
            "data_dir": tempDir?.path ?? "",
        ]
        if let d = try? JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]) {
            try? d.write(to: out.appendingPathComponent("report.json"))
        }
        if let t = tempDir { try? FileManager.default.removeItem(at: t) }
        FileHandle.standardError.write("[selftest] \(ok ? "全部通过" : "有失败项")，截图 \(shots.count) 张 → \(out.path)\n".data(using: .utf8)!)
        exit(ok ? 0 : 1)
    }

    static let historySample = ["星港往事", "山海纪行 第二季", "深海之光", "城市夜航", "北境来信"]

    /// 截图用的示例数据（只用于离屏渲染，不写入内核）
    static func sample() -> [Resource] {
        let y = Calendar.current.component(.year, from: Date())
        func r(_ i: Int, _ title: String, _ p: String, _ src: String, _ date: String, _ health: String, pwd: String = "", note: String = "") -> Resource {
            Resource(id: "sample\(i)", title: title, note: note.isEmpty ? title : note,
                     url: p == "baidu" ? "https://pan.baidu.com/s/1Abc\(i)DefGhiJkl" : "https://pan.quark.cn/s/b5578950b8a\(i)",
                     password: pwd, provider: p, source: src, sourceURL: src == "local" ? "" : "https://t.me/\(src.dropFirst(3))/12\(i)",
                     updatedAt: date, health: health)
        }
        let longNote = """
        名称：星港往事 第二季（\(y)）4K 高码率
        描述：星港往事第二季，全 24 集，4K 高码率版本，画质清晰。
        链接：https://pan.quark.cn/s/b5578950b8a0
        大小：320 GB
        标签：#星港往事 #科幻 #4K
        来自：@Quark_Movies
        投稿：匿名
        频道：@Quark_Movies
        """
        return [
            r(0, "星港往事 第二季（\(y)）4K 高码率 全 24 集 附幕后特辑", "quark", "tg:Quark_Movies", "\(y)-12-05T06:00:00.000Z", "VALID", note: longNote),
            r(1, "星港往事 第一季 全 20 集 1080P 国语中字", "baidu", "tg:BaiduCloudDisk", "\(y)-12-04T10:00:00.000Z", "UNKNOWN", pwd: "x7k9"),
            r(2, "星港往事 旧版合集", "xunlei", "tg:XunleiPan", "\(y)-11-28T08:00:00.000Z", "INVALID"),
            r(3, "星港往事 剧场版 4K", "aliyun", "local", "\(y)-11-20T08:00:00.000Z", "UNKNOWN"),
            r(4, "星港往事 原声音乐 无损", "quark", "tg:QuarkFree", "\(y - 1)-08-02T08:00:00.000Z", "VALID"),
            r(5, "星港往事 有声书 全集 MP3", "uc", "tg:ucpan", "\(y - 1)-03-15T08:00:00.000Z", "UNKNOWN"),
            r(6, "星港往事 设定集 PDF", "123", "tg:pan123", "\(y - 2)-01-15T08:00:00.000Z", "UNKNOWN"),
        ]
    }
}
