import AppKit

/// 能报告获得焦点的输入框
final class FocusTextField: NSTextField {
    var onFocus: (() -> Void)?
    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        if ok { onFocus?() }
        return ok
    }
}

/// 顶栏搜索框：圆角 8、高 38，左侧放大镜，右侧清除按钮
final class SearchBox: NSView {
    let field = FocusTextField()
    private let icon = NSImageView()
    let clearButton = FlatButton("", style: .icon, symbol: "xmark.circle.fill")
    var focused = false { didSet { needsDisplay = true } }

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        icon.image = Theme.symbol("magnifyingglass", 14, .medium)
        icon.contentTintColor = Theme.secondary
        icon.translatesAutoresizingMaskIntoConstraints = false
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = Theme.font(14)
        field.textColor = Theme.text
        field.cell?.usesSingleLineMode = true
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.placeholderAttributedString = NSAttributedString(string: "搜索影视、剧集、动漫…", attributes: [.foregroundColor: Theme.secondary, .font: Theme.font(14)])
        field.translatesAutoresizingMaskIntoConstraints = false
        clearButton.fixedHeight = 22
        clearButton.toolTip = "清空（Esc）"
        clearButton.isHidden = true
        addSubview(icon)
        addSubview(field)
        addSubview(clearButton)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 38),
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            field.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            field.centerYAnchor.constraint(equalTo: centerYAnchor),
            field.trailingAnchor.constraint(equalTo: clearButton.leadingAnchor, constant: -4),
            clearButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            clearButton.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(field)
    }

    override func draw(_ dirtyRect: NSRect) {
        let r = bounds.insetBy(dx: focused ? 1 : 0.5, dy: focused ? 1 : 0.5)
        let p = NSBezierPath(roundedRect: r, xRadius: 8, yRadius: 8)
        Theme.card.setFill()
        p.fill()
        if focused {
            Theme.accent.withAlphaComponent(0.75).setStroke()
            p.lineWidth = 2
        } else {
            Theme.separator.setStroke()
            p.lineWidth = 1
        }
        p.stroke()
    }
}

/// 搜索框下方的最近搜索下拉（窗口内浮层）
final class HistoryDropdown: NSView {
    var onPick: ((String) -> Void)?
    var onDelete: ((String) -> Void)?
    var onClear: (() -> Void)?
    private let stack = vstack([], spacing: 0, align: .width)
    private(set) var items: [String] = []

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        shadow = {
            let s = NSShadow()
            s.shadowBlurRadius = 12
            s.shadowOffset = NSSize(width: 0, height: -3)
            s.shadowColor = NSColor.black.withAlphaComponent(0.18)
            return s
        }()
        pin(stack, insets: NSEdgeInsets(top: 6, left: 6, bottom: 6, right: 6))
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        let p = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 10, yRadius: 10)
        Theme.card.setFill()
        p.fill()
        Theme.separator.setStroke()
        p.stroke()
    }

    func set(_ keywords: [String]) {
        items = keywords
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let header = label("最近搜索", size: 11, weight: .medium, color: Theme.secondary)
        let hb = NSView()
        hb.translatesAutoresizingMaskIntoConstraints = false
        hb.addSubview(header)
        NSLayoutConstraint.activate([
            hb.heightAnchor.constraint(equalToConstant: 24),
            header.leadingAnchor.constraint(equalTo: hb.leadingAnchor, constant: 10),
            header.centerYAnchor.constraint(equalTo: hb.centerYAnchor),
        ])
        stack.addArrangedSubview(hb)
        for k in keywords {
            stack.addArrangedSubview(HistoryRow(keyword: k, onPick: { [weak self] in self?.onPick?(k) }, onDelete: { [weak self] in self?.onDelete?(k) }))
        }
        stack.addArrangedSubview(separatorLine())
        let clear = FlatButton("清除历史", style: .link, target: self, action: #selector(clearAll))
        clear.tint = Theme.secondary
        clear.fontSize = 12
        let fb = NSView()
        fb.translatesAutoresizingMaskIntoConstraints = false
        fb.addSubview(clear)
        NSLayoutConstraint.activate([
            fb.heightAnchor.constraint(equalToConstant: 30),
            clear.leadingAnchor.constraint(equalTo: fb.leadingAnchor, constant: 10),
            clear.centerYAnchor.constraint(equalTo: fb.centerYAnchor, constant: 2),
        ])
        stack.addArrangedSubview(fb)
    }

    @objc private func clearAll() { onClear?() }
}

private final class HistoryRow: NSView {
    private let onPick: () -> Void
    private var hovering = false
    private let del: FlatButton

    init(keyword: String, onPick: @escaping () -> Void, onDelete: @escaping () -> Void) {
        self.onPick = onPick
        del = FlatButton("", style: .icon, symbol: nil)
        del.symbol = Theme.symbol("xmark", 10, .semibold)
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        let icon = NSImageView(image: Theme.symbol("clock.arrow.circlepath", 12) ?? NSImage())
        icon.contentTintColor = Theme.secondary
        icon.translatesAutoresizingMaskIntoConstraints = false
        let t = label(keyword, size: 13)
        del.fixedHeight = 22
        del.toolTip = "删除这条记录"
        del.target = self
        del.action = #selector(delete)
        deleteAction = onDelete
        addSubview(icon); addSubview(t); addSubview(del)
        t.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 32),
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            t.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 8),
            t.centerYAnchor.constraint(equalTo: centerYAnchor),
            t.trailingAnchor.constraint(lessThanOrEqualTo: del.leadingAnchor, constant: -8),
            del.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            del.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }
    private var deleteAction: (() -> Void)?
    required init?(coder: NSCoder) { fatalError() }

    @objc private func delete() { deleteAction?() }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }
    override func mouseEntered(with event: NSEvent) { hovering = true; needsDisplay = true }
    override func mouseExited(with event: NSEvent) { hovering = false; needsDisplay = true }
    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onPick() }
    }
    override func mouseDown(with event: NSEvent) {}
    override func draw(_ dirtyRect: NSRect) {
        if hovering {
            Theme.pressed.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 6, yRadius: 6).fill()
        }
    }
}
