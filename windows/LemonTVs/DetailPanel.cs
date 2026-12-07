using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;

namespace LemonTVs;

/// <summary>
/// 详情面板（docs/design.md「详情面板」，宽 360）：标题、网盘与状态、链接卡片、二维码、我的网盘、原文、来源。
/// 每次 Show 换一个资源时重建内容；异步加载的结果用 version 判断是否仍是当前资源。
/// </summary>
internal sealed class DetailPanel : Border
{
    private readonly MainWindow owner;
    private readonly StackPanel body = new() { Margin = new Thickness(20, 14, 20, 24) };
    private readonly ScrollViewer scroll;
    private int version;

    // 当前资源的界面部件
    private TextBlock? checkSpinner;
    private TextBlock? driveSpinner;
    private Button? checkButton;
    private StackPanel? statusLine;
    private QrView? qr;
    private StackPanel? driveSection;
    private Delivery? delivery;
    private DispatcherTimer? pollTimer;
    private string driveName = "";
    private bool noteExpanded;
    private bool checking;

    public Res? Current { get; private set; }

    public DetailPanel(MainWindow owner)
    {
        this.owner = owner;
        scroll = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = body };
        Child = scroll;
    }

    public void Clear()
    {
        version++;
        Current = null;
        StopPolling();
        if (checkSpinner != null) Ui.Spin(checkSpinner, false);
        if (driveSpinner != null) Ui.Spin(driveSpinner, false);
        driveSpinner = null;
        delivery = null;
        body.Children.Clear();
        qr = null;
        driveSection = null;
        statusLine = null;
        checkButton = null;
        checkSpinner = null;
        checking = false;
    }

    public void Show(Res r)
    {
        var same = ReferenceEquals(Current, r);
        Clear();
        Current = r;
        if (!same) noteExpanded = false;
        Build(r);
        scroll.ScrollToTop();
        _ = LoadAsync(r, version, autoCheck: !same);
    }

    /// <summary>资源字段变了（后到的批次覆盖、检测完成）：重建显示，保留转存状态</summary>
    public void Refresh(bool reloadDrive = false)
    {
        var r = Current;
        if (r == null) return;
        var keepDelivery = delivery;
        var keepChecking = checking;
        var offset = scroll.VerticalOffset;
        Clear();
        Current = r;
        Build(r);
        scroll.ScrollToVerticalOffset(offset);
        if (keepChecking) SetChecking(true);
        // 重新从 delivery.list 取记录（设置改动后），否则沿用当前转存状态
        delivery = reloadDrive ? null : keepDelivery;
        _ = LoadAsync(r, version, autoCheck: false);
    }

    public void OnThemeChanged() => qr?.InvalidateVisual();

    // ---------------------------------------------------------------

    private void Build(Res r)
    {
        // 顶部：关闭
        var top = new Grid();
        top.ColumnDefinitions.Add(Ui.Col(-1));
        top.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        var close = Ui.IconButton(Icons.Close, "关闭详情", owner.CloseDetail, 28);
        close.FontSize = 11;
        close.Margin = new Thickness(0, 0, -8, 0);
        top.Children.Add(Ui.At(close, 0, 1));
        body.Children.Add(top);

        // 1. 标题（可换行，可选中复制）
        var title = Ui.ReadOnlyText(string.IsNullOrEmpty(r.Title) ? r.Url : r.Title, wrap: true, size: 16);
        title.FontWeight = FontWeights.SemiBold;
        title.Margin = new Thickness(0, 0, 0, 10);
        Ui.AutomationName(title, "标题");
        body.Children.Add(title);

        // 2. 网盘圆点+全称 · 状态标签 · 检测
        var p = Core.Provider(r.Provider);
        statusLine = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 14) };
        statusLine.Children.Add(Ui.Margin(Ui.Dot(p.Color, 8), 0, 0, 7, 0));
        statusLine.Children.Add(Ui.Text(r.Size.Length > 0 ? p.FullName + " · " + r.Size : p.FullName, 13, Theme.K.Text2));
        if (Ui.StatusTag(r.HealthStatus, r.SwarmText) is { } tag)
        {
            statusLine.Children.Add(Ui.Text("  ·  ", 13, Theme.K.Text2));
            statusLine.Children.Add(tag);
        }
        // ED2K 没法检测；磁力的检测是查做种人数
        if (r.Provider != "ed2k")
        {
            statusLine.Children.Add(Ui.Text("  ·  ", 13, Theme.K.Text2));
            checkButton = Ui.Link("检测", () => _ = Check(), 13);
            checkButton.ToolTip = r.Provider == "magnet" ? "向公共 Tracker 查询做种人数" : "检测分享是否仍然有效";
            statusLine.Children.Add(checkButton);
            checkSpinner = Ui.Spinner(12);
            checkSpinner.Margin = new Thickness(6, 0, 0, 0);
            statusLine.Children.Add(checkSpinner);
        }
        body.Children.Add(statusLine);

        // 3. 链接卡片
        var card = new StackPanel();
        var urlTitle = r.IsDownload ? "下载地址" : "分享地址";
        card.Children.Add(Ui.Text(urlTitle, 12, Theme.K.Text2));
        var url = Ui.ReadOnlyText(r.Url, wrap: true, mono: true, size: 12.5);
        url.Margin = new Thickness(0, 4, 0, 0);
        Ui.AutomationName(url, urlTitle);
        card.Children.Add(url);
        if (r.Password.Length > 0)
        {
            var pw = new Grid { Margin = new Thickness(0, 10, 0, 0) };
            pw.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
            pw.ColumnDefinitions.Add(Ui.Col(-1));
            pw.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
            pw.Children.Add(Ui.At(Ui.Text("提取码", 12, Theme.K.Text2), 0, 0));
            var pwText = Ui.ReadOnlyText(r.Password, wrap: false, mono: true, size: 13);
            pwText.Margin = new Thickness(10, 0, 0, 0);
            pwText.VerticalAlignment = VerticalAlignment.Center;
            pw.Children.Add(Ui.At(pwText, 0, 1));
            pw.Children.Add(Ui.At(Ui.IconButton(Icons.Copy, "复制提取码", () => owner.CopyText(r.Password), 28), 0, 2));
            card.Children.Add(pw);
        }
        var btns = new Grid { Margin = new Thickness(0, 14, 0, 0) };
        btns.ColumnDefinitions.Add(Ui.Col(-1));
        btns.ColumnDefinitions.Add(Ui.Col(10));
        btns.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        var copy = Ui.Button("复制链接", () => owner.CopyLink(r), Icons.Copy, primary: true, tip: "复制" + urlTitle);
        copy.Height = 34;
        btns.Children.Add(Ui.At(copy, 0, 0));
        // 下载类交给系统里注册了 magnet: / ed2k: 的下载工具
        var open = r.IsDownload
            ? Ui.Button("用下载工具打开", () => Ui.OpenUrl(r.Url), Icons.Download, tip: "交给系统默认的下载工具（迅雷、qBittorrent 等）")
            : Ui.Button("打开", () => Ui.OpenUrl(r.Url), Icons.OpenInBrowser, tip: "在浏览器打开");
        open.Height = 34;
        btns.Children.Add(Ui.At(open, 0, 2));
        card.Children.Add(btns);
        body.Children.Add(Ui.Card(card));

        // 4. 二维码（160×160，白底黑码）
        qr = new QrView { Width = 160, Height = 160, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 16, 0, 0), ToolTip = "手机扫码打开" };
        Ui.AutomationName(qr, "二维码");
        body.Children.Add(qr);

        // 5. 我的网盘（加载 drives.list 后决定是否出现）
        driveSection = new StackPanel { Visibility = Visibility.Collapsed, Margin = new Thickness(0, 16, 0, 0) };
        body.Children.Add(driveSection);

        // 6. 原文（默认折叠 6 行，可展开）
        if (r.Note.Trim().Length > 0)
        {
            var head = new Grid { Margin = new Thickness(0, 20, 0, 6) };
            head.ColumnDefinitions.Add(Ui.Col(-1));
            head.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
            head.Children.Add(Ui.At(Ui.Text("原文", 12, Theme.K.Text2), 0, 0));
            var note = Ui.ReadOnlyText(r.Note.Trim(), wrap: true, size: 12.5);
            var lineH = 12.5 * 1.45;
            var lines = r.Note.Trim().Split('\n').Length;
            var toggle = Ui.Link(noteExpanded ? "收起" : "展开", () => { }, 12);
            void ApplyNote()
            {
                note.MaxHeight = noteExpanded ? double.PositiveInfinity : lineH * 6 + 2;
                ((TextBlock)toggle.Content).Text = noteExpanded ? "收起" : "展开";
            }
            toggle.Click += (_, _) =>
            {
                noteExpanded = !noteExpanded;
                ApplyNote();
            };
            ApplyNote();
            // 估计放得下就不显示「展开」（长行换行的情况在布局后再判断）
            note.Loaded += (_, _) =>
            {
                var full = note.ExtentHeight;
                toggle.Visibility = full > lineH * 6 + 4 || lines > 6 ? Visibility.Visible : Visibility.Collapsed;
            };
            TextBlock.SetLineHeight(note, lineH);
            head.Children.Add(Ui.At(toggle, 0, 1));
            body.Children.Add(head);
            body.Children.Add(note);
        }

        // 7. 来源
        var src = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 20, 0, 0) };
        src.Children.Add(Ui.Text("来源  ", 12, Theme.K.Text2));
        if (r.SourceUrl.Length > 0)
        {
            var link = Ui.Link(r.SourceLabel, () => Ui.OpenUrl(r.SourceUrl), 13);
            link.ToolTip = r.SourceUrl;
            src.Children.Add(link);
        }
        else
        {
            src.Children.Add(Ui.Text(r.SourceLabel, 13));
        }
        var date = Fmt.DateTimeShort(r.UpdatedAt);
        if (date.Length > 0) src.Children.Add(Ui.Text("  ·  " + date, 12, Theme.K.Text2));
        body.Children.Add(src);
    }

    private async Task LoadAsync(Res r, int v, bool autoCheck)
    {
        // 二维码
        if (r.Url.Length > 0)
        {
            try
            {
                var code = await Core.CallObj("qr.encode", Json.O("text", r.Url));
                if (v != version) return;
                var rows = code.Arr("rows").Select(x => x as string ?? "").ToArray();
                qr?.SetCode((int)code.Long("size"), rows);
            }
            catch (CoreException)
            {
                if (v != version) return;
                if (qr != null) qr.Visibility = Visibility.Collapsed;
            }
        }
        else if (qr != null)
        {
            qr.Visibility = Visibility.Collapsed;
        }

        // 打开详情时自动检测一次（check_on_open 且未检测）
        if (autoCheck && r.HealthStatus == "UNKNOWN" && r.Provider != "ed2k")
        {
            // 用方向键快速翻过的行不检测：停留片刻仍是当前资源才检测
            await Task.Delay(600);
            if (v != version) return;
            try
            {
                var s = await Core.CallObj("settings.get");
                if (v != version) return;
                if (s.Bool("check_on_open", true)) _ = Check();
            }
            catch (CoreException) { }
        }

        await LoadDrive(r, v);
    }

    private async Task Check()
    {
        var r = Current;
        if (r == null || checking || r.Provider == "ed2k") return;
        SetChecking(true);
        // 成功时 CheckResource 会调用 Refresh 重建面板（重建时保持转圈），结束后停在新面板上
        await owner.CheckResource(r);
        if (ReferenceEquals(Current, r)) SetChecking(false);
    }

    private void SetChecking(bool on)
    {
        checking = on;
        if (checkSpinner != null) Ui.Spin(checkSpinner, on);
        if (checkButton != null) checkButton.IsEnabled = !on;
    }

    // ---------------- 我的网盘 ----------------

    private async Task LoadDrive(Res r, int v)
    {
        JObj? drive = null;
        try
        {
            var drives = await Core.CallArr("drives.list");
            if (v != version) return;
            drive = drives.Objs().FirstOrDefault(d => d.Str("provider") == r.Provider && d.Bool("active"));
        }
        catch (CoreException)
        {
            return;
        }
        if (drive == null || driveSection == null)
        {
            if (driveSection != null) driveSection.Visibility = Visibility.Collapsed;
            return;
        }
        driveName = drive.Str("name", Core.Provider(r.Provider).FullName);
        driveSection.Visibility = Visibility.Visible;
        // 同一资源已有记录时直接显示该记录
        if (delivery == null)
        {
            try
            {
                var list = await Core.CallArr("delivery.list", Json.O("limit", 200));
                if (v != version) return;
                delivery = list.Objs().Select(Delivery.From).FirstOrDefault(d => d != null && d.ResourceId == r.Id && !d.Id.StartsWith("direct-", StringComparison.Ordinal));
            }
            catch (CoreException) { }
        }
        RenderDrive();
        if (delivery?.Status == "RUNNING") StartPolling();
    }

    private void RenderDrive()
    {
        var sec = driveSection;
        var r = Current;
        if (sec == null || r == null) return;
        if (driveSpinner != null) Ui.Spin(driveSpinner, false);
        driveSpinner = null;
        sec.Children.Clear();
        sec.Children.Add(Ui.Margin(Ui.Text("我的网盘", 12, Theme.K.Text2), 0, 0, 0, 6));
        var inner = new StackPanel();
        var d = delivery;
        if (d == null)
        {
            var b = Ui.Button("转存到我的" + driveName + "并分享", () => _ = StartTransfer(), Icons.Upload, primary: true);
            b.Height = 34;
            inner.Children.Add(b);
        }
        else
        {
            switch (d.Status)
            {
                case "RUNNING":
                {
                    var line = new StackPanel { Orientation = Orientation.Horizontal };
                    var sp = Ui.Spinner(13);
                    sp.Margin = new Thickness(0, 0, 8, 0);
                    line.Children.Add(sp);
                    Ui.Spin(sp, true);
                    driveSpinner = sp;
                    line.Children.Add(Ui.Text("正在转存到我的" + driveName + "…", 13));
                    inner.Children.Add(line);
                    inner.Children.Add(new ProgressBar { IsIndeterminate = true, Margin = new Thickness(0, 10, 0, 0) });
                    break;
                }
                case "READY":
                {
                    inner.Children.Add(Ui.Text("新的分享地址", 12, Theme.K.Text2));
                    var url = Ui.ReadOnlyText(d.Url, wrap: true, mono: true, size: 12.5);
                    url.Margin = new Thickness(0, 4, 0, 0);
                    inner.Children.Add(url);
                    if (d.Password.Length > 0)
                    {
                        var pw = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 8, 0, 0) };
                        pw.Children.Add(Ui.Text("提取码  ", 12, Theme.K.Text2));
                        var pwt = Ui.ReadOnlyText(d.Password, wrap: false, mono: true, size: 13);
                        pwt.VerticalAlignment = VerticalAlignment.Center;
                        pw.Children.Add(pwt);
                        inner.Children.Add(pw);
                    }
                    var btns = new Grid { Margin = new Thickness(0, 12, 0, 0) };
                    btns.ColumnDefinitions.Add(Ui.Col(-1));
                    btns.ColumnDefinitions.Add(Ui.Col(10));
                    btns.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
                    var dUrl = d.Url;
                    var dPw = d.Password;
                    btns.Children.Add(Ui.At(Ui.Button("复制", () => owner.CopyText(Fmt.LinkText(dUrl, dPw)), Icons.Copy, primary: true), 0, 0));
                    btns.Children.Add(Ui.At(Ui.Button("打开", () => Ui.OpenUrl(dUrl), Icons.OpenInBrowser), 0, 2));
                    inner.Children.Add(btns);
                    break;
                }
                default:
                {
                    // FAILED / PENDING：显示 message
                    var failed = d.Status == "FAILED";
                    var msg = Ui.Text(d.Message.Length > 0 ? d.Message : failed ? "转存失败" : "结果不确定，请到自己的网盘里确认", 13, failed ? Theme.K.Danger : Theme.K.Text2);
                    msg.TextWrapping = TextWrapping.Wrap;
                    inner.Children.Add(msg);
                    if (failed)
                    {
                        var retry = Ui.Button("重新转存", () => _ = StartTransfer(), Icons.Refresh);
                        retry.Margin = new Thickness(0, 10, 0, 0);
                        retry.HorizontalAlignment = HorizontalAlignment.Left;
                        inner.Children.Add(retry);
                    }
                    break;
                }
            }
        }
        sec.Children.Add(Ui.Card(inner));
    }

    private async Task StartTransfer()
    {
        var r = Current;
        if (r == null) return;
        delivery = new Delivery { Id = "", ResourceId = r.Id, Status = "RUNNING" };
        RenderDrive();
        // 等待期间面板可能因为别的原因重建（同一资源），所以按资源判断而不是按 version
        try
        {
            var d = Delivery.From(await Core.CallObj("link.get", Json.O("id", r.Id)));
            if (!ReferenceEquals(Current, r)) return;
            delivery = d;
        }
        catch (CoreException e)
        {
            if (!ReferenceEquals(Current, r)) return;
            delivery = new Delivery { ResourceId = r.Id, Status = "FAILED", Message = e.Message };
        }
        RenderDrive();
        if (delivery?.Status == "RUNNING") StartPolling();
    }

    /// <summary>delivery.update 事件（界面线程）</summary>
    public void OnDelivery(Delivery d)
    {
        if (Current == null || d.ResourceId != Current.Id) return;
        if (delivery != null && delivery.Id.Length > 0 && delivery.Id != d.Id) return;
        delivery = d;
        if (d.Status != "RUNNING") StopPolling();
        RenderDrive();
    }

    /// <summary>RUNNING 时每 3 秒 delivery.get 兜底（事件丢了也能结束）</summary>
    private void StartPolling()
    {
        StopPolling();
        var v = version;
        var t = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3) };
        t.Tick += async (_, _) =>
        {
            var id = delivery?.Id;
            if (v != version || string.IsNullOrEmpty(id) || delivery?.Status != "RUNNING")
            {
                t.Stop();
                return;
            }
            try
            {
                var d = Delivery.From(await Core.CallObj("delivery.get", Json.O("id", id)));
                if (v != version || d == null || delivery?.Id != d.Id) return;
                if (d.Status != delivery.Status || d.Url != delivery.Url)
                {
                    delivery = d;
                    RenderDrive();
                }
                if (d.Status != "RUNNING") t.Stop();
            }
            catch (CoreException) { }
        };
        pollTimer = t;
        t.Start();
    }

    private void StopPolling()
    {
        pollTimer?.Stop();
        pollTimer = null;
    }
}
