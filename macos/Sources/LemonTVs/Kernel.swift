import AppKit
import CLemonTVs

typealias JSON = [String: Any]

/// Rust 内核的封装：所有调用都在后台队列执行，结果切回主线程。
final class Kernel {
    static let shared = Kernel()

    /// 内核调用队列（并发：网络方法会阻塞几十秒，不能互相排队）
    private let queue = DispatchQueue(label: "cn.lemonit.lemontvs.kernel", qos: .userInitiated, attributes: .concurrent)
    /// 事件解析队列（串行，保证事件顺序）
    fileprivate let eventQueue = DispatchQueue(label: "cn.lemonit.lemontvs.events", qos: .userInitiated)
    private let ready = DispatchGroup()
    private var initError: String?

    /// 主线程上：事件分发（多个监听者）
    private var listeners: [UUID: (JSON) -> Void] = [:]
    /// 主线程上：进行中的调用数（自测用来等界面数据加载完）
    private(set) var inFlight = 0

    private(set) var info: JSON = [:]
    private(set) var providers: [String: Provider] = [:]
    private(set) var providerOrder: [String] = []

    struct Provider {
        let id: String
        let name: String
        let fullName: String
        let color: NSColor
    }

    private init() {
        ready.enter()
    }

    /// 初始化内核（后台执行），完成后在主线程回调 app.info 或错误
    func start(dataDir: String?, completion: @escaping (Result<JSON, KernelError>) -> Void) {
        inFlight += 1
        queue.async {
            let raw: UnsafeMutablePointer<CChar>? = dataDir.map { d in d.withCString { ltv_init($0) } } ?? ltv_init(nil)
            let r = Kernel.decode(raw)
            switch r {
            case .success:
                ltv_set_event_callback(kernelEventCallback, nil)
            case .failure(let e):
                self.initError = e.message
            }
            self.ready.leave()
            DispatchQueue.main.async {
                self.inFlight -= 1
                if case .success(let v) = r { self.setInfo(v as? JSON ?? [:]) }
                completion(r.map { $0 as? JSON ?? [:] })
            }
        }
    }

    private func setInfo(_ info: JSON) {
        self.info = info
        var map: [String: Provider] = [:]
        var order: [String] = []
        for p in info["providers"] as? [JSON] ?? [] {
            guard let id = p["id"] as? String else { continue }
            map[id] = Provider(id: id, name: p["name"] as? String ?? id, fullName: p["full_name"] as? String ?? id, color: Theme.hex(p["color"] as? String ?? ""))
            order.append(id)
        }
        providers = map
        providerOrder = order
    }

    func provider(_ id: String) -> Provider {
        providers[id] ?? Provider(id: id, name: id, fullName: id, color: Theme.secondary)
    }

    /// 异步调用，completion 在主线程
    func call(_ method: String, _ params: JSON = [:], completion: ((Result<Any, KernelError>) -> Void)? = nil) {
        inFlight += 1
        queue.async {
            let r = self.callSync(method, params)
            DispatchQueue.main.async {
                self.inFlight -= 1
                completion?(r)
            }
        }
    }

    /// 同步调用（只能在后台线程用）
    func callSync(_ method: String, _ params: JSON = [:]) -> Result<Any, KernelError> {
        ready.wait() // 初始化完成前到达的调用在这里等着（group 空了以后 wait 立即返回）
        if let e = initError { return .failure(KernelError(message: "内核初始化失败：\(e)")) }
        let body: String
        if let d = try? JSONSerialization.data(withJSONObject: params), let s = String(data: d, encoding: .utf8) {
            body = s
        } else {
            body = "{}"
        }
        let raw = method.withCString { m in body.withCString { p in ltv_call(m, p) } }
        return Kernel.decode(raw)
    }

    private static func decode(_ raw: UnsafeMutablePointer<CChar>?) -> Result<Any, KernelError> {
        guard let raw else { return .failure(KernelError(message: "内核没有返回结果")) }
        let s = String(cString: raw)
        ltv_free(raw)
        guard let d = s.data(using: .utf8), let obj = try? JSONSerialization.jsonObject(with: d, options: [.fragmentsAllowed]) as? JSON else {
            return .failure(KernelError(message: "内核返回的不是合法 JSON"))
        }
        if obj["ok"] as? Bool == true {
            return .success(obj["result"] ?? NSNull())
        }
        return .failure(KernelError(message: obj["error"] as? String ?? "未知错误"))
    }

    static var version: String { String(cString: ltv_version()) }

