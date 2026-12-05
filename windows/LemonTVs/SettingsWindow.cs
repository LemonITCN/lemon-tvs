using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

namespace LemonTVs;

/// <summary>
/// 设置窗口（docs/design.md「设置窗口」）：680×540，左侧标签 7 页。改动即时保存（文本框失焦或回车时保存），出错就地显示红字。
/// </summary>
internal sealed class SettingsWindow : Window
{
    public static SettingsWindow? Current { get; private set; }

    private static readonly (string Title, string Glyph)[] Pages =
    {
        ("通用", Icons.Settings), ("网络", Icons.Globe), ("频道", Icons.List), ("我的网盘", Icons.Cloud), ("MCP", Icons.Code), ("更新", Icons.Update), ("关于", Icons.Info),
    };

    /// <summary>「更新」页的序号（主窗口的更新提示直接打开它）</summary>
    public const int UpdatePage = 5;

    private static int lastPage;
    private readonly ListBox nav = new();
    private readonly ContentControl host = new();
    private readonly Action? onClosed;
    private int page = -1;
    private int buildSeq;

    // MCP 页的状态刷新
    private Action<JObj>? mcpRefresh;

    // 更新页的状态刷新
    private Action<JObj>? updateRefresh;

    // 我的网盘页：每块的提示（重建后保留）
    private readonly Dictionary<string, (string Text, bool Error)> driveMessages = new(StringComparer.Ordinal);

    public static void Open(Window owner, int page, Action? onClosed)
    {
        if (Current != null)
        {
            if (page >= 0) Current.SelectPage(page);
            if (Current.WindowState == WindowState.Minimized) Current.WindowState = WindowState.Normal;
            Current.Activate();
            return;
        }
        var w = new SettingsWindow(onClosed) { Owner = owner };
        Current = w;
        w.SelectPage(page >= 0 ? page : lastPage);
        w.Show();
    }

