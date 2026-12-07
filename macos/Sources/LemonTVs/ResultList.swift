import AppKit

/// 结果列表：回车 / ⌘C 复制、Esc、右键菜单都在这里转给控制器
final class ResultsTableView: NSTableView {
    var onActivate: ((Int) -> Void)?
    var onCopy: ((Int) -> Void)?
    var onEscape: (() -> Void)?
    var onUpAtTop: (() -> Void)?

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 36, 76: // 回车
            if selectedRow >= 0 { onActivate?(selectedRow) }
        case 53: // Esc
            onEscape?()
        case 126 where selectedRow <= 0: // 顶行再按上：回到搜索框
            onUpAtTop?()
        default:
            super.keyDown(with: event)
        }
    }

    @objc func copy(_ sender: Any?) {
        if selectedRow >= 0 { onCopy?(selectedRow) }
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(copy(_:)) { return selectedRow >= 0 }
        return super.validateUserInterfaceItem(item)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let row = self.row(at: convert(event.locationInWindow, from: nil))
        if row >= 0 && !selectedRowIndexes.contains(row) {
            selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        }
        return row >= 0 ? super.menu(for: event) : nil
    }
}

/// 选中行柠檬浅黄底 + 行间分隔线
final class ResultRowView: NSTableRowView {
    override func drawSelection(in dirtyRect: NSRect) {
        Theme.selection.setFill()
        bounds.fill()
    }

    override func drawSeparator(in dirtyRect: NSRect) {}

    override func drawBackground(in dirtyRect: NSRect) {
        super.drawBackground(in: dirtyRect)
        Theme.separator.setFill()
        NSRect(x: 16, y: bounds.maxY - 1, width: bounds.width - 32, height: 1).fill()
    }

    override var isFlipped: Bool { true }
    // 选中时文字颜色不反白
    override var interiorBackgroundStyle: NSView.BackgroundStyle { .normal }
    override var isEmphasized: Bool { get { false } set {} }
}

/// 两行：标题（加粗 + 关键词高亮）/ 网盘 · 来源 · 日期 · 状态
final class ResultCell: NSTableCellView {
    static let id = NSUserInterfaceItemIdentifier("result")
    private let titleField = label(size: 14, weight: .semibold)
    private let dot = DotView(size: 8)
    private let meta = label(size: 12, color: Theme.secondary)
    private let statusTag = TagView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        identifier = ResultCell.id
        addSubview(titleField)
        let line = hstack([dot, meta, statusTag], spacing: 6)
        line.setCustomSpacing(8, after: meta)
        addSubview(line)
        titleField.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        meta.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        NSLayoutConstraint.activate([
            titleField.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16),
            titleField.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -16),
            titleField.topAnchor.constraint(equalTo: topAnchor, constant: 12),
            line.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16),
            line.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -16),
            line.topAnchor.constraint(equalTo: titleField.bottomAnchor, constant: 5),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    func configure(_ r: Resource, keywords: [String]) {
        titleField.attributedStringValue = highlight(r.title, keywords: keywords, font: Theme.font(14, .semibold), color: Theme.text)
        let p = Kernel.shared.provider(r.provider)
        dot.color = p.color
        var parts = [p.name, r.sourceLabel]
        let d = Fmt.day(r.updatedAt)
        if !d.isEmpty { parts.append(d) }
        if !r.size.isEmpty { parts.append(r.size) }
        meta.stringValue = parts.joined(separator: " · ")
        statusTag.set(r.health, swarm: r.swarmText)
        toolTip = r.title
    }
}

/// 关键词高亮：高亮底色 + 强调色文字；单行省略号
func highlight(_ text: String, keywords: [String], font: NSFont, color: NSColor, truncate: Bool = true) -> NSAttributedString {
    let para = NSMutableParagraphStyle()
    para.lineBreakMode = truncate ? .byTruncatingTail : .byWordWrapping
    let s = NSMutableAttributedString(string: text, attributes: [.font: font, .foregroundColor: color, .paragraphStyle: para])
    let ns = text as NSString
    for k in keywords where !k.isEmpty {
        var range = NSRange(location: 0, length: ns.length)
        while range.length > 0 {
            let f = ns.range(of: k, options: [.caseInsensitive, .widthInsensitive], range: range)
            if f.location == NSNotFound { break }
            s.addAttributes([.backgroundColor: Theme.highlightBg, .foregroundColor: Theme.accent], range: f)
            let next = f.location + f.length
            range = NSRange(location: next, length: ns.length - next)
        }
    }
    return s
}
