import AppKit

// 通用小控件：全部自己在 draw() 里画，颜色随外观自动解析（不用 CALayer 颜色，免得切换深浅色时不刷新）

/// 纯色底 + 可选圆角 / 描边的容器
class BoxView: NSView {
    var fill: NSColor? { didSet { needsDisplay = true } }
    var stroke: NSColor? { didSet { needsDisplay = true } }
    var radius: CGFloat = 0 { didSet { needsDisplay = true } }
    /// 只画某一条边线（分隔条用）
    var edges: NSRectEdge? = nil

    init(fill: NSColor? = nil, stroke: NSColor? = nil, radius: CGFloat = 0) {
        self.fill = fill
        self.stroke = stroke
        self.radius = radius
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        let r = bounds.insetBy(dx: stroke == nil ? 0 : 0.5, dy: stroke == nil ? 0 : 0.5)
        let path = NSBezierPath(roundedRect: r, xRadius: radius, yRadius: radius)
        if let fill { fill.setFill(); path.fill() }
        if let stroke {
            stroke.setStroke()
            if let e = edges {
                let line = NSBezierPath()
                switch e {
                case .minY: line.move(to: NSPoint(x: 0, y: 0.5)); line.line(to: NSPoint(x: bounds.maxX, y: 0.5))
                case .maxY: line.move(to: NSPoint(x: 0, y: bounds.maxY - 0.5)); line.line(to: NSPoint(x: bounds.maxX, y: bounds.maxY - 0.5))
                case .minX: line.move(to: NSPoint(x: 0.5, y: 0)); line.line(to: NSPoint(x: 0.5, y: bounds.maxY))
                default: line.move(to: NSPoint(x: bounds.maxX - 0.5, y: 0)); line.line(to: NSPoint(x: bounds.maxX - 0.5, y: bounds.maxY))
                }
                line.lineWidth = 1
                line.stroke()
            } else {
                path.lineWidth = 1
                path.stroke()
            }
        }
    }
}

/// 1 像素分隔线
func separatorLine(vertical: Bool = false) -> BoxView {
    let v = BoxView(fill: Theme.separator)
    if vertical {
        v.widthAnchor.constraint(equalToConstant: 1).isActive = true
    } else {
        v.heightAnchor.constraint(equalToConstant: 1).isActive = true
    }
    return v
}

final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// 文字标签
func label(_ s: String = "", size: CGFloat = 13, weight: NSFont.Weight = .regular, color: NSColor = Theme.text, lines: Int = 1, selectable: Bool = false) -> NSTextField {
    let f = NSTextField(labelWithString: s)
    f.font = Theme.font(size, weight)
    f.textColor = color
    f.translatesAutoresizingMaskIntoConstraints = false
    f.maximumNumberOfLines = lines
    f.isSelectable = selectable
    if lines == 1 {
        f.lineBreakMode = .byTruncatingTail
        f.cell?.truncatesLastVisibleLine = true
    } else {
        f.lineBreakMode = .byWordWrapping
        f.cell?.wraps = true
        f.cell?.truncatesLastVisibleLine = true
    }
    return f
}

/// 扁平按钮：主按钮（柠檬黄）/ 次要按钮（卡片底 + 描边）/ 文字链接 / 图标按钮
final class FlatButton: NSButton {
    enum Style { case primary, secondary, link, icon, danger }