    // MARK: 事件

    @discardableResult
    func addListener(_ f: @escaping (JSON) -> Void) -> UUID {
        let id = UUID()
        listeners[id] = f
        return id
    }

    func removeListener(_ id: UUID) {
        listeners[id] = nil
    }

    fileprivate func dispatch(_ ev: JSON) {
        for f in listeners.values { f(ev) }
    }
}

struct KernelError: Error {
    let message: String
}

/// 内核事件回调：在内核工作线程上，先复制字符串，再到事件队列解析、切主线程分发
private let kernelEventCallback: ltv_event_cb = { ptr, _ in
    guard let ptr else { return }
    let s = String(cString: ptr)
    Kernel.shared.eventQueue.async {
        guard let d = s.data(using: .utf8), let ev = try? JSONSerialization.jsonObject(with: d) as? JSON else { return }
        DispatchQueue.main.async { Kernel.shared.dispatch(ev) }
    }
}

// MARK: - 数据

struct Resource {
    var id: String
    var title: String
    var note: String
    var url: String
    var password: String
    var provider: String
    var source: String
    var sourceURL: String
    var updatedAt: String
    var health: String
    /// 资源大小（种子站给的）
    var size: String = ""
    /// 磁力做种 / 下载中人数（nil 表示没查到）
    var seeders: Int?
    var leechers: Int?

    /// 磁力 / ED2K：放在「下载」分区
    var isDownload: Bool { Resource.downloadProviders.contains(provider) }
    static let downloadProviders: Set<String> = ["magnet", "ed2k"]

    init?(_ d: JSON) {
        guard let id = d["id"] as? String else { return nil }
        self.id = id
        title = d["title"] as? String ?? ""
        note = d["note"] as? String ?? ""
        url = d["url"] as? String ?? ""
        password = d["password"] as? String ?? ""
        provider = d["provider"] as? String ?? ""
        source = d["source"] as? String ?? ""
        sourceURL = d["source_url"] as? String ?? ""
        updatedAt = d["updated_at"] as? String ?? ""
        health = d["health_status"] as? String ?? "UNKNOWN"
        size = d["size"] as? String ?? ""
        seeders = (d["seeders"] as? NSNumber)?.intValue
        leechers = (d["leechers"] as? NSNumber)?.intValue
    }

    init(id: String, title: String, note: String, url: String, password: String, provider: String, source: String, sourceURL: String, updatedAt: String, health: String) {
        self.id = id; self.title = title; self.note = note; self.url = url; self.password = password
        self.provider = provider; self.source = source; self.sourceURL = sourceURL; self.updatedAt = updatedAt; self.health = health
    }

    /// 复制用文本：只复制完整地址（支持的网盘内核已把提取码写进地址），粘到浏览器直接能打开
    var copyText: String { url }

    /// 状态标签文字用：磁力显示做种人数
    var swarmText: String? {
        guard provider == "magnet" else { return nil }
        if health == "INVALID" { return "无人做种" }
        guard let s = seeders else { return nil }
        return "做种 \(s)"
    }

    var sourceLabel: String { Fmt.source(source) }
}

enum Fmt {
    private static let isoFrac: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f
    }()
    private static let iso = ISO8601DateFormatter()
    private static let short: DateFormatter = { let f = DateFormatter(); f.dateFormat = "MM-dd"; return f }()
    private static let long: DateFormatter = { let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd"; return f }()
    private static let full: DateFormatter = { let f = DateFormatter(); f.dateFormat = "yyyy-MM-dd HH:mm"; return f }()

    static func parse(_ s: String) -> Date? {
        isoFrac.date(from: s) ?? iso.date(from: s)
    }

    /// 今年 MM-dd，往年 yyyy-MM-dd
    static func day(_ s: String) -> String {
        guard let d = parse(s) else { return "" }
        let cal = Calendar.current
        return cal.component(.year, from: d) == cal.component(.year, from: Date()) ? short.string(from: d) : long.string(from: d)
    }

    static func dateTime(_ s: String?) -> String {
        guard let s, let d = parse(s) else { return "" }
        return full.string(from: d)
    }

    /// tg:xxx → @xxx，local → 本地索引
    static func source(_ s: String) -> String {
        if s == "local" || s.isEmpty { return "本地索引" }
        if s.hasPrefix("tg:") { return "@" + s.dropFirst(3) }
        if s.hasPrefix("site:") { return String(s.dropFirst(5)) }
        return s
    }
}
