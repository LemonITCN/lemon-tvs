import AppKit

/// 颜色与字体（docs/design.md「品牌与颜色」），浅色 / 深色跟随系统
enum Theme {
    static let windowBg = dyn(0xF8FAF3, 0x15181A)
    static let card = dyn(0xFFFFFF, 0x1E2225)
    static let separator = dyn(0xE6EAE0, 0x2C3134)
    static let text = dyn(0x1F2A20, 0xECEFE8)
    static let secondary = dyn(0x6B766C, 0x9AA39B)
    static let primary = rgb(0xFFE73C)
    static let primaryText = rgb(0x23341E)
    static let accent = dyn(0x286C2D, 0x7BE36F)
    static let highlightBg = dyn(0xFFF6B8, 0x4A4520)
    static let invalid = dyn(0xD64545, 0xFF7B7B)
    static let selection = dyn(0xFFF8CC, 0x3A3820)
    /// 次要按钮按下 / 悬停的底色
    static let pressed = dyn(0xEEF1E8, 0x2A2F32)

    static func rgb(_ v: UInt32, alpha: CGFloat = 1) -> NSColor {
        NSColor(srgbRed: CGFloat((v >> 16) & 0xFF) / 255, green: CGFloat((v >> 8) & 0xFF) / 255, blue: CGFloat(v & 0xFF) / 255, alpha: alpha)
    }

    static func dyn(_ light: UInt32, _ dark: UInt32) -> NSColor {
        let l = rgb(light), d = rgb(dark)
        return NSColor(name: nil) { ap in isDark(ap) ? d : l }
    }

    static func isDark(_ ap: NSAppearance) -> Bool {
        ap.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
    }

    /// "#3A7BFF" → 颜色
    static func hex(_ s: String) -> NSColor {
        let t = s.trimmingCharacters(in: CharacterSet(charactersIn: "# "))
        guard let v = UInt32(t, radix: 16) else { return secondary }
        return rgb(v)
    }

    static func font(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSFont {
        NSFont.systemFont(ofSize: size, weight: weight)
    }

    static func mono(_ size: CGFloat) -> NSFont {
        NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
    }

    static func symbol(_ name: String, _ size: CGFloat = 14, _ weight: NSFont.Weight = .regular) -> NSImage? {
        let img = NSImage(systemSymbolName: name, accessibilityDescription: nil)
        return img?.withSymbolConfiguration(.init(pointSize: size, weight: weight))
    }

    /// 界面标志图（assets/icon/mark-*.png，打包时拷进 Resources）；缺失时返回 nil，界面不显示标志
    static func markImage(_ size: Int) -> NSImage? {
        if let u = Bundle.main.url(forResource: "mark-\(size)", withExtension: "png"), let img = NSImage(contentsOf: u) {
            return img
        }
        // 开发时直接 swift run：到仓库 assets/icon 找
        if let root = ProcessInfo.processInfo.environment["LEMON_TVS_ASSETS_DIR"] {
            return NSImage(contentsOfFile: "\(root)/mark-\(size).png")
        }
        return nil
    }
}