    var style: Style { didSet { needsDisplay = true } }
    var fontSize: CGFloat = 13 { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    var fixedHeight: CGFloat = 30
    var symbol: NSImage? { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    /// 链接 / 图标按钮的文字颜色
    var tint: NSColor? { didSet { needsDisplay = true } }
    private var hovering = false
    private var flashTimer: Timer?
    private var savedTitle: String?

    init(_ title: String, style: Style = .secondary, symbol: String? = nil, target: AnyObject? = nil, action: Selector? = nil) {
        self.style = style
        super.init(frame: .zero)
        self.title = title
        self.isBordered = false
        self.bezelStyle = .regularSquare
        self.setButtonType(.momentaryPushIn)
        self.target = target
        self.action = action
        self.focusRingType = .none
        if let symbol { self.symbol = Theme.symbol(symbol, style == .icon ? 14 : 12, .medium) }
        translatesAutoresizingMaskIntoConstraints = false
        if style == .link || style == .icon { fixedHeight = style == .icon ? 26 : 20 }
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var title: String { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }

    private var textFont: NSFont { Theme.font(fontSize, style == .primary ? .semibold : .medium) }

    override var intrinsicContentSize: NSSize {
        let tw = title.isEmpty ? 0 : (title as NSString).size(withAttributes: [.font: textFont]).width.rounded(.up)
        let iw = symbol.map { $0.size.width } ?? 0
        let gap: CGFloat = (iw > 0 && tw > 0) ? 5 : 0
        let pad: CGFloat
        switch style {
        case .link: pad = 0
        case .icon: pad = title.isEmpty ? 6 : 8
        default: pad = 14
        }
        var w = tw + iw + gap + pad * 2
        if style == .icon && title.isEmpty { w = max(w, fixedHeight) }
        return NSSize(width: w, height: fixedHeight)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }

    override func resetCursorRects() {
        if style == .link { addCursorRect(bounds, cursor: .pointingHand) }
    }

    override func draw(_ dirtyRect: NSRect) {
        let pressed = isHighlighted
        let r = bounds.insetBy(dx: 0.5, dy: 0.5)
        let path = NSBezierPath(roundedRect: r, xRadius: 8, yRadius: 8)
        var fg: NSColor
        switch style {
        case .primary:
            (isEnabled ? Theme.primary : Theme.primary.withAlphaComponent(0.45)).setFill()
            path.fill()
            if pressed || hovering {
                NSColor.black.withAlphaComponent(pressed ? 0.12 : 0.05).setFill()
                path.fill()
            }
            fg = Theme.primaryText
        case .secondary, .danger:
            (pressed ? Theme.pressed : Theme.card).setFill()
            path.fill()
            (hovering ? Theme.secondary.withAlphaComponent(0.5) : Theme.separator).setStroke()
            path.lineWidth = 1
            path.stroke()
            fg = style == .danger ? Theme.invalid : Theme.text
        case .link:
            fg = tint ?? Theme.accent
            if pressed { fg = fg.withAlphaComponent(0.6) }
        case .icon:
            if pressed || hovering {
                (pressed ? Theme.separator : Theme.pressed).setFill()
                NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
            }
            fg = tint ?? Theme.secondary
        }
        if !isEnabled { fg = fg.withAlphaComponent(0.4) }
        let attrs: [NSAttributedString.Key: Any] = [.font: textFont, .foregroundColor: fg]
        let ts = title.isEmpty ? .zero : (title as NSString).size(withAttributes: attrs)
        let img = symbol.map { tinted($0, fg) }
        let iw = img?.size.width ?? 0
        let gap: CGFloat = (iw > 0 && ts.width > 0) ? 5 : 0
        let total = ts.width + iw + gap
        var x = style == .link ? 0 : ((bounds.width - total) / 2).rounded()
        if let img {
            let y = ((bounds.height - img.size.height) / 2).rounded()
            img.draw(in: NSRect(x: x, y: y, width: img.size.width, height: img.size.height))
            x += iw + gap
        }
        if !title.isEmpty {
            let y = ((bounds.height - ts.height) / 2)
            (title as NSString).draw(at: NSPoint(x: x, y: y), withAttributes: attrs)
        }
    }

    private func tinted(_ img: NSImage, _ color: NSColor) -> NSImage {
        let out = NSImage(size: img.size, flipped: false) { r in
            img.draw(in: r)
            color.set()
            r.fill(using: .sourceAtop)
            return true
        }
        return out
    }

    /// 短暂把标题换成别的文字（如「已复制」），1.5 秒后恢复
    func flash(_ text: String = "已复制") {
        if savedTitle == nil { savedTitle = title }
        title = text
        flashTimer?.invalidate()
        flashTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: false) { [weak self] _ in
            guard let self else { return }
            if let t = self.savedTitle { self.title = t }
            self.savedTitle = nil
        }
    }

    /// 改标题（考虑 flash 期间）
    func setTitleKeepingFlash(_ t: String) {
        if savedTitle != nil { savedTitle = t } else { title = t }
    }
}

/// 网盘彩色小圆点
final class DotView: NSView {
    var color: NSColor = Theme.secondary { didSet { needsDisplay = true } }
    init(size: CGFloat = 8) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: size).isActive = true
        heightAnchor.constraint(equalToConstant: size).isActive = true
    }
    required init?(coder: NSCoder) { fatalError() }
    override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        NSBezierPath(ovalIn: bounds).fill()
    }
}

/// 状态标签：有效（绿）/ 失效（红）
final class TagView: NSView {
    private(set) var status = "UNKNOWN"
    private var text = ""
    private var color: NSColor = Theme.accent
    private let font = Theme.font(11, .medium)

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }
    required init?(coder: NSCoder) { fatalError() }

    func set(_ status: String, swarm: String? = nil) {
        self.status = status
        switch status {
        case "VALID": text = "有效"; color = Theme.accent
        case "INVALID": text = "失效"; color = Theme.invalid
        default: text = ""
        }
        if let swarm { text = swarm }
        isHidden = text.isEmpty
        invalidateIntrinsicContentSize()
        needsDisplay = true
    }

    override var intrinsicContentSize: NSSize {
        let w = (text as NSString).size(withAttributes: [.font: font]).width.rounded(.up)
        return NSSize(width: w + 12, height: 18)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard !text.isEmpty else { return }
        let p = NSBezierPath(roundedRect: bounds, xRadius: 4, yRadius: 4)
        color.withAlphaComponent(0.14).setFill()
        p.fill()
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let s = (text as NSString).size(withAttributes: attrs)
        (text as NSString).draw(at: NSPoint(x: (bounds.width - s.width) / 2, y: (bounds.height - s.height) / 2), withAttributes: attrs)
    }
}

