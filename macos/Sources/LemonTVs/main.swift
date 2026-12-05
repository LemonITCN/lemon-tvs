import AppKit

// 入口：普通启动 / 离屏自测（--selftest <输出目录>）/ 联网实测（--livetest <输出目录> [关键词]）
let app = NSApplication.shared
let args = CommandLine.arguments
var keepDelegate: NSApplicationDelegate

if let i = args.firstIndex(of: "--livetest") {
    // 联网实测：--livetest <输出目录> [关键词]
    let outDir = i + 1 < args.count ? args[i + 1] : "livetest"
    let q = i + 2 < args.count ? args[i + 2] : "凡人修仙传"
    let t = SelfTest(outDir: outDir, liveQuery: q)
    keepDelegate = t
    app.setActivationPolicy(.prohibited)
} else if let i = args.firstIndex(of: "--selftest") {
    let outDir = i + 1 < args.count ? args[i + 1] : "selftest"
    let t = SelfTest(outDir: outDir)
    keepDelegate = t
    app.setActivationPolicy(.prohibited)
} else {
    keepDelegate = AppDelegate()
    app.setActivationPolicy(.regular)
}
app.delegate = keepDelegate
app.run()
