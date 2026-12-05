// swift-tools-version:5.9
// 柠檬影视库 macOS 客户端（纯代码 AppKit）。
// 先由 scripts/build-macos.sh 编出 Rust 静态库通用版到 target/macos/universal/，再 swift build。
import Foundation
import PackageDescription

let repoRoot = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().path
let rustLibDir = ProcessInfo.processInfo.environment["LEMON_TVS_RUST_LIB_DIR"] ?? "\(repoRoot)/target/macos/universal"

let package = Package(
    name: "LemonTVs",
    platforms: [.macOS(.v13)],
    targets: [
        .systemLibrary(name: "CLemonTVs", path: "Sources/CLemonTVs"),
        .executableTarget(
            name: "LemonTVs",
            dependencies: ["CLemonTVs"],
            path: "Sources/LemonTVs",
            linkerSettings: [
                .unsafeFlags(["-L", rustLibDir]),
                .linkedLibrary("lemon_tvs_core"),
                // Rust 静态库依赖的系统库
                .linkedLibrary("resolv"),
                .linkedLibrary("iconv"),
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("AppKit"),
                // 没用到的系统库不真正加载
                .unsafeFlags(["-Xlinker", "-dead_strip_dylibs"]),
            ]
        ),
    ]
)