/// 筛选条上的单个标签（可带圆点）：选中为柠檬黄底
final class ChipButton: NSControl {
    let key: String
    private let text: String
    private let dot: NSColor?
    var selected = false { didSet { needsDisplay = true } }
    private let chipFont = Theme.font(12, .medium)
    private var hovering = false

    init(key: String, text: String, dot: NSColor?) {
        self.key = key
        self.text = text
        self.dot = dot
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }
    required init?(coder: NSCoder) { fatalError() }

    override var intrinsicContentSize: NSSize {
        let w = (text as NSString).size(withAttributes: [.font: chipFont]).width.rounded(.up)
        return NSSize(width: w + 24 + (dot == nil ? 0 : 14), height: 28)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }
    override func mouseDown(with event: NSEvent) {
        sendAction(action, to: target)
    }

    override func draw(_ dirtyRect: NSRect) {
        let r = bounds.insetBy(dx: 0.5, dy: 0.5)
        let p = NSBezierPath(roundedRect: r, xRadius: r.height / 2, yRadius: r.height / 2)
        let fg: NSColor
        if selected {
            Theme.primary.setFill(); p.fill()
            fg = Theme.primaryText
        } else {
            (hovering ? Theme.pressed : Theme.card).setFill(); p.fill()
            Theme.separator.setStroke(); p.lineWidth = 1; p.stroke()
            fg = Theme.text
        }
        var x: CGFloat = 12
        if let dot {
            let d = NSRect(x: x, y: (bounds.height - 8) / 2, width: 8, height: 8)
            dot.setFill()
            NSBezierPath(ovalIn: d).fill()
            if selected {
                Theme.primaryText.withAlphaComponent(0.25).setStroke()
                NSBezierPath(ovalIn: d.insetBy(dx: -0.5, dy: -0.5)).stroke()
            }
            x += 14
        }
        let attrs: [NSAttributedString.Key: Any] = [.font: chipFont, .foregroundColor: fg]
        let s = (text as NSString).size(withAttributes: attrs)
        (text as NSString).draw(at: NSPoint(x: x, y: (bounds.height - s.height) / 2), withAttributes: attrs)
    }
}

/// 二维码（qr.encode 的 rows），四周 4 格白边；深色模式下也是白底黑码
final class QRView: NSView {
    var rows: [String] = [] { didSet { needsDisplay = true } }

    init(side: CGFloat = 160) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        widthAnchor.constraint(equalToConstant: side).isActive = true
        heightAnchor.constraint(equalToConstant: side).isActive = true
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.white.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        let n = rows.count
        guard n > 0 else { return }
        let total = CGFloat(n + 8)
        // 模块取整到像素，剩余的平均分到两边白边
        let scale = window?.backingScaleFactor ?? 2
        let m = max(1 / scale, (bounds.width / total * scale).rounded(.down) / scale)
        let origin = ((bounds.width - m * CGFloat(n)) / 2 * scale).rounded() / scale
        NSColor.black.setFill()
        for (y, row) in rows.enumerated() {
            var x = 0
            for c in row.utf8 {
                if c == UInt8(ascii: "1") {
                    NSRect(x: origin + CGFloat(x) * m, y: origin + CGFloat(y) * m, width: m, height: m).fill()
                }
                x += 1
            }
        }
    }
}

/// 剪贴板
enum Clipboard {
    static func copy(_ s: String) {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(s, forType: .string)
    }
}

func openURL(_ s: String) {
    if let u = URL(string: s.trimmingCharacters(in: .whitespacesAndNewlines)) {
        NSWorkspace.shared.open(u)
    }
}

/// 小转圈
func spinner() -> NSProgressIndicator {
    let p = NSProgressIndicator()
    p.style = .spinning
    p.controlSize = .small
    p.isDisplayedWhenStopped = false
    p.translatesAutoresizingMaskIntoConstraints = false
    return p
}

extension NSView {
    func pin(_ v: NSView, insets: NSEdgeInsets = NSEdgeInsets()) {
        v.translatesAutoresizingMaskIntoConstraints = false
        addSubview(v)
        NSLayoutConstraint.activate([
            v.leadingAnchor.constraint(equalTo: leadingAnchor, constant: insets.left),
            v.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -insets.right),
            v.topAnchor.constraint(equalTo: topAnchor, constant: insets.top),
            v.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -insets.bottom),
        ])
    }
}

func hstack(_ views: [NSView], spacing: CGFloat = 8, align: NSLayoutConstraint.Attribute = .centerY) -> NSStackView {
    let s = NSStackView(views: views)
    s.orientation = .horizontal
    s.spacing = spacing
    s.alignment = align
    s.translatesAutoresizingMaskIntoConstraints = false
    return s
}

func vstack(_ views: [NSView], spacing: CGFloat = 8, align: NSLayoutConstraint.Attribute = .leading) -> NSStackView {
    let s = NSStackView(views: views)
    s.orientation = .vertical
    s.spacing = spacing
    s.alignment = align
    s.translatesAutoresizingMaskIntoConstraints = false
    return s
}
