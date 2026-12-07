using System.Globalization;
using System.Windows;
using System.Windows.Media;

namespace LemonTVs;

/// <summary>
/// 结果列表的一行（约 64 高），自绘以省内存：
/// 第一行标题（加粗、单行省略号、关键词高亮）；第二行 网盘圆点+名称 · 来源 · 更新日期 · 大小 · 状态标签。
/// DataContext 是 Res；行容器回收复用时只换 DataContext。
/// </summary>
internal sealed class ResultRow : FrameworkElement
{
    public const double RowHeight = 64;

    /// <summary>当前搜索的关键词（小写，按空白拆开），所有行共用</summary>
    public static string[] Terms = Array.Empty<string>();

    private static readonly Typeface TitleFace = new(Theme.UiFont, FontStyles.Normal, FontWeights.SemiBold, FontStretches.Normal);
    private static readonly Typeface MetaFace = new(Theme.UiFont, FontStyles.Normal, FontWeights.Normal, FontStretches.Normal);

    public ResultRow()
    {
        Height = RowHeight;
        SnapsToDevicePixels = true;
        DataContextChanged += (_, _) => InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (DataContext is not Res r) return;
        var w = ActualWidth;
        if (w <= 0) return;
        var dpi = VisualTreeHelper.GetDpi(this).PixelsPerDip;
        const double padX = 16;
        var maxW = Math.Max(10, w - padX * 2);

        // 透明底：整行都能点中
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(0, 0, w, RowHeight));

        // ---- 标题 ----
        var title = string.IsNullOrEmpty(r.Title) ? r.Url : r.Title.Replace('\n', ' ').Replace('\r', ' ');
        var ft = new FormattedText(title, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, TitleFace, 14, Theme.Brush(Theme.Text), dpi)
        {
            MaxTextWidth = maxW,
            MaxLineCount = 1,
            Trimming = TextTrimming.CharacterEllipsis,
        };
        var titleOrigin = new Point(padX, 11);
        if (Terms.Length > 0)
        {
            var lower = title.ToLowerInvariant();
            foreach (var term in Terms)
            {
                var idx = 0;
                while (term.Length > 0 && (idx = lower.IndexOf(term, idx, StringComparison.Ordinal)) >= 0)
                {
                    var geo = ft.BuildHighlightGeometry(titleOrigin, idx, term.Length);
                    // 被省略号截掉的部分不画高亮
                    if (geo != null && geo.Bounds.Right <= padX + maxW + 1) dc.DrawGeometry(Theme.Brush(Theme.HighlightBg), null, geo);
                    ft.SetForegroundBrush(Theme.Brush(Theme.Accent), idx, term.Length);
                    idx += term.Length;
                }
            }
        }
        dc.DrawText(ft, titleOrigin);

        // ---- 第二行 ----
        var y = 38.0;
        var x = padX;
        var p = Core.Provider(r.Provider);
        dc.DrawEllipse(Theme.Brush(Theme.Parse(p.Color)), null, new Point(x + 4, y + 9), 4, 4);
        x += 13;
        var meta = p.Name + "  ·  " + r.SourceLabel;
        var date = Fmt.Date(r.UpdatedAt);
        if (date.Length > 0) meta += "  ·  " + date;
        if (r.Size.Length > 0) meta += "  ·  " + r.Size;
        // 磁力显示做种人数（「做种 N」按有效色，「无人做种」按失效色）
        string? tag = r.SwarmText ?? r.HealthStatus switch { "VALID" => "有效", "INVALID" => "失效", _ => null };
        var tagColor = r.HealthStatus == "INVALID" ? Theme.Danger : Theme.Accent;
        FormattedText? tagText = tag == null ? null : new FormattedText(tag, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, MetaFace, 11.5, Theme.Brush(tagColor), dpi);
        var tagW = tagText == null ? 0 : tagText.Width + 10 + 10;
        var mt = new FormattedText(meta, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, MetaFace, 12, Theme.Brush(Theme.Text2), dpi)
        {
            MaxTextWidth = Math.Max(10, w - padX - x - tagW),
            MaxLineCount = 1,
            Trimming = TextTrimming.CharacterEllipsis,
        };
        dc.DrawText(mt, new Point(x, y + 9 - mt.Height / 2));
        if (tagText != null)
        {
            var tx = x + mt.WidthIncludingTrailingWhitespace + 10;
            var rect = new Rect(tx, y + 9 - tagText.Height / 2 - 1, tagText.Width + 10, tagText.Height + 2);
            dc.DrawRoundedRectangle(null, new Pen(Theme.Brush(tagColor), 1), rect, 4, 4);
            dc.DrawText(tagText, new Point(tx + 5, rect.Y + 1));
        }

        // ---- 底部分隔线 ----
        var pen = new Pen(Theme.Brush(Theme.Line), 1);
        var half = 0.5 / Math.Max(1, dpi);
        dc.DrawLine(pen, new Point(padX, RowHeight - half), new Point(w, RowHeight - half));
    }
}

/// <summary>二维码（qr.encode 的结果原生绘制；四周 4 格白边，深色模式下也是白底黑码）</summary>
internal sealed class QrView : FrameworkElement
{
    private string[] rows = Array.Empty<string>();
    private int size;

    public void SetCode(int size, string[] rows)
    {
        this.size = size;
        this.rows = rows;
        InvalidateVisual();
    }

    public void Clear() => SetCode(0, Array.Empty<string>());

    protected override void OnRender(DrawingContext dc)
    {
        var w = Math.Min(ActualWidth, ActualHeight);
        if (w <= 0) return;
        dc.DrawRectangle(Brushes.White, null, new Rect(0, 0, w, w));
        if (size <= 0 || rows.Length == 0) return;
        var total = size + 8;
        // 按整像素对齐模块，避免模块之间出现细缝
        var dpi = VisualTreeHelper.GetDpi(this).PixelsPerDip;
        var cellPx = Math.Floor(w * dpi / total);
        if (cellPx < 1) cellPx = 1;
        var cell = cellPx / dpi;
        var offset = Math.Round((w - cell * size) / 2 * dpi) / dpi;
        var geo = new StreamGeometry();
        using (var ctx = geo.Open())
        {
            for (var y = 0; y < rows.Length && y < size; y++)
            {
                var row = rows[y];
                var x = 0;
                while (x < row.Length && x < size)
                {
                    if (row[x] != '1')
                    {
                        x++;
                        continue;
                    }
                    var start = x;
                    while (x < row.Length && x < size && row[x] == '1') x++;
                    var rx = offset + start * cell;
                    var ry = offset + y * cell;
                    var rw = (x - start) * cell;
                    ctx.BeginFigure(new Point(rx, ry), true, true);
                    ctx.LineTo(new Point(rx + rw, ry), false, false);
                    ctx.LineTo(new Point(rx + rw, ry + cell), false, false);
                    ctx.LineTo(new Point(rx, ry + cell), false, false);
                }
            }
        }
        geo.Freeze();
        dc.DrawGeometry(Brushes.Black, null, geo);
    }
}