    private SettingsWindow(Action? onClosed)
    {
        this.onClosed = onClosed;
        Title = "设置";
        Width = 680;
        Height = 540;
        MinWidth = 600;
        MinHeight = 440;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        ShowInTaskbar = false;
        UseLayoutRounding = true;
        FontFamily = Theme.UiFont;
        FontSize = Theme.FontSize;
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
        SetResourceReference(BackgroundProperty, Theme.K.Window);
        SetResourceReference(ForegroundProperty, Theme.K.Text);
        var icon = Theme.AppIcon;
        if (icon != null) Icon = icon;

        var root = new Grid();
        root.ColumnDefinitions.Add(Ui.Col(168));
        root.ColumnDefinitions.Add(Ui.Col(-1));

        var side = new Border { BorderThickness = new Thickness(0, 0, 1, 0), Padding = new Thickness(0, 12, 0, 12) };
        side.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        nav.ItemContainerStyle = TryFindResource(Styles.NavItem) as Style;
        foreach (var (title, glyph) in Pages)
        {
            var sp = new StackPanel { Orientation = Orientation.Horizontal };
            sp.Children.Add(Ui.Margin(Ui.Icon(glyph, 14, Theme.K.Text2), 0, 0, 10, 0));
            sp.Children.Add(Ui.Text(title, 13));
            Ui.AutomationName(sp, title);
            nav.Items.Add(new ListBoxItem { Content = sp });
        }
        nav.SelectionChanged += (_, _) =>
        {
            if (nav.SelectedIndex >= 0 && nav.SelectedIndex != page) ShowPage(nav.SelectedIndex);
        };
        side.Child = nav;
        root.Children.Add(Ui.At(side, 0, 0));
        root.Children.Add(Ui.At(host, 0, 1));
        Content = root;

        SourceInitialized += (_, _) => Theme.ApplyWindowFrame(this);
        Theme.Changed += OnThemeChanged;
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Escape)
            {
                Close();
                e.Handled = true;
            }
        };
        Closed += (_, _) =>
        {
            Theme.Changed -= OnThemeChanged;
            Current = null;
            Owner?.Activate();
            onClosed?.Invoke();
        };
    }

    private void OnThemeChanged() => Theme.ApplyWindowFrame(this);

    private void SelectPage(int p)
    {
        p = Math.Max(0, Math.Min(Pages.Length - 1, p));
        if (nav.SelectedIndex != p) nav.SelectedIndex = p;
        else if (page != p) ShowPage(p);
    }

    private void ShowPage(int p)
    {
        page = p;
        lastPage = p;
        mcpRefresh = null;
        updateRefresh = null;
        buildSeq++;
        host.Content = p switch
        {
            0 => GeneralPage(),
            1 => NetworkPage(),
            2 => ChannelsPage(),
            3 => DrivesPage(),
            4 => McpPage(),
            5 => UpdatesPage(),
            _ => AboutPage(),
        };
    }

    /// <summary>update.status 事件</summary>
    public void OnUpdateStatus(JObj? status)
    {
        if (status != null) updateRefresh?.Invoke(status);
    }

    /// <summary>mcp.status 事件</summary>
    public void OnMcpStatus(JObj? status)
    {
        if (status != null) mcpRefresh?.Invoke(status);
    }

    // ============================ 小工具 ============================

    private static ScrollViewer Scroll(StackPanel content)
    {
        content.Margin = new Thickness(28, 22, 28, 28);
        return new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = content };
    }

    private static TextBlock Heading(string text, double top = 0)
    {
        var t = Ui.Text(text, 15, Theme.K.Text, FontWeights.SemiBold);
        t.Margin = new Thickness(0, top, 0, 10);
        return t;
    }

    private static TextBlock Label(string text, double top = 0)
    {
        var t = Ui.Text(text, 12.5, Theme.K.Text2);
        t.Margin = new Thickness(0, top, 0, 5);
        t.TextWrapping = TextWrapping.Wrap;
        return t;
    }

    /// <summary>就地提示（红字为错误）</summary>
    private sealed class Note : TextBlock
    {
        public Note()
        {
            FontSize = 12.5;
            TextWrapping = TextWrapping.Wrap;
            Margin = new Thickness(0, 6, 0, 0);
            Visibility = Visibility.Collapsed;
        }

        public void Error(string msg) => Set(msg, true);
        public void Ok(string msg) => Set(msg, false);

        public void Set(string msg, bool error)
        {
            Text = msg;
            SetResourceReference(ForegroundProperty, error ? Theme.K.Danger : Theme.K.Accent);
            Visibility = msg.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }

        public void Hide() => Set("", false);
    }

    /// <summary>文本框失焦或回车时提交（内容没变不提交）</summary>
    private static void OnCommit(TextBox box, Func<string, Task> commit)
    {
        var last = box.Text;
        async void Fire()
        {
            if (box.Text == last) return;
            last = box.Text;
            try
            {
                await commit(box.Text);
            }
            catch (Exception e)
            {
                App.ReportError(e);
            }
        }
        box.KeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter)
            {
                Fire();
                e.Handled = true;
            }
        };
        box.LostKeyboardFocus += (_, _) => Fire();
    }

    /// <summary>复制并在按钮上短暂显示「已复制」</summary>
    private static void CopyWithFeedback(Button b, string text)
    {
        var old = b.Content;
        if (!Ui.Copy(text))
        {
            b.Content = "复制失败";
        }
        else
        {
            b.Content = "已复制";
        }
        b.IsHitTestVisible = false;
        Ui.After(TimeSpan.FromSeconds(1.5), () =>
        {
            b.Content = old;
            b.IsHitTestVisible = true;
        });
    }

    private bool Confirm(string message) =>
        MessageBox.Show(this, message, "柠檬影视库", MessageBoxButton.OKCancel, MessageBoxImage.Warning, MessageBoxResult.Cancel) == MessageBoxResult.OK;

    private bool Stale(int seq) => seq != buildSeq || !IsLoaded && !IsVisible;

    // ============================ 1. 通用 ============================

    private UIElement GeneralPage()
    {
        var seq = buildSeq;
        var sp = new StackPanel();
        sp.Children.Add(Heading("通用"));

        sp.Children.Add(Label("每次搜索最多显示"));
        var limit = new TextBox { Width = 100, HorizontalAlignment = HorizontalAlignment.Left };
        Ui.AutomationName(limit, "每次搜索最多显示");
        var limitRow = Ui.HStack(limit, Ui.Margin(Ui.Text("条（20～2000）", 13, Theme.K.Text2), 8, 0, 0, 0));
        sp.Children.Add(limitRow);
        var limitNote = new Note();
        sp.Children.Add(limitNote);

        var check = Ui.Styled(new CheckBox { Content = "打开资源时自动检测有效性", Margin = new Thickness(0, 18, 0, 0) }, Styles.Switch);
        sp.Children.Add(check);
        var checkNote = new Note();
        sp.Children.Add(checkNote);

        sp.Children.Add(Heading("搜索历史", 26));
        var histNote = new Note();
        sp.Children.Add(Ui.HStack(Ui.Button("清除", () => _ = ClearHistory(), Icons.Delete)));
        sp.Children.Add(histNote);

        sp.Children.Add(Heading("本地索引", 26));
        var stats = Ui.Text("共 … 条", 13);
        var indexNote = new Note();
        var clearIndex = Ui.Button("清空索引", () => _ = ClearIndex(), Icons.Delete);
        clearIndex.Margin = new Thickness(14, 0, 0, 0);
        sp.Children.Add(Ui.HStack(stats, clearIndex));
        sp.Children.Add(indexNote);

        var loading = true;
        _ = Load();
        OnCommit(limit, async text =>
        {
            if (!int.TryParse(text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n) || n < 20 || n > 2000)
            {
                limitNote.Error("请输入 20～2000 之间的整数");
                return;
            }
            try
            {
                var s = await Core.CallObj("settings.set", Json.O("result_limit", n));
                limit.Text = s.Long("result_limit", n).ToString(CultureInfo.InvariantCulture);
                limitNote.Hide();
            }
            catch (CoreException e)
            {
                limitNote.Error(e.Message);
            }
        });
        check.Click += async (_, _) =>
        {
            if (loading) return;
            try
            {
                var s = await Core.CallObj("settings.set", Json.O("check_on_open", check.IsChecked == true));
                check.IsChecked = s.Bool("check_on_open", check.IsChecked == true);
                checkNote.Hide();
            }
            catch (CoreException e)
            {
                checkNote.Error(e.Message);
            }
        };
        return Scroll(sp);

        async Task Load()
        {
            try
            {
                var s = await Core.CallObj("settings.get");
                if (Stale(seq)) return;
                limit.Text = s.Long("result_limit", 300).ToString(CultureInfo.InvariantCulture);
                check.IsChecked = s.Bool("check_on_open", true);
                loading = false;
            }
            catch (CoreException e)
            {
                limitNote.Error(e.Message);
            }
            await LoadStats();
        }

        async Task LoadStats()
        {
            try
            {
                var st = await Core.CallObj("index.stats");
                if (Stale(seq)) return;
                stats.Text = "共 " + Fmt.Count(st.Long("total")) + " 条";
                var parts = st.Arr("by_provider").Objs().Select(x => Core.Provider(x.Str("provider")).Name + " " + Fmt.Count(x.Long("count"))).ToList();
                stats.ToolTip = parts.Count > 0 ? string.Join("\n", parts) : null;
            }
            catch (CoreException e)
            {
                indexNote.Error(e.Message);
            }
        }

        async Task ClearHistory()
        {
            try
            {
                await Core.Call("history.clear");
                histNote.Ok("已清除搜索历史");
            }
            catch (CoreException e)
            {
                histNote.Error(e.Message);
            }
        }

        async Task ClearIndex()
        {
            if (!Confirm("清空本地索引？\n\n已收录的资源会全部删除，之后搜索只能从频道重新获取。")) return;
            try
            {
                var r = await Core.CallObj("index.clear");
                indexNote.Ok("已删除 " + Fmt.Count(r.Long("removed")) + " 条");
                await LoadStats();
            }
            catch (CoreException e)
            {
                indexNote.Error(e.Message);
            }
        }
    }

    // ============================ 2. 网络 ============================

    private UIElement NetworkPage()
    {
        var seq = buildSeq;
        var sp = new StackPanel();
        sp.Children.Add(Heading("代理"));
        var rSystem = new RadioButton { Content = "跟随系统", GroupName = "proxy", Margin = new Thickness(0, 0, 0, 10) };
        var rNone = new RadioButton { Content = "不使用代理", GroupName = "proxy", Margin = new Thickness(0, 0, 0, 10) };
        var rCustom = new RadioButton { Content = "自定义", GroupName = "proxy", Margin = new Thickness(0, 0, 0, 8) };
        sp.Children.Add(rSystem);
        sp.Children.Add(rNone);
        sp.Children.Add(rCustom);
        var url = new TextBox { MaxWidth = 380, HorizontalAlignment = HorizontalAlignment.Stretch };
        Ui.AutomationName(url, "代理地址");
        var urlHost = Ui.WithHint(url, "例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080");
        urlHost.Margin = new Thickness(24, 0, 0, 0);
        urlHost.MaxWidth = 404;
        urlHost.HorizontalAlignment = HorizontalAlignment.Left;
        urlHost.Width = 404;
        sp.Children.Add(urlHost);
        var note = new Note();
        sp.Children.Add(note);

        var sys = Ui.Text("系统代理：…", 13, Theme.K.Text2);
        sys.Margin = new Thickness(0, 18, 0, 4);
        sys.TextWrapping = TextWrapping.Wrap;
        var eff = Ui.Text("当前生效：…", 13, Theme.K.Text2);
        eff.TextWrapping = TextWrapping.Wrap;
        sp.Children.Add(sys);
        sp.Children.Add(eff);

        sp.Children.Add(Heading("连接测试", 26));
        var spinner = Ui.Spinner(13);
        spinner.Margin = new Thickness(10, 0, 0, 0);
        var testNote = new Note();
        Button? testBtn = null;
        testBtn = Ui.Button("测试连接", () => _ = Test(), Icons.Network, tip: "用第一个启用的频道测试能否连上 Telegram");
        sp.Children.Add(Ui.HStack(testBtn, spinner));
        sp.Children.Add(testNote);

        var loading = true;
        _ = Load();

        void Mode(string m)
        {
            urlHost.Visibility = m == "custom" ? Visibility.Visible : Visibility.Collapsed;
            if (!loading) _ = Save(Json.O("proxy_mode", m));
        }
        rSystem.Checked += (_, _) => Mode("system");
        rNone.Checked += (_, _) => Mode("none");
        rCustom.Checked += (_, _) => Mode("custom");
        OnCommit(url, text => Save(Json.O("proxy_url", text.Trim())));
        return Scroll(sp);

        void Apply(JObj s)
        {
            loading = true;
            var m = s.Str("proxy_mode", "system");
            (m == "none" ? rNone : m == "custom" ? rCustom : rSystem).IsChecked = true;
            urlHost.Visibility = m == "custom" ? Visibility.Visible : Visibility.Collapsed;
            if (!url.IsKeyboardFocused) url.Text = s.Str("proxy_url");
            var sysProxy = s.StrOrNull("system_proxy");
            var effProxy = s.StrOrNull("effective_proxy");
            sys.Text = "系统代理：" + (string.IsNullOrEmpty(sysProxy) ? "无" : sysProxy);
            eff.Text = "当前生效：" + (string.IsNullOrEmpty(effProxy) ? "直连" : effProxy);
            loading = false;
        }

        async Task Load()
        {
            try
            {
                var s = await Core.CallObj("settings.get");
                if (Stale(seq)) return;
                Apply(s);
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
                loading = false;
            }
        }

        async Task Save(JObj args)
        {
            try
            {
                var s = await Core.CallObj("settings.set", args);
                if (Stale(seq)) return;
                note.Hide();
                Apply(s);
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
            }
        }

        async Task Test()
        {
            testBtn!.IsEnabled = false;
            Ui.Spin(spinner, true);
            testNote.Hide();
            try
            {
                var chans = await Core.CallArr("channels.list");
                var first = chans.Objs().FirstOrDefault(c => c.Bool("enabled"));
                if (first == null)
                {
                    testNote.Error("没有启用的频道，请先在「频道」里启用至少一个");
                    return;
                }
                var id = first.Str("id");
                var r = await Core.CallObj("channels.test", Json.O("id", id));
                if (Stale(seq)) return;
                if (r.Bool("ok")) testNote.Ok("连接正常：@" + id + " 返回 " + r.Long("resources") + " 条资源");
                else testNote.Error("@" + id + "：" + r.Str("error", "连接失败"));
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) testNote.Error(e.Message);
            }
            finally
            {
                Ui.Spin(spinner, false);
                testBtn.IsEnabled = true;
            }
        }
    }

    // ============================ 3. 频道 ============================

    private UIElement ChannelsPage()
    {
        var seq = buildSeq;
        var grid = new Grid { Margin = new Thickness(28, 22, 28, 22) };
        grid.RowDefinitions.Add(Ui.Row(Ui.Auto)); // 标题
        grid.RowDefinitions.Add(Ui.Row(Ui.Auto)); // 表头
        grid.RowDefinitions.Add(Ui.Row(-1)); // 列表
        grid.RowDefinitions.Add(Ui.Row(Ui.Auto)); // 操作
        grid.RowDefinitions.Add(Ui.Row(Ui.Auto)); // 提示
        grid.Children.Add(Ui.At(Heading("频道"), 0));

        static Grid Columns()
        {
            var g = new Grid();
            g.ColumnDefinitions.Add(Ui.Col(52));
            g.ColumnDefinitions.Add(Ui.Col(-1));
            g.ColumnDefinitions.Add(Ui.Col(76));
            g.ColumnDefinitions.Add(Ui.Col(150));
            return g;
        }

        var header = Columns();
        header.Margin = new Thickness(0, 0, 12, 0);
        header.Children.Add(Ui.At(Ui.Margin(Ui.Text("启用", 12, Theme.K.Text2), 10, 0, 0, 6), 0, 0));
        header.Children.Add(Ui.At(Ui.Margin(Ui.Text("频道", 12, Theme.K.Text2), 0, 0, 0, 6), 0, 1));
        header.Children.Add(Ui.At(Ui.Margin(Ui.Text("已索引", 12, Theme.K.Text2), 0, 0, 0, 6), 0, 2));
        header.Children.Add(Ui.At(Ui.Margin(Ui.Text("上次结果", 12, Theme.K.Text2), 0, 0, 0, 6), 0, 3));
        grid.Children.Add(Ui.At(header, 1));

        var list = new ListBox();
        VirtualizingPanel.SetIsVirtualizing(list, true);
        Ui.AutomationName(list, "频道列表");
        var frame = new Border { BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(12), Padding = new Thickness(0, 4, 0, 4), Child = list };
        frame.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        frame.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        grid.Children.Add(Ui.At(frame, 2));

        var input = new TextBox { Width = 210 };
        Ui.AutomationName(input, "频道名或 t.me 链接");
        var inputHost = Ui.WithHint(input, "频道名或 t.me 链接");
        var note = new Note();
        var spinner = Ui.Spinner(13);
        spinner.Margin = new Thickness(8, 0, 0, 0);
        Button test = null!;
        var add = Ui.Button("添加", () => _ = Add(), Icons.Add);
        var del = Ui.Button("删除", () => _ = Remove(), Icons.Delete);
        test = Ui.Button("测试", () => _ = Test(), Icons.Network);
        var reset = Ui.Button("恢复默认", () => _ = Reset(), Icons.Refresh);
        del.IsEnabled = test.IsEnabled = false;
        var actions = new Grid { Margin = new Thickness(0, 12, 0, 0) };
        actions.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        actions.ColumnDefinitions.Add(Ui.Col(-1));
        actions.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        actions.Children.Add(Ui.At(Ui.HStack(inputHost, Ui.Margin(add, 8, 0, 0, 0)), 0, 0));
        actions.Children.Add(Ui.At(Ui.HStack(Ui.Margin(del, 0, 0, 8, 0), test, spinner, Ui.Margin(reset, 12, 0, 0, 0)), 0, 2));
        grid.Children.Add(Ui.At(actions, 3));
        grid.Children.Add(Ui.At(note, 4));

        input.KeyDown += (_, e) =>
        {
            if (e.Key == Key.Enter)
            {
                _ = Add();
                e.Handled = true;
            }
        };
        list.SelectionChanged += (_, _) => del.IsEnabled = test.IsEnabled = list.SelectedItem is ListBoxItem;

        _ = Load();
        return grid;

        string? SelectedId() => (list.SelectedItem as ListBoxItem)?.Tag as string;

        void Render(JArr chans, string? select = null)
        {
            var keep = select ?? SelectedId();
            list.Items.Clear();
            foreach (var c in chans.Objs())
            {
                var id = c.Str("id");
                var row = Columns();
                row.Height = 40;
                var en = new CheckBox { IsChecked = c.Bool("enabled"), VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(12, 0, 0, 0), ToolTip = "启用" };
                Ui.AutomationName(en, "启用 @" + id);
                en.Click += async (_, _) =>
                {
                    try
                    {
                        Render(await Core.CallArr("channels.set_enabled", Json.O("id", id, "enabled", en.IsChecked == true)), id);
                        note.Hide();
                    }
                    catch (CoreException e)
                    {
                        note.Error(e.Message);
                        en.IsChecked = !(en.IsChecked == true);
                    }
                };
                row.Children.Add(Ui.At(en, 0, 0));
                var name = c.Str("name", id);
                var nameText = Ui.Text("@" + id + (name.Length > 0 && name != id ? "  " + name : ""), 13);
                nameText.TextTrimming = TextTrimming.CharacterEllipsis;
                row.Children.Add(Ui.At(nameText, 0, 1));
                row.Children.Add(Ui.At(Ui.Text(Fmt.Count(c.Long("resource_count")), 13, Theme.K.Text2), 0, 2));
                var err = c.StrOrNull("last_error");
                TextBlock last;
                if (!string.IsNullOrEmpty(err))
                {
                    last = Ui.Text(err!, 12.5, Theme.K.Danger);
                    last.ToolTip = err;
                }
                else
                {
                    var t = Fmt.DateTimeShort(c.StrOrNull("last_synced"));
                    last = Ui.Text(t.Length > 0 ? t : "—", 12.5, Theme.K.Text2);
                }
                last.TextTrimming = TextTrimming.CharacterEllipsis;
                last.Margin = new Thickness(0, 0, 8, 0);
                row.Children.Add(Ui.At(last, 0, 3));
                var item = new ListBoxItem { Content = row, Tag = id };
                list.Items.Add(item);
                if (id == keep) list.SelectedItem = item;
            }
        }

        async Task Load()
        {
            try
            {
                var chans = await Core.CallArr("channels.list");
                if (Stale(seq)) return;
                Render(chans);
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }

        async Task Add()
        {
            var text = input.Text.Trim();
            if (text.Length == 0) return;
            try
            {
                var chans = await Core.CallArr("channels.add", Json.O("id", text));
                if (Stale(seq)) return;
                input.Text = "";
                // 选中新加的频道（内核会把链接规范成频道名；按列表里新增的那一个选中）
                var before = list.Items.OfType<ListBoxItem>().Select(i => i.Tag as string).ToList();
                var added = chans.Objs().Select(c => c.Str("id")).FirstOrDefault(id => !before.Contains(id));
                Render(chans, added);
                note.Ok(added != null ? "已添加 @" + added : "频道已在列表里");
                if (list.SelectedItem != null) list.ScrollIntoView(list.SelectedItem);
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }

        async Task Remove()
        {
            var id = SelectedId();
            if (id == null) return;
            try
            {
                Render(await Core.CallArr("channels.remove", Json.O("id", id)));
                note.Ok("已删除 @" + id);
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }

        async Task Test()
        {
            var id = SelectedId();
            if (id == null) return;
            test.IsEnabled = false;
            Ui.Spin(spinner, true);
            note.Hide();
            try
            {
                var r = await Core.CallObj("channels.test", Json.O("id", id));
                if (Stale(seq)) return;
                if (r.Bool("ok")) note.Ok("@" + id + " 连接正常，返回 " + r.Long("resources") + " 条资源");
                else note.Error("@" + id + "：" + r.Str("error", "连接失败"));
                // 测试会更新「上次结果」
                Render(await Core.CallArr("channels.list"));
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
            }
            finally
            {
                Ui.Spin(spinner, false);
                test.IsEnabled = list.SelectedItem != null;
            }
        }

        async Task Reset()
        {
            if (!Confirm("恢复默认频道？\n\n自己添加的频道会被移除。")) return;
            try
            {
                Render(await Core.CallArr("channels.reset"));
                note.Ok("已恢复默认频道");
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }
    }

    // ============================ 4. 我的网盘 ============================

    private UIElement DrivesPage()
    {
        var seq = buildSeq;
        var sp = new StackPanel();
        sp.Children.Add(Heading("我的网盘"));
        var intro = Ui.Text("配置并启用后，「获取链接」会先转存到自己的网盘再分享。", 13, Theme.K.Text2);
        intro.TextWrapping = TextWrapping.Wrap;
        intro.Margin = new Thickness(0, 0, 0, 14);
        sp.Children.Add(intro);
        var blocks = new StackPanel();
        sp.Children.Add(blocks);
        var pageNote = new Note();
        sp.Children.Add(pageNote);
        _ = Load();
        return Scroll(sp);

        async Task Load()
        {
            try
            {
                var drives = await Core.CallArr("drives.list");
                if (Stale(seq)) return;
                blocks.Children.Clear();
                foreach (var d in drives.Objs()) blocks.Children.Add(DriveBlock(d, () => _ = Load()));
            }
            catch (CoreException e)
            {
                pageNote.Error(e.Message);
            }
        }
    }

    private static string FieldLabel(string key) => key switch
    {
        "cookie" => "Cookie",
        "client_id" => "Client ID",
        "device_id" => "Device ID",
        "refresh_token" => "Refresh Token",
        _ => key,
    };

    private UIElement DriveBlock(JObj d, Action reload)
    {
        var provider = d.Str("provider");
        var sp = new StackPanel();

        var head = new Grid();
        head.ColumnDefinitions.Add(Ui.Col(-1));
        head.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        var title = Ui.HStack(Ui.Margin(Ui.Dot(Core.Provider(provider).Color, 9), 0, 0, 8, 0), Ui.Text(d.Str("name", provider), 14, Theme.K.Text, FontWeights.SemiBold));
        if (d.Bool("active")) title.Children.Add(Ui.Margin(Ui.Text("已生效", 12, Theme.K.Accent), 10, 0, 0, 0));
        else if (d.Bool("enabled") && !d.Bool("configured")) title.Children.Add(Ui.Margin(Ui.Text("未填写凭据", 12, Theme.K.Text2), 10, 0, 0, 0));
        head.Children.Add(Ui.At(title, 0, 0));
        var en = Ui.Styled(new CheckBox { IsChecked = d.Bool("enabled"), ToolTip = "启用" }, Styles.Switch);
        Ui.AutomationName(en, "启用" + d.Str("name"));
        head.Children.Add(Ui.At(en, 0, 1));
        sp.Children.Add(head);

        var fieldBoxes = new List<(string Key, PasswordBox Box)>();
        foreach (var f in d.Arr("fields").Objs())
        {
            var key = f.Str("key");
            if (key.Length == 0) continue;
            sp.Children.Add(Label(FieldLabel(key), 12));
            var box = new PasswordBox();
            Ui.AutomationName(box, FieldLabel(key));
            sp.Children.Add(Ui.WithHint(box, f.Bool("set") ? "已保存，留空不修改" : "粘贴 " + FieldLabel(key), out _));
            fieldBoxes.Add((key, box));
        }

        sp.Children.Add(Label("目标目录", 12));
        var folder = new TextBox { Text = d.Str("folder") };
        Ui.AutomationName(folder, "目标目录");
        sp.Children.Add(Ui.WithHint(folder, d.Str("folder_hint", "留空为根目录")));

        var note = new Note();
        var spinner = Ui.Spinner(13);
        spinner.Margin = new Thickness(10, 0, 0, 0);
        Button save = null!, test = null!;
        save = Ui.Button("保存", () => _ = Save(), Icons.Check, primary: true);
        test = Ui.Button("测试", () => _ = Test(), Icons.Network, tip: "用保存的凭据登录，显示账号名");
        test.Margin = new Thickness(8, 0, 0, 0);
        var btns = Ui.HStack(save, test, spinner);
        btns.Margin = new Thickness(0, 14, 0, 0);
        sp.Children.Add(btns);
        sp.Children.Add(note);
        if (driveMessages.TryGetValue(provider, out var msg)) note.Set(msg.Text, msg.Error);

        en.Click += async (_, _) =>
        {
            try
            {
                await Core.Call("drives.set", Json.O("provider", provider, "enabled", en.IsChecked == true));
                driveMessages[provider] = (en.IsChecked == true ? "已启用" : "已停用", false);
                reload();
            }
            catch (CoreException e)
            {
                en.IsChecked = !(en.IsChecked == true);
                note.Error(e.Message);
            }
        };

        var card = Ui.Card(sp, new Thickness(16, 14, 16, 16));
        card.Margin = new Thickness(0, 0, 0, 14);
        return card;

        async Task Save()
        {
            var args = Json.O("provider", provider, "folder", folder.Text.Trim());
            foreach (var (key, box) in fieldBoxes)
            {
                var v = box.Password.Trim();
                if (v.Length > 0) args[key] = v; // 留空不修改
            }
            save.IsEnabled = false;
            try
            {
                await Core.Call("drives.set", args);
                driveMessages[provider] = ("已保存", false);
                foreach (var (_, box) in fieldBoxes) box.Clear();
                reload();
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
                save.IsEnabled = true;
            }
        }

        async Task Test()
        {
            test.IsEnabled = false;
            Ui.Spin(spinner, true);
            note.Hide();
            try
            {
                var r = await Core.CallObj("drives.test", Json.O("provider", provider));
                var acct = r.Str("account");
                var text = "登录成功" + (acct.Length > 0 ? "：" + acct : "");
                driveMessages[provider] = (text, false);
                note.Ok(text);
            }
            catch (CoreException e)
            {
                driveMessages[provider] = (e.Message, true);
                note.Error(e.Message);
            }
            finally
            {
                Ui.Spin(spinner, false);
                test.IsEnabled = true;
            }
        }
    }

    // ============================ 5. MCP ============================

    private UIElement McpPage()
    {
        var seq = buildSeq;
        var sp = new StackPanel();
        JObj status = new();

        // ---- stdio ----
        sp.Children.Add(Heading("本机程序（stdio）"));
        var stdio = Ui.ReadOnlyText("", wrap: true, mono: true, size: 12.5);
        stdio.Margin = new Thickness(0, 0, 0, 10);
        Ui.AutomationName(stdio, "命令行程序路径");
        sp.Children.Add(stdio);
        Button? copyStdio = null;
        copyStdio = Ui.Button("复制配置", () =>
        {
            var cfg = Json.O("mcpServers", Json.O("lemon-tvs", Json.O("command", status.Str("stdio_command"), "args", new JArr { "mcp" })));
            CopyWithFeedback(copyStdio!, Json.Stringify(cfg));
        }, Icons.Copy, tip: "复制给 AI 客户端用的 MCP 配置");
        copyStdio.HorizontalAlignment = HorizontalAlignment.Left;
        sp.Children.Add(copyStdio);

        // ---- HTTP ----
        sp.Children.Add(Heading("HTTP 服务", 28));
        var on = Ui.Styled(new CheckBox { Content = "开启" }, Styles.Switch);
        sp.Children.Add(on);
        var note = new Note();
        sp.Children.Add(note);

        sp.Children.Add(Label("端口", 14));
        var port = new TextBox { Width = 100, HorizontalAlignment = HorizontalAlignment.Left };
        Ui.AutomationName(port, "端口");
        sp.Children.Add(port);

        sp.Children.Add(Label("地址", 14));
        var url = Ui.ReadOnlyText("", wrap: false, mono: true, size: 12.5);
        Ui.AutomationName(url, "地址");
        sp.Children.Add(url);

        sp.Children.Add(Label("令牌", 14));
        var tokenShown = false;
        var token = Ui.ReadOnlyText("", wrap: true, mono: true, size: 12.5);
        Ui.AutomationName(token, "令牌");
        sp.Children.Add(token);
        Button showBtn = null!, copyToken = null!, copyHttp = null!;
        showBtn = Ui.Button("显示", () =>
        {
            tokenShown = !tokenShown;
            Render();
        }, Icons.View);
        copyToken = Ui.Button("复制", () => CopyWithFeedback(copyToken, status.Str("token")), Icons.Copy);
        var resetBtn = Ui.Button("重置", () => _ = ResetToken(), Icons.Refresh, tip: "换一个新令牌（旧令牌立即失效）");
        var tokenBtns = Ui.HStack(showBtn, Ui.Margin(copyToken, 8, 0, 0, 0), Ui.Margin(resetBtn, 8, 0, 0, 0));
        tokenBtns.Margin = new Thickness(0, 8, 0, 0);
        sp.Children.Add(tokenBtns);

        copyHttp = Ui.Button("复制配置", () =>
        {
            var cfg = Json.O("mcpServers", Json.O("lemon-tvs", Json.O("type", "http", "url", status.Str("url"),
                "headers", Json.O("Authorization", "Bearer " + status.Str("token")))));
            CopyWithFeedback(copyHttp, Json.Stringify(cfg));
        }, Icons.Copy, tip: "复制给 AI 客户端用的 MCP 配置");
        copyHttp.HorizontalAlignment = HorizontalAlignment.Left;
        copyHttp.Margin = new Thickness(0, 18, 0, 0);
        sp.Children.Add(copyHttp);

        var busy = false;
        on.Click += (_, _) => _ = Toggle(on.IsChecked == true);
        OnCommit(port, async text =>
        {
            if (!int.TryParse(text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var p) || p < 1 || p > 65535)
            {
                note.Error("端口要是 1～65535 之间的整数");
                return;
            }
            note.Hide();
            // 运行中改端口：按新端口重新打开；没运行时下次打开用这个端口
            if (status.Bool("running")) await Start(p);
        });

        mcpRefresh = s =>
        {
            if (Stale(seq)) return;
            status = s;
            Render();
        };
        _ = Load();
        return Scroll(sp);

        void Render()
        {
            stdio.Text = status.Str("stdio_command");
            on.IsChecked = status.Bool("running");
            if (!port.IsKeyboardFocused) port.Text = status.Long("port", 17321).ToString(CultureInfo.InvariantCulture);
            url.Text = status.Str("url");
            var t = status.Str("token");
            token.Text = tokenShown || t.Length == 0 ? t : new string('•', Math.Min(32, t.Length));
            ((TextBlock)((StackPanel)showBtn.Content).Children[1]).Text = tokenShown ? "隐藏" : "显示";
            ((TextBlock)((StackPanel)showBtn.Content).Children[0]).Text = tokenShown ? Icons.Hide : Icons.View;
            copyToken.IsEnabled = t.Length > 0;
            copyHttp.IsEnabled = t.Length > 0;
        }

        async Task Load()
        {
            try
            {
                var s = await Core.CallObj("mcp.status");
                if (Stale(seq)) return;
                status = s;
                Render();
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }

        async Task Start(int? p)
        {
            busy = true;
            try
            {
                var s = await Core.CallObj("mcp.start", p == null ? null : Json.O("port", p.Value));
                if (Stale(seq)) return;
                status = s;
                note.Hide();
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
                try
                {
                    status = await Core.CallObj("mcp.status");
                }
                catch (CoreException) { }
            }
            finally
            {
                busy = false;
                if (!Stale(seq)) Render();
            }
        }

        async Task Toggle(bool want)
        {
            if (busy) return;
            if (want)
            {
                int? p = int.TryParse(port.Text.Trim(), NumberStyles.Integer, CultureInfo.InvariantCulture, out var n) && n >= 1 && n <= 65535 ? n : null;
                await Start(p);
                return;
            }
            busy = true;
            try
            {
                var s = await Core.CallObj("mcp.stop");
                if (Stale(seq)) return;
                status = s;
                note.Hide();
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
            }
            finally
            {
                busy = false;
                if (!Stale(seq)) Render();
            }
        }

        async Task ResetToken()
        {
            if (!Confirm("重置令牌？\n\n已配置的 AI 客户端要换成新令牌才能继续使用。")) return;
            try
            {
                var s = await Core.CallObj("mcp.reset_token");
                if (Stale(seq)) return;
                status = s;
                note.Hide();
                Render();
            }
            catch (CoreException e)
            {
                note.Error(e.Message);
            }
        }
    }

    // ============================ 6. 更新 ============================

    private static string FmtSize(long n)
    {
        if (n <= 0) return "";
        if (n < 1024) return n.ToString(CultureInfo.InvariantCulture) + " B";
        double v = n / 1024.0;
        if (v < 1024) return v.ToString("0", CultureInfo.InvariantCulture) + " KB";
        v /= 1024.0;
        if (v < 1024) return v.ToString("0.0", CultureInfo.InvariantCulture) + " MB";
        return (v / 1024.0).ToString("0.00", CultureInfo.InvariantCulture) + " GB";
    }

    private UIElement UpdatesPage()
    {
        var seq = buildSeq;
        JObj st = new();
        var sp = new StackPanel();
        // 按钮回调在页面建完后才指向本地函数（本地函数捕获的控件要先全部赋值）
        Func<string, Task>? run = null;
        Func<Task>? install = null;

        // 标题 + i 图标（说明放悬停提示）
        var info = Ui.Icon(Icons.Info, 13, Theme.K.Text2);
        info.Margin = new Thickness(8, 1, 0, 10);
        info.Cursor = Cursors.Help;
        info.ToolTip = new ToolTip
        {
            MaxWidth = 320,
            Content = new TextBlock
            {
                TextWrapping = TextWrapping.Wrap,
                Text = "新版本先从官网镜像或 GitHub 下载，安装包要经官方 Ed25519 签名清单验签、SHA-256 核对一致才会安装；安装失败会保留原来的程序，原因在下次启动时显示。",
            },
        };
        ToolTipService.SetInitialShowDelay(info, 200);
        ToolTipService.SetShowDuration(info, 30000);
        Ui.AutomationName(info, "关于自动更新");
        sp.Children.Add(Ui.HStack(Heading("更新"), info));

        // 当前版本 + 状态 + 检查更新
        var ver = Core.Info.Str("version");
        if (ver.Length == 0) ver = Core.Version();
        var current = Ui.Text("当前版本 " + ver, 13);
        var stateText = Ui.Text("", 13, Theme.K.Text2);
        stateText.TextWrapping = TextWrapping.Wrap;
        stateText.Margin = new Thickness(10, 0, 12, 0);
        var checkSpinner = Ui.Spinner(13);
        checkSpinner.Margin = new Thickness(12, 0, 0, 0);
        Button checkBtn = null!;
        checkBtn = Ui.Button("检查更新", () => _ = run?.Invoke("update.check"), Icons.Refresh);
        var top = new Grid();
        top.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        top.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        top.ColumnDefinitions.Add(Ui.Col(-1));
        top.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        top.Children.Add(Ui.At(current, 0, 0));
        top.Children.Add(Ui.At(checkSpinner, 0, 1));
        top.Children.Add(Ui.At(stateText, 0, 2));
        top.Children.Add(Ui.At(checkBtn, 0, 3));
        sp.Children.Add(top);
        var note = new Note();
        sp.Children.Add(note);

        // 上次更新失败
        var failText = Ui.Text("", 12.5, Theme.K.Danger);
        failText.TextWrapping = TextWrapping.Wrap;
        var failIcon = Ui.Icon(Icons.Warning, 13, Theme.K.Danger);
        failIcon.VerticalAlignment = VerticalAlignment.Top;
        failIcon.Margin = new Thickness(0, 2, 10, 0);
        var failClose = Ui.IconButton(Icons.Close, "关闭", () => _ = run?.Invoke("update.dismiss"), 24);
        failClose.FontSize = 9;
        failClose.VerticalAlignment = VerticalAlignment.Top;
        var failGrid = new Grid();
        failGrid.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        failGrid.ColumnDefinitions.Add(Ui.Col(-1));
        failGrid.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        failGrid.Children.Add(Ui.At(failIcon, 0, 0));
        failGrid.Children.Add(Ui.At(failText, 0, 1));
        failGrid.Children.Add(Ui.At(failClose, 0, 2));
        var failBar = new Border { CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1), Padding = new Thickness(12, 8, 6, 8), Margin = new Thickness(0, 14, 0, 0), Child = failGrid, Visibility = Visibility.Collapsed };
        failBar.SetResourceReference(Border.BorderBrushProperty, Theme.K.Danger);
        sp.Children.Add(failBar);

        // 新版本卡片
        var cardBody = new StackPanel();
        var newTitle = Ui.Text("", 14, Theme.K.Text, FontWeights.SemiBold);
        var newDate = Ui.Text("", 12.5, Theme.K.Text2);
        newDate.Margin = new Thickness(10, 1, 0, 0);
        cardBody.Children.Add(Ui.HStack(newTitle, newDate));
        var notes = new TextBox
        {
            IsReadOnly = true,
            IsReadOnlyCaretVisible = false,
            TextWrapping = TextWrapping.Wrap,
            AcceptsReturn = true,
            BorderThickness = new Thickness(0),
            Background = Brushes.Transparent,
            Padding = new Thickness(0),
            MaxHeight = 150,
            MinHeight = 0,
            FontSize = 12.5,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Margin = new Thickness(0, 10, 0, 0),
        };
        Ui.AutomationName(notes, "更新说明");
        cardBody.Children.Add(notes);

        // 操作区：下载 / 进度 / 重启并安装 / 安装命令 / 不能在线安装的原因
        var downloadBtn = Ui.Button("下载更新", () => _ = run?.Invoke("update.download"), Icons.Download, primary: true);
        var downloadErr = Ui.Text("", 12.5, Theme.K.Danger);
        downloadErr.TextWrapping = TextWrapping.Wrap;
        downloadErr.Margin = new Thickness(12, 0, 0, 0);
        var downloadRow = new Grid { Margin = new Thickness(0, 14, 0, 0) };
        downloadRow.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        downloadRow.ColumnDefinitions.Add(Ui.Col(-1));
        downloadRow.Children.Add(Ui.At(downloadBtn, 0, 0));
        downloadRow.Children.Add(Ui.At(downloadErr, 0, 1));

        var progress = new ProgressBar { Minimum = 0, Maximum = 1, VerticalAlignment = VerticalAlignment.Center };
        var progressText = Ui.Text("", 12.5, Theme.K.Text2);
        progressText.Margin = new Thickness(12, 0, 12, 0);
        progressText.FontFamily = Theme.MonoFont;
        var cancelBtn = Ui.Button("取消", () => _ = run?.Invoke("update.cancel"), Icons.Close);
        var progressRow = new Grid { Margin = new Thickness(0, 14, 0, 0) };
        progressRow.ColumnDefinitions.Add(Ui.Col(-1));
        progressRow.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        progressRow.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        progressRow.Children.Add(Ui.At(progress, 0, 0));
        progressRow.Children.Add(Ui.At(progressText, 0, 1));
        progressRow.Children.Add(Ui.At(cancelBtn, 0, 2));

        Button installBtn = null!;
        installBtn = Ui.Button("重启并安装", () => _ = install?.Invoke(), Icons.Update, primary: true);
        installBtn.HorizontalAlignment = HorizontalAlignment.Left;
        installBtn.Margin = new Thickness(0, 14, 0, 0);

        var manualPanel = new StackPanel { Margin = new Thickness(0, 12, 0, 0), Visibility = Visibility.Collapsed };
        var manualMsg = Label("");
        var manualCmd = Ui.ReadOnlyText("", wrap: true, mono: true, size: 12.5);
        Ui.AutomationName(manualCmd, "安装命令");
        var manualCmdBox = new Border { CornerRadius = new CornerRadius(8), BorderThickness = new Thickness(1), Padding = new Thickness(10, 8, 10, 8), Child = manualCmd };
        manualCmdBox.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        manualCmdBox.SetResourceReference(Border.BackgroundProperty, Theme.K.Input);
        Button copyCmd = null!;
        copyCmd = Ui.Button("复制命令", () => CopyWithFeedback(copyCmd, manualCmd.Text), Icons.Copy);
        copyCmd.HorizontalAlignment = HorizontalAlignment.Left;
        copyCmd.Margin = new Thickness(0, 8, 0, 0);
        manualPanel.Children.Add(manualMsg);
        manualPanel.Children.Add(manualCmdBox);
        manualPanel.Children.Add(copyCmd);

        var reasonText = Ui.Text("", 12.5, Theme.K.Text2);
        reasonText.TextWrapping = TextWrapping.Wrap;
        var openPage = Ui.Link("打开下载页", () => Ui.OpenUrl(st.Str("release_url", "https://github.com/LemonITCN/lemon-tvs/releases")), 12.5);
        openPage.HorizontalAlignment = HorizontalAlignment.Left;
        openPage.Margin = new Thickness(0, 4, 0, 0);
        var reasonPanel = new StackPanel { Margin = new Thickness(0, 14, 0, 0) };
        reasonPanel.Children.Add(reasonText);
        reasonPanel.Children.Add(openPage);

        cardBody.Children.Add(downloadRow);
        cardBody.Children.Add(progressRow);
        cardBody.Children.Add(installBtn);
        cardBody.Children.Add(manualPanel);
        cardBody.Children.Add(reasonPanel);
        var card = Ui.Card(cardBody, new Thickness(16, 14, 16, 16));
        card.Margin = new Thickness(0, 16, 0, 0);
        card.Visibility = Visibility.Collapsed;
        sp.Children.Add(card);

        // 自动检查
        var auto = Ui.Styled(new CheckBox { Content = "自动检查更新", Margin = new Thickness(0, 22, 0, 0), ToolTip = "启动后与之后每天检查一次" }, Styles.Switch);
        sp.Children.Add(auto);
        var autoNote = new Note();
        sp.Children.Add(autoNote);
        var autoLoading = true;
        auto.Click += async (_, _) =>
        {
            if (autoLoading) return;
            try
            {
                var s = await Core.CallObj("settings.set", Json.O("update_auto_check", auto.IsChecked == true));
                if (Stale(seq)) return;
                auto.IsChecked = s.Bool("update_auto_check", auto.IsChecked == true);
                autoNote.Hide();
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) autoNote.Error(e.Message);
            }
        };

        var installing = false;
        updateRefresh = s =>
        {
            if (Stale(seq)) return;
            st = s;
            Render();
        };
        run = Run;
        install = Install;
        _ = Load();
        return Scroll(sp);

        void Render()
        {
            var checking = st.Bool("checking");
            Ui.Spin(checkSpinner, checking);
            checkBtn.IsEnabled = !checking;
            var latest = st.Str("latest");
            var available = st.Bool("available") && latest.Length > 0;
            var err = st.StrOrNull("error");
            if (checking) stateText.Text = "正在检查…";
            else if (!string.IsNullOrEmpty(err)) stateText.Text = "检查失败：" + err;
            else if (available) stateText.Text = "发现新版本 " + latest;
            else if (st.StrOrNull("checked_at") != null || latest.Length > 0) stateText.Text = "已是最新版本";
            else stateText.Text = "";
            stateText.SetResourceReference(TextBlock.ForegroundProperty, !checking && !string.IsNullOrEmpty(err) ? Theme.K.Danger : available ? Theme.K.Accent : Theme.K.Text2);
            var checkedAt = Fmt.DateTimeShort(st.StrOrNull("checked_at"));
            stateText.ToolTip = checkedAt.Length > 0 ? "上次检查 " + checkedAt : null;

            var last = st.Obj("last_result");
            if (last != null && !last.Bool("ok"))
            {
                var to = last.Str("to");
                failText.Text = "上次更新" + (to.Length > 0 ? "到 " + to : "") + " 没有完成：" + last.Str("message", "原因不明");
                failBar.Visibility = Visibility.Visible;
            }
            else failBar.Visibility = Visibility.Collapsed;

            if (!available)
            {
                card.Visibility = Visibility.Collapsed;
                return;
            }
            card.Visibility = Visibility.Visible;
            newTitle.Text = "版本 " + latest;
            newDate.Text = Fmt.Date(st.StrOrNull("published_at"));
            var notesText = st.Str("notes").Trim();
            notes.Text = notesText;
            notes.Visibility = notesText.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

            var canInstall = st.Bool("can_install");
            var dl = st.Obj("download") ?? new JObj();
            var state = dl.Str("state", "idle");
            var manual = st.Str("action") == "manual";
            downloadRow.Visibility = progressRow.Visibility = installBtn.Visibility = Visibility.Collapsed;
            reasonPanel.Visibility = Visibility.Collapsed;
            if (!canInstall)
            {
                manualPanel.Visibility = Visibility.Collapsed;
                reasonText.Text = st.Str("reason", "这台电脑不能在线更新");
                reasonPanel.Visibility = Visibility.Visible;
                return;
            }
            switch (state)
            {
                case "downloading":
                    var done = dl.Long("done");
                    var total = dl.Long("total", st.Long("size"));
                    progress.IsIndeterminate = false;
                    progress.Value = total > 0 ? Math.Min(1.0, (double)done / total) : 0;
                    progressText.Text = FmtSize(done) + (total > 0 ? " / " + FmtSize(total) : "");
                    if (done <= 0) progressText.Text = "正在连接…";
                    progressRow.Visibility = Visibility.Visible;
                    manualPanel.Visibility = Visibility.Collapsed;
                    break;
                case "ready":
                    installBtn.Visibility = Visibility.Visible;
                    ((TextBlock)((StackPanel)installBtn.Content).Children[1]).Text = manual ? "安装" : "重启并安装";
                    installBtn.IsEnabled = !installing;
                    break;
                default:
                    var size = FmtSize(st.Long("size"));
                    ((TextBlock)((StackPanel)downloadBtn.Content).Children[1]).Text = "下载更新" + (size.Length > 0 ? "（" + size + "）" : "");
                    downloadErr.Text = state == "failed" ? dl.Str("error", "下载失败") : "";
                    downloadRow.Visibility = Visibility.Visible;
                    manualPanel.Visibility = Visibility.Collapsed;
                    break;
            }
        }

        async Task Load()
        {
            try
            {
                var s = await Core.CallObj("settings.get");
                if (Stale(seq)) return;
                auto.IsChecked = s.Bool("update_auto_check", true);
                autoLoading = false;
            }
            catch (CoreException e)
            {
                autoNote.Error(e.Message);
            }
            try
            {
                var s = await Core.CallObj("update.status");
                if (Stale(seq)) return;
                st = s;
                Render();
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
            }
        }

        async Task Run(string method)
        {
            note.Hide();
            if (method == "update.check")
            {
                checkBtn.IsEnabled = false;
                Ui.Spin(checkSpinner, true);
                stateText.Text = "正在检查…";
                stateText.SetResourceReference(TextBlock.ForegroundProperty, Theme.K.Text2);
            }
            try
            {
                var s = await Core.CallObj(method);
                if (Stale(seq)) return;
                st = s;
                Render();
            }
            catch (CoreException e)
            {
                if (Stale(seq)) return;
                note.Error(e.Message);
                try
                {
                    st = await Core.CallObj("update.status");
                    if (!Stale(seq)) Render();
                }
                catch (CoreException) { }
            }
        }

        async Task Install()
        {
            if (installing) return;
            installing = true;
            installBtn.IsEnabled = false;
            note.Hide();
            try
            {
                var r = await Core.CallObj("update.install");
                var action = r.Str("action");
                if (action == "quit")
                {
                    // 替换程序在等本进程退出，装好后会重新打开
                    App.QuitForUpdate();
                    return;
                }
                if (Stale(seq)) return;
                if (action == "manual")
                {
                    manualMsg.Text = r.Str("message", "安装包已下载并校验，请在终端里运行下面的命令完成更新。");
                    manualCmd.Text = r.Str("command");
                    manualPanel.Visibility = Visibility.Visible;
                }
            }
            catch (CoreException e)
            {
                if (!Stale(seq)) note.Error(e.Message);
            }
            finally
            {
                installing = false;
                if (!Stale(seq)) installBtn.IsEnabled = true;
            }
        }
    }

    // ============================ 7. 关于 ============================

    private UIElement AboutPage()
    {
        var sp = new StackPanel();
        var head = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 4, 0, 22) };
        var img = Theme.LoadImage("icon-128.png", 128);
        if (img != null) head.Children.Add(new Image { Source = img, Width = 64, Height = 64, Margin = new Thickness(0, 0, 16, 0) });
        var names = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        names.Children.Add(Ui.Text(Core.Info.Str("name", "柠檬影视库"), 20, Theme.K.Text, FontWeights.SemiBold));
        var ver = Core.Info.Str("version");
        if (ver.Length == 0) ver = Core.Version();
        names.Children.Add(Ui.Margin(Ui.Text(Core.Info.Str("name_en", "LemonTVs") + "  版本 " + ver, 13, Theme.K.Text2), 0, 4, 0, 0));
        head.Children.Add(names);
        sp.Children.Add(head);

        sp.Children.Add(Label("数据目录"));
        var dir = Core.Info.Str("data_dir");
        var dirText = Ui.ReadOnlyText(dir, wrap: true, mono: true, size: 12.5);
        sp.Children.Add(dirText);
        var reveal = Ui.Button("在资源管理器中显示", () => Ui.RevealFolder(dir), Icons.Folder);
        reveal.HorizontalAlignment = HorizontalAlignment.Left;
        reveal.Margin = new Thickness(0, 8, 0, 0);
        sp.Children.Add(reveal);

        sp.Children.Add(Label("项目地址", 20));
        const string repo = "https://github.com/LemonITCN/lemon-tvs";
        var link = Ui.Link(repo, () => Ui.OpenUrl(repo), 13);
        link.HorizontalAlignment = HorizontalAlignment.Left;
        sp.Children.Add(link);

        var disclaimer = Ui.Text("资源均来自公开网络分享，本程序只做检索，不存储任何文件。", 12.5, Theme.K.Text2);
        disclaimer.TextWrapping = TextWrapping.Wrap;
        disclaimer.Margin = new Thickness(0, 28, 0, 0);
        sp.Children.Add(disclaimer);
        return Scroll(sp);
    }
}
