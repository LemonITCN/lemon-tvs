using System.Collections.ObjectModel;
using System.Collections.Specialized;
using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Threading;

namespace LemonTVs;

/// <summary>可整体替换内容的集合（一次 Reset 通知，避免逐条插入的开销）</summary>
internal sealed class ResultCollection : ObservableCollection<Res>
{
    public void ResetTo(IList<Res> items)
    {
        Items.Clear();
        foreach (var i in items) Items.Add(i);
        OnPropertyChanged(new PropertyChangedEventArgs("Count"));
        OnPropertyChanged(new PropertyChangedEventArgs("Item[]"));
        OnCollectionChanged(new NotifyCollectionChangedEventArgs(NotifyCollectionChangedAction.Reset));
    }
}

/// <summary>
/// 主窗口（docs/design.md「主窗口」）：顶栏（标志、搜索框、设置）、网盘筛选条、结果列表 + 详情面板、状态栏。
/// </summary>
internal sealed class MainWindow : Window
{
    // ---- 控件 ----
    private readonly TextBox searchBox = new();
    private readonly Grid searchHost = new();
    private readonly Popup historyPopup = new();
    private readonly StackPanel historyItems = new();
    private readonly Border filterBar = new();
    private readonly StackPanel chips = new() { Orientation = Orientation.Horizontal };
    private readonly ListBox list = new();
    private readonly ResultCollection items = new();
    private readonly Border banner = new();
    private readonly Grid emptyState = new();
    private readonly StackPanel emptyWelcome = new();
    private readonly WrapPanel emptyRecent = new() { HorizontalAlignment = HorizontalAlignment.Center, MaxWidth = 520 };
    private readonly TextBlock emptyMessage;
    private readonly ColumnDefinition detailColumn = new() { Width = new GridLength(0) };
    private readonly DetailPanel detail;
    private readonly TextBlock statusSpinner = Ui.Spinner(12);
    private readonly TextBlock statusText;
    private readonly Button failedLink;
    private readonly Popup failedPopup = new();
    private readonly StackPanel failedItems = new();
    private readonly Border toast = new();
    private readonly TextBlock toastText;
    private DispatcherTimer? toastTimer;
    private ScrollViewer? listScroll;

    // ---- 搜索状态 ----
    private string? searchId;
    private string query = "";
    private bool searching;
    private bool searchDone;
    private readonly Dictionary<string, Res> all = new(StringComparer.Ordinal);
    private readonly HashSet<string> returnedSources = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> failedSources = new(StringComparer.Ordinal);
    private int expectedChannels = -1;
    private int resultLimit = 300;
    /// <summary>当前分区：null 为全部，网盘 id，或 DownloadKey（下载分区）</summary>
    private string? filterProvider;
    /// <summary>「下载」分区（磁力 / ED2K）的筛选键，不是网盘 id</summary>
    private const string DownloadKey = "@download";
    /// <summary>筛选前的结果条数（状态栏「共 X 条」）</summary>
    private int totalCount;
    private bool suppressSelection;
    private int searchSeq;
    /// <summary>search.start 返回之前到达的搜索事件</summary>
    private List<JObj>? pendingEvents;

    public MainWindow()
    {
        Title = App.WindowTitle;
        Width = 1080;
        Height = 720;
        MinWidth = 760;
        MinHeight = 520;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        UseLayoutRounding = true;
        FontFamily = Theme.UiFont;
        FontSize = Theme.FontSize;
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Display);
        SetResourceReference(BackgroundProperty, Theme.K.Window);
        SetResourceReference(ForegroundProperty, Theme.K.Text);
        var icon = Theme.AppIcon;
        if (icon != null) Icon = icon;

        statusText = Ui.Text("", 12, Theme.K.Text2);
        emptyMessage = Ui.Text("", 14, Theme.K.Text2);
        toastText = Ui.Text("已复制", 12.5, Theme.K.Card);
        failedLink = Ui.Link("", ShowFailedPopup, 12);
        failedLink.SetResourceReference(ForegroundProperty, Theme.K.Danger);
        detail = new DetailPanel(this);

        var root = new Grid();
        root.RowDefinitions.Add(Ui.Row(64));
        root.RowDefinitions.Add(Ui.Row(Ui.Auto));
        root.RowDefinitions.Add(Ui.Row(-1));
        root.RowDefinitions.Add(Ui.Row(28));
        root.Children.Add(Ui.At(BuildTopBar(), 0));
        root.Children.Add(Ui.At(BuildFilterBar(), 1));
        root.Children.Add(Ui.At(BuildContent(), 2));
        root.Children.Add(Ui.At(BuildStatusBar(), 3));
        Content = root;

        SourceInitialized += (_, _) => Theme.ApplyWindowFrame(this);
        Loaded += (_, _) =>
        {
            searchBox.Focus();
            listScroll = FindChild<ScrollViewer>(list);
            _ = LoadEmptyStateHistory();
            _ = RefreshIdleStatus();
        };
        PreviewKeyDown += OnPreviewKeyDown;
        Deactivated += (_, _) => historyPopup.IsOpen = false;
        LocationChanged += (_, _) => ClosePopups();
        SizeChanged += (_, _) => ClosePopups();
        Theme.Changed += OnThemeChanged;
        Closed += (_, _) => Theme.Changed -= OnThemeChanged;
        Core.Event += OnCoreEvent;
        Closed += (_, _) => Core.Event -= OnCoreEvent;
        ShowEmptyState();
    }

    // ======================= 顶栏 =======================

    private UIElement BuildTopBar()
    {
        var bar = new Grid();
        bar.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        bar.ColumnDefinitions.Add(Ui.Col(-1));
        bar.ColumnDefinitions.Add(Ui.Col(Ui.Auto));

        var brand = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(18, 0, 16, 0), VerticalAlignment = VerticalAlignment.Center };
        var mark = Theme.LoadImage("mark-64.png", 64);
        if (mark != null)
            brand.Children.Add(new Image { Source = mark, Width = 28, Height = 28, Margin = new Thickness(0, 0, 9, 0), VerticalAlignment = VerticalAlignment.Center });
        brand.Children.Add(Ui.Text("柠檬影视库", 15, Theme.K.Text, FontWeights.SemiBold));
        bar.Children.Add(Ui.At(brand, 0, 0));

        // 搜索框：高 38，最大宽 640，居中
        searchBox.Height = 38;
        searchBox.Padding = new Thickness(34, 0, 10, 0);
        searchBox.FontSize = 14;
        searchBox.MaxLength = 200;
        Ui.AutomationName(searchBox, "搜索");
        searchHost.MaxWidth = 640;
        searchHost.HorizontalAlignment = HorizontalAlignment.Stretch;
        searchHost.VerticalAlignment = VerticalAlignment.Center;
        searchHost.Children.Add(Ui.WithHint(searchBox, "搜索影视、剧集、动漫…", out var hint));
        hint.Margin = new Thickness(35, 0, 10, 0);
        hint.FontSize = 14;
        var glass = Ui.Icon(Icons.Search, 14, Theme.K.Text2);
        glass.HorizontalAlignment = HorizontalAlignment.Left;
        glass.Margin = new Thickness(12, 0, 0, 0);
        glass.IsHitTestVisible = false;
        searchHost.Children.Add(glass);
        bar.Children.Add(Ui.At(searchHost, 0, 1));

        searchBox.KeyDown += OnSearchKeyDown;
        searchBox.GotKeyboardFocus += (_, _) => _ = MaybeShowHistory();
        searchBox.LostKeyboardFocus += (_, _) => Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
        {
            if (!searchBox.IsKeyboardFocusWithin) historyPopup.IsOpen = false;
        }));
        searchBox.TextChanged += (_, _) =>
        {
            if (searchBox.Text.Length == 0 && searchBox.IsKeyboardFocused) _ = MaybeShowHistory();
            else if (searchBox.Text.Length > 0) historyPopup.IsOpen = false;
        };
        searchBox.PreviewMouseLeftButtonDown += (_, _) =>
        {
            if (searchBox.IsKeyboardFocused && searchBox.Text.Length == 0 && !historyPopup.IsOpen) _ = MaybeShowHistory();
        };
        BuildHistoryPopup();

        var gear = Ui.IconButton(Icons.Settings, "设置（Ctrl+,）", () => OpenSettings(-1), 36);
        gear.Margin = new Thickness(16, 0, 14, 0);
        gear.FontSize = 16;
        bar.Children.Add(Ui.At(gear, 0, 2));

        var wrap = new Border { BorderThickness = new Thickness(0, 0, 0, 1), Child = bar };
        wrap.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        return wrap;
    }

    private void BuildHistoryPopup()
    {
        historyPopup.PlacementTarget = searchHost;
        historyPopup.Placement = PlacementMode.Bottom;
        historyPopup.VerticalOffset = 4;
        historyPopup.AllowsTransparency = true;
        historyPopup.StaysOpen = true;
        historyPopup.PopupAnimation = PopupAnimation.None;
        historyPopup.Focusable = false;
        var card = new Border
        {
            CornerRadius = new CornerRadius(10),
            BorderThickness = new Thickness(1),
            Padding = new Thickness(0, 6, 0, 6),
            Margin = new Thickness(0, 0, 10, 10),
            Child = historyItems,
            Effect = new System.Windows.Media.Effects.DropShadowEffect { BlurRadius = 14, ShadowDepth = 3, Direction = 270, Opacity = 0.18, Color = Colors.Black },
        };
        card.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        card.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        card.SetBinding(WidthProperty, new System.Windows.Data.Binding("ActualWidth") { Source = searchHost });
        historyPopup.Child = card;
    }

    /// <summary>搜索框获得焦点且为空时下拉最近搜索（最多 10 条）</summary>
    private async Task MaybeShowHistory()
    {
        if (searchBox.Text.Length > 0) return;
        JArr hist;
        try
        {
            hist = await Core.CallArr("history.list", Json.O("limit", 10));
        }
        catch (CoreException)
        {
            return;
        }
        if (!searchBox.IsKeyboardFocused || searchBox.Text.Length > 0 || !IsActive) return;
        historyItems.Children.Clear();
        var n = 0;
        foreach (var h in hist.Objs())
        {
            var kw = h.Str("keyword");
            if (kw.Length == 0) continue;
            if (++n > 10) break;
            historyItems.Children.Add(HistoryRow(kw));
        }
        if (n == 0)
        {
            historyPopup.IsOpen = false;
            return;
        }
        var clear = Ui.Link("清除历史", () => _ = ClearHistory(null), 12);
        clear.Focusable = false;
        clear.HorizontalAlignment = HorizontalAlignment.Right;
        clear.Margin = new Thickness(0, 4, 14, 2);
        historyItems.Children.Add(Ui.Margin(Ui.HLine(), 0, 4, 0, 2));
        historyItems.Children.Add(clear);
        historyPopup.IsOpen = true;
    }

    private UIElement HistoryRow(string kw)
    {
        var g = new Grid { Height = 32, Background = Brushes.Transparent, Cursor = Cursors.Hand };
        g.ColumnDefinitions.Add(Ui.Col(-1));
        g.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        var hover = new Border { Margin = new Thickness(6, 0, 6, 0), CornerRadius = new CornerRadius(6) };
        Grid.SetColumnSpan(hover, 2);
        g.Children.Add(hover);
        var label = Ui.HStack(Ui.Margin(Ui.Icon(Icons.History, 12, Theme.K.Text2), 0, 1, 10, 0), Ui.Text(kw, 13));
        label.Margin = new Thickness(16, 0, 8, 0);
        label.IsHitTestVisible = false;
        g.Children.Add(Ui.At(label, 0, 0));
        var del = Ui.IconButton(Icons.Close, "删除这条", () => _ = ClearHistory(kw), 26);
        del.FontSize = 10;
        del.Focusable = false;
        del.Margin = new Thickness(0, 0, 10, 0);
        g.Children.Add(Ui.At(del, 0, 1));
        g.MouseEnter += (_, _) => hover.SetResourceReference(Border.BackgroundProperty, Theme.K.Hover);
        g.MouseLeave += (_, _) => hover.Background = null;
        g.MouseLeftButtonUp += (_, e) =>
        {
            if (e.OriginalSource is DependencyObject d && FindAncestor<Button>(d) != null) return;
            historyPopup.IsOpen = false;
            searchBox.Text = kw;
            searchBox.CaretIndex = kw.Length;
            StartSearch();
        };
        return g;
    }

    private async Task ClearHistory(string? keyword)
    {
        try
        {
            await Core.Call("history.clear", keyword == null ? null : Json.O("keyword", keyword));
        }
        catch (CoreException e)
        {
            ShowToast(e.Message);
            return;
        }
        if (keyword == null) historyPopup.IsOpen = false;
        else await MaybeShowHistory();
        _ = LoadEmptyStateHistory();
    }

    // ======================= 筛选条 =======================

    private UIElement BuildFilterBar()
    {
        var sv = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = chips,
            Padding = new Thickness(16, 10, 16, 10),
        };
        sv.PreviewMouseWheel += (_, e) =>
        {
            sv.ScrollToHorizontalOffset(sv.HorizontalOffset - e.Delta);
            e.Handled = true;
        };
        filterBar.Child = sv;
        filterBar.BorderThickness = new Thickness(0, 0, 0, 1);
        filterBar.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        filterBar.Visibility = Visibility.Collapsed;
        return filterBar;
    }

    /// <summary>「全部」+ 结果里出现过的网盘（按数量倒序）+ 最后的「下载」（磁力 / ED2K）；单选，只在界面过滤</summary>
    private void RebuildChips(List<Res> shown)
    {
        chips.Children.Clear();
        if (shown.Count == 0 && filterProvider == null)
        {
            filterBar.Visibility = Visibility.Collapsed;
            return;
        }
        filterBar.Visibility = Visibility.Visible;
        var counts = shown.Where(r => !r.IsDownload).GroupBy(r => r.Provider).Select(g => (g.Key, g.Count())).OrderByDescending(x => x.Item2).ThenBy(x => x.Key, StringComparer.Ordinal).ToList();
        var downloads = shown.Count(r => r.IsDownload);
        chips.Children.Add(Chip(null, "全部", shown.Count));
        foreach (var (prov, n) in counts) chips.Children.Add(Chip(prov, Core.Provider(prov).Name, n));
        if (filterProvider != null && filterProvider != DownloadKey && counts.All(c => c.Key != filterProvider)) chips.Children.Add(Chip(filterProvider, Core.Provider(filterProvider).Name, 0));
        if (downloads > 0 || filterProvider == DownloadKey)
        {
            var dl = Chip(DownloadKey, "下载", downloads);
            dl.ToolTip = "磁力 / ED2K 下载地址，用迅雷、qBittorrent 等下载工具打开";
            chips.Children.Add(dl);
        }
    }

    /// <summary>分区名（状态栏用）</summary>
    private static string FilterName(string f) => f == DownloadKey ? "下载" : Core.Provider(f).Name;

    private ToggleButton Chip(string? provider, string name, int count)
    {
        var b = Ui.Styled(new ToggleButton(), Styles.Chip);
        var sp = new StackPanel { Orientation = Orientation.Horizontal };
        // 下载分区的圆点用磁力的颜色
        if (provider != null) sp.Children.Add(Ui.Margin(Ui.Dot(Core.Provider(provider == DownloadKey ? "magnet" : provider).Color, 8), 0, 0, 6, 0));
        sp.Children.Add(new TextBlock { Text = name, VerticalAlignment = VerticalAlignment.Center });
        sp.Children.Add(new TextBlock { Text = " " + count, VerticalAlignment = VerticalAlignment.Center, Opacity = 0.7 });
        b.Content = sp;
        b.Margin = new Thickness(0, 0, 8, 0);
        b.IsChecked = filterProvider == provider;
        Ui.AutomationName(b, name + " " + count);
        b.Click += (_, _) =>
        {
            filterProvider = provider;
            Rebuild(keepAnchor: false);
            UpdateStatus();
        };
        return b;
    }

    // ======================= 列表与详情 =======================

    private UIElement BuildContent()
    {
        var grid = new Grid();
        grid.ColumnDefinitions.Add(Ui.Col(-1));
        grid.ColumnDefinitions.Add(detailColumn);

        // ---- 列表区 ----
        var left = new Grid();
        left.RowDefinitions.Add(Ui.Row(Ui.Auto));
        left.RowDefinitions.Add(Ui.Row(-1));

        banner.Visibility = Visibility.Collapsed;
        banner.Margin = new Thickness(16, 12, 16, 4);
        banner.Padding = new Thickness(14, 10, 10, 10);
        banner.CornerRadius = new CornerRadius(12);
        banner.BorderThickness = new Thickness(1);
        banner.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        banner.SetResourceReference(Border.BorderBrushProperty, Theme.K.Danger);
        var bannerGrid = new Grid();
        bannerGrid.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        bannerGrid.ColumnDefinitions.Add(Ui.Col(-1));
        bannerGrid.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        bannerGrid.Children.Add(Ui.At(Ui.Margin(Ui.Icon(Icons.Warning, 15, Theme.K.Danger), 0, 0, 10, 0), 0, 0));
        var bannerText = Ui.Text("连不上 Telegram，检查网络或在设置里配置代理", 13);
        bannerText.TextWrapping = TextWrapping.Wrap;
        bannerGrid.Children.Add(Ui.At(bannerText, 0, 1));
        bannerGrid.Children.Add(Ui.At(Ui.Margin(Ui.Button("打开网络设置", () => OpenSettings(1)), 10, 0, 0, 0), 0, 2));
        banner.Child = bannerGrid;
        left.Children.Add(Ui.At(banner, 0));

        var template = new DataTemplate { VisualTree = new FrameworkElementFactory(typeof(ResultRow)) };
        template.Seal();
        list.ItemTemplate = template;
        list.ItemsSource = items;
        list.SelectionMode = SelectionMode.Single;
        VirtualizingPanel.SetIsVirtualizing(list, true);
        VirtualizingPanel.SetVirtualizationMode(list, VirtualizationMode.Recycling);
        VirtualizingPanel.SetScrollUnit(list, ScrollUnit.Item);
        ScrollViewer.SetCanContentScroll(list, true);
        ScrollViewer.SetHorizontalScrollBarVisibility(list, ScrollBarVisibility.Disabled);
        Ui.AutomationName(list, "搜索结果");
        list.SelectionChanged += (_, _) => OnSelectionChanged();
        list.PreviewKeyDown += OnListKeyDown;
        list.MouseDoubleClick += (_, e) =>
        {
            if (e.ChangedButton == MouseButton.Left && e.OriginalSource is DependencyObject d && FindAncestor<ListBoxItem>(d) != null && list.SelectedItem is Res r)
                CopyLink(r);
        };
        // 菜单项在打开时按所点的行生成；先放一项，空菜单不会触发打开
        list.ContextMenu = new ContextMenu();
        list.ContextMenu.Items.Add(new MenuItem { Header = "复制链接" });
        list.ContextMenuOpening += OnListContextMenu;
        left.Children.Add(Ui.At(list, 1));

        // ---- 空状态 ----
        var mark = Theme.LoadImage("mark-128.png", 128);
        if (mark != null) emptyWelcome.Children.Add(new Image { Source = mark, Width = 96, Height = 96, HorizontalAlignment = HorizontalAlignment.Center, Margin = new Thickness(0, 0, 0, 14) });
        var welcome = Ui.Text("搜索网盘里的影视资源", 16, Theme.K.Text2);
        welcome.HorizontalAlignment = HorizontalAlignment.Center;
        emptyWelcome.Children.Add(welcome);
        emptyRecent.Margin = new Thickness(0, 18, 0, 0);
        emptyWelcome.Children.Add(emptyRecent);
        emptyWelcome.HorizontalAlignment = HorizontalAlignment.Center;
        emptyWelcome.VerticalAlignment = VerticalAlignment.Center;
        emptyMessage.HorizontalAlignment = HorizontalAlignment.Center;
        emptyMessage.VerticalAlignment = VerticalAlignment.Center;
        emptyMessage.TextWrapping = TextWrapping.Wrap;
        emptyMessage.TextAlignment = TextAlignment.Center;
        emptyMessage.Margin = new Thickness(24);
        emptyState.Children.Add(emptyWelcome);
        emptyState.Children.Add(emptyMessage);
        emptyState.Margin = new Thickness(0, 0, 0, 40);
        left.Children.Add(Ui.At(emptyState, 1));

        // ---- 复制提示 ----
        toast.Child = toastText;
        toast.Padding = new Thickness(14, 6, 14, 7);
        toast.CornerRadius = new CornerRadius(8);
        toast.HorizontalAlignment = HorizontalAlignment.Center;
        toast.VerticalAlignment = VerticalAlignment.Bottom;
        toast.Margin = new Thickness(0, 0, 0, 16);
        toast.IsHitTestVisible = false;
        toast.Visibility = Visibility.Collapsed;
        toast.SetResourceReference(Border.BackgroundProperty, Theme.K.Text);
        left.Children.Add(Ui.At(toast, 1));

        grid.Children.Add(Ui.At(left, 0, 0));

        // ---- 详情面板（宽 360，选中才出现） ----
        detail.BorderThickness = new Thickness(1, 0, 0, 0);
        detail.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        detail.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        detail.Visibility = Visibility.Collapsed;
        grid.Children.Add(Ui.At(detail, 0, 1));
        return grid;
    }

    private void OnSelectionChanged()
    {
        if (suppressSelection) return;
        if (list.SelectedItem is Res r)
        {
            detailColumn.Width = new GridLength(360);
            detail.Visibility = Visibility.Visible;
            detail.Show(r);
        }
        else
        {
            CloseDetail();
        }
    }

    public void CloseDetail()
    {
        detail.Clear();
        detail.Visibility = Visibility.Collapsed;
        detailColumn.Width = new GridLength(0);
        if (list.SelectedItem != null)
        {
            suppressSelection = true;
            list.SelectedItem = null;
            suppressSelection = false;
        }
    }

    private void OnListKeyDown(object sender, KeyEventArgs e)
    {
        if (list.SelectedItem is not Res r) return;
        if (e.Key == Key.Enter)
        {
            CopyLink(r);
            e.Handled = true;
        }
        else if (e.Key == Key.C && Ui.CtrlDown)
        {
            CopyLink(r);
            e.Handled = true;
        }
    }

    private void OnListContextMenu(object sender, ContextMenuEventArgs e)
    {
        var item = e.OriginalSource is DependencyObject d ? FindAncestor<ListBoxItem>(d) : null;
        if (item?.DataContext is not Res r)
        {
            e.Handled = true;
            return;
        }
        if (!ReferenceEquals(list.SelectedItem, r)) list.SelectedItem = r;
        var menu = list.ContextMenu!;
        menu.Items.Clear();
        menu.Items.Add(MenuItem("复制链接", Icons.Copy, () => CopyLink(r), "Ctrl+C"));
        menu.Items.Add(MenuItem("在浏览器打开", Icons.OpenInBrowser, () => Ui.OpenUrl(r.Url)));
        // ED2K 没法检测；磁力的检测是向公共 Tracker 查做种人数
        if (r.Provider != "ed2k") menu.Items.Add(MenuItem(r.Provider == "magnet" ? "查询做种人数" : "检测有效性", Icons.Shield, () => _ = CheckFromMenu(r)));
        var src = MenuItem("打开来源消息", Icons.Message, () => Ui.OpenUrl(r.SourceUrl));
        src.IsEnabled = r.SourceUrl.Length > 0;
        menu.Items.Add(src);
    }

    private static MenuItem MenuItem(string text, string glyph, Action a, string? gesture = null)
    {
        var mi = new MenuItem { Header = text, Icon = Ui.Icon(glyph, 13, Theme.K.Text2) };
        if (gesture != null) mi.InputGestureText = gesture;
        mi.Click += (_, _) => a();
        return mi;
    }

    // ======================= 状态栏 =======================

    private UIElement BuildStatusBar()
    {
        var sp = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(16, 0, 16, 0), VerticalAlignment = VerticalAlignment.Center };
        statusSpinner.Margin = new Thickness(0, 0, 8, 0);
        sp.Children.Add(statusSpinner);
        sp.Children.Add(statusText);
        failedLink.Visibility = Visibility.Collapsed;
        failedLink.Margin = new Thickness(0);
        failedLink.ToolTip = "查看不可用的频道";
        sp.Children.Add(failedLink);

        failedPopup.PlacementTarget = failedLink;
        failedPopup.Placement = PlacementMode.Top;
        failedPopup.VerticalOffset = -4;
        failedPopup.AllowsTransparency = true;
        failedPopup.StaysOpen = false;
        failedPopup.PopupAnimation = PopupAnimation.None;
        var card = new Border
        {
            CornerRadius = new CornerRadius(10),
            BorderThickness = new Thickness(1),
            Padding = new Thickness(14, 10, 14, 10),
            Margin = new Thickness(0, 0, 10, 10),
            MaxWidth = 520,
            Child = new ScrollViewer { Content = failedItems, MaxHeight = 320, VerticalScrollBarVisibility = ScrollBarVisibility.Auto },
            Effect = new System.Windows.Media.Effects.DropShadowEffect { BlurRadius = 14, ShadowDepth = 3, Direction = 270, Opacity = 0.18, Color = Colors.Black },
        };
        card.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        card.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        failedPopup.Child = card;

        var bar = new Grid();
        bar.ColumnDefinitions.Add(Ui.Col(-1));
        bar.ColumnDefinitions.Add(Ui.Col(Ui.Auto));
        bar.Children.Add(Ui.At(sp, 0, 0));
        bar.Children.Add(Ui.At(BuildUpdatePill(), 0, 1));

        var wrap = new Border { BorderThickness = new Thickness(0, 1, 0, 0), Child = bar };
        wrap.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        return wrap;
    }

    // ======================= 更新提示（状态栏右侧的小胶囊） =======================

    private readonly Border updatePill = new();
    private readonly TextBlock updatePillIcon = Ui.Icon(Icons.Update, 11, Theme.K.Accent);
    private readonly TextBlock updatePillText = Ui.Text("", 12, Theme.K.Accent);
    private readonly HashSet<string> dismissedUpdateHints = new(StringComparer.Ordinal);
    private string? updateHintKey;

    private UIElement BuildUpdatePill()
    {
        var close = Ui.Icon(Icons.Close, 8, Theme.K.Text2);
        close.Margin = new Thickness(8, 1, 0, 0);
        close.Cursor = Cursors.Hand;
        close.ToolTip = "不再提示";
        close.MouseLeftButtonUp += (_, e) =>
        {
            e.Handled = true;
            DismissUpdateHint();
        };
        updatePillIcon.Margin = new Thickness(0, 1, 6, 0);
        var content = Ui.HStack(updatePillIcon, updatePillText, close);
        updatePill.Child = content;
        updatePill.CornerRadius = new CornerRadius(10);
        updatePill.BorderThickness = new Thickness(1);
        updatePill.Padding = new Thickness(9, 1, 8, 2);
        updatePill.Margin = new Thickness(0, 0, 12, 0);
        updatePill.VerticalAlignment = VerticalAlignment.Center;
        updatePill.Cursor = Cursors.Hand;
        updatePill.Background = Brushes.Transparent;
        updatePill.Visibility = Visibility.Collapsed;
        updatePill.SetResourceReference(Border.BorderBrushProperty, Theme.K.Accent);
        Ui.AutomationName(updatePill, "更新");
        updatePill.MouseLeftButtonUp += (_, e) =>
        {
            e.Handled = true;
            DismissUpdateHint();
            OpenSettings(SettingsWindow.UpdatePage);
        };
        return updatePill;
    }

    private void DismissUpdateHint()
    {
        if (updateHintKey != null) dismissedUpdateHints.Add(updateHintKey);
        updateHintKey = null;
        updatePill.Visibility = Visibility.Collapsed;
    }

    /// <summary>update.status 事件或 update.autostart 的结果：有新版本 / 上次更新失败时显示胶囊，同一版本本次运行只提示一次</summary>
    public void OnUpdateStatus(JObj? st)
    {
        if (st == null) return;
        SettingsWindow.Current?.OnUpdateStatus(st);
        string? key = null, text = null;
        var danger = false;
        var last = st.Obj("last_result");
        if (last != null && !last.Bool("ok"))
        {
            key = "fail:" + last.Str("to") + "@" + last.Str("at");
            text = "更新没有完成";
            danger = true;
        }
        else if (st.Bool("available") && st.Str("latest").Length > 0)
        {
            key = "new:" + st.Str("latest");
            text = "新版本 " + st.Str("latest");
        }
        if (key == null || dismissedUpdateHints.Contains(key))
        {
            updateHintKey = null;
            updatePill.Visibility = Visibility.Collapsed;
            return;
        }
        updateHintKey = key;
        updatePillText.Text = text;
        var brush = danger ? Theme.K.Danger : Theme.K.Accent;
        updatePillText.SetResourceReference(TextBlock.ForegroundProperty, brush);
        updatePillIcon.Text = danger ? Icons.Warning : Icons.Update;
        updatePillIcon.SetResourceReference(TextBlock.ForegroundProperty, brush);
        updatePill.SetResourceReference(Border.BorderBrushProperty, brush);
        updatePill.ToolTip = danger ? last!.Str("message", "上次更新没有完成") : "查看更新";
        updatePill.Visibility = Visibility.Visible;
    }

    private void ShowFailedPopup()
    {
        failedItems.Children.Clear();
        foreach (var kv in failedSources.OrderBy(k => k.Key, StringComparer.OrdinalIgnoreCase))
        {
            var row = new StackPanel { Margin = new Thickness(0, 3, 0, 3) };
            row.Children.Add(Ui.Text(Fmt.Source(kv.Key), 13, Theme.K.Text, FontWeights.SemiBold));
            var err = Ui.Text(kv.Value, 12, Theme.K.Danger);
            err.TextWrapping = TextWrapping.Wrap;
            row.Children.Add(err);
            failedItems.Children.Add(row);
        }
        failedPopup.IsOpen = failedItems.Children.Count > 0;
    }

    private void UpdateStatus()
    {
        Ui.Spin(statusSpinner, searching);
        if (query.Length == 0)
        {
            failedLink.Visibility = Visibility.Collapsed;
            return;
        }
        var tgReturned = returnedSources.Count(s => s != "local");
        var parts = new List<string>
        {
            filterProvider == null
                ? "共 " + Fmt.Count(items.Count) + " 条"
                : "共 " + Fmt.Count(totalCount) + " 条（" + FilterName(filterProvider) + " " + Fmt.Count(items.Count) + " 条）",
        };
        if (expectedChannels > 0) parts.Add("已返回 " + Math.Min(tgReturned, expectedChannels) + "/" + expectedChannels + " 个频道");
        else if (expectedChannels == 0) parts.Add("没有启用的频道");
        if (!searching && searchDone && searchId == null && tgReturned < expectedChannels) parts.Add("已取消");
        statusText.Text = string.Join(" · ", parts) + (failedSources.Count > 0 ? " · " : "");
        if (failedSources.Count > 0)
        {
            ((TextBlock)failedLink.Content).Text = failedSources.Count + " 个频道不可用";
            failedLink.Visibility = Visibility.Visible;
        }
        else
        {
            failedLink.Visibility = Visibility.Collapsed;
            failedPopup.IsOpen = false;
        }
    }

    /// <summary>未搜索时状态栏显示本地索引条数</summary>
    private async Task RefreshIdleStatus()
    {
        try
        {
            var st = await Core.CallObj("index.stats");
            if (query.Length == 0) statusText.Text = "本地索引 " + Fmt.Count(st.Long("total")) + " 条";
        }
        catch (CoreException) { }
    }

    // ======================= 搜索 =======================

    private void OnSearchKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter)
        {
            historyPopup.IsOpen = false;
            StartSearch();
            e.Handled = true;
        }
        else if (e.Key == Key.Down && items.Count > 0)
        {
            historyPopup.IsOpen = false;
            if (list.SelectedIndex < 0) list.SelectedIndex = 0;
            FocusSelectedItem();
            e.Handled = true;
        }
    }

    private void FocusSelectedItem()
    {
        if (list.SelectedIndex < 0) return;
        list.ScrollIntoView(list.SelectedItem);
        list.UpdateLayout();
        if (list.ItemContainerGenerator.ContainerFromIndex(list.SelectedIndex) is ListBoxItem li) li.Focus();
        else list.Focus();
    }

    private void StartSearch()
    {
        var q = searchBox.Text.Trim();
        if (q.Length == 0) return;
        _ = RunSearch(q);
    }

    private async Task RunSearch(string q)
    {
        CancelSearch(silent: true);
        var seq = ++searchSeq;
        query = q;
        ResultRow.Terms = q.ToLowerInvariant().Split(new[] { ' ', '\t', '　' }, StringSplitOptions.RemoveEmptyEntries).Distinct().ToArray();
        all.Clear();
        returnedSources.Clear();
        failedSources.Clear();
        filterProvider = null;
        expectedChannels = -1;
        searching = true;
        searchDone = false;
        banner.Visibility = Visibility.Collapsed;
        CloseDetail();
        Rebuild(keepAnchor: false);
        UpdateStatus();
        try
        {
            // 新搜索前先取设置（结果上限）与启用的频道数（状态栏的分母）；都是本地读取，很快
            var settings = await Core.CallObj("settings.get");
            resultLimit = (int)Math.Max(20, Math.Min(2000, settings.Long("result_limit", 300)));
            var channels = await Core.CallArr("channels.list");
            if (seq != searchSeq) return;
            expectedChannels = channels.Objs().Count(c => c.Bool("enabled"));
            pendingEvents = new List<JObj>();
            var r = await Core.CallObj("search.start", Json.O("query", q));
            if (seq != searchSeq)
            {
                pendingEvents = null;
                // 在等待期间又发起了新搜索：取消这一个
                var stale = r.Str("search_id");
                if (stale.Length > 0) _ = Core.Call("search.cancel", Json.O("search_id", stale));
                return;
            }
            searchId = r.Str("search_id");
            // 内核在后台线程里马上就会发本地索引的批次，可能比 search.start 的返回值先到界面线程：先存着，拿到 id 后补上
            var early = pendingEvents;
            pendingEvents = null;
            UpdateStatus();
            if (early != null)
                foreach (var ev in early)
                    OnCoreEvent(ev);
        }
        catch (CoreException e)
        {
            if (seq != searchSeq) return;
            pendingEvents = null;
            searching = false;
            searchDone = true;
            ShowToast(e.Message);
            Rebuild(keepAnchor: false);
            UpdateStatus();
        }
    }

    /// <summary>取消当前搜索（已返回的结果保留）</summary>
    private void CancelSearch(bool silent)
    {
        var id = searchId;
        searchId = null;
        if (id != null && searching) _ = CancelOnCore(id);
        if (searching)
        {
            searching = false;
            searchDone = true;
            searchSeq++;
            if (!silent)
            {
                Rebuild(keepAnchor: true);
                UpdateStatus();
            }
        }
    }

    private static async Task CancelOnCore(string id)
    {
        try
        {
            await Core.Call("search.cancel", Json.O("search_id", id));
        }
        catch (CoreException) { }
    }

    private void ClearSearch()
    {
        CancelSearch(silent: true);
        searchBox.Text = "";
        query = "";
        ResultRow.Terms = Array.Empty<string>();
        all.Clear();
        returnedSources.Clear();
        failedSources.Clear();
        filterProvider = null;
        searchDone = false;
        searching = false;
        banner.Visibility = Visibility.Collapsed;
        CloseDetail();
        Rebuild(keepAnchor: false);
        UpdateStatus();
        ShowEmptyState();
        _ = LoadEmptyStateHistory();
        _ = RefreshIdleStatus();
    }

    private void OnCoreEvent(JObj ev)
    {
        var type = ev.Str("type");
        if (pendingEvents != null && type.StartsWith("search.", StringComparison.Ordinal) && searchId == null)
        {
            pendingEvents.Add(ev);
            return;
        }
        switch (type)
        {
            case "search.batch":
                if (searchId == null || ev.Str("search_id") != searchId) return;
                OnBatch(ev);
                break;
            case "search.done":
                if (searchId == null || ev.Str("search_id") != searchId) return;
                searching = false;
                searchDone = true;
                var tg = returnedSources.Count(s => s != "local");
                banner.Visibility = tg > 0 && failedSources.Count >= tg ? Visibility.Visible : Visibility.Collapsed;
                Rebuild(keepAnchor: true);
                UpdateStatus();
                break;
            case "delivery.update":
                if (Delivery.From(ev.Obj("delivery")) is { } d) detail.OnDelivery(d);
                break;
            case "mcp.status":
                SettingsWindow.Current?.OnMcpStatus(ev.Obj("status"));
                break;
            case "update.status":
                OnUpdateStatus(ev.Obj("status"));
                break;
        }
    }

    private void OnBatch(JObj ev)
    {
        var source = ev.Str("source");
        if (source.Length > 0) returnedSources.Add(source);
        var err = ev.StrOrNull("error");
        if (!string.IsNullOrEmpty(err)) failedSources[source] = err!;
        var touchedCurrent = false;
        foreach (var o in ev.Arr("items").Objs())
        {
            if (Res.From(o) is not { } r) continue;
            if (detail.Current != null && r.Id == detail.Current.Id) touchedCurrent = true;
            if (all.TryGetValue(r.Id, out var old)) old.CopyFrom(r);
            else all[r.Id] = r;
        }
        Rebuild(keepAnchor: true);
        UpdateStatus();
        // 详情里的资源被后到的批次更新了：刷新显示
        if (touchedCurrent && detail.Current != null && all.TryGetValue(detail.Current.Id, out var cur) && ReferenceEquals(cur, detail.Current)) detail.Refresh();
    }

    /// <summary>
    /// 按 updated_at 倒序重排并刷新列表。keepAnchor 时保持视图稳定：
    /// 有选中行时让选中行停在原来的屏幕位置；没有选中且已向下滚动时让第一条可见行不动。
    /// </summary>
    private void Rebuild(bool keepAnchor)
    {
        var sorted = all.Values.OrderByDescending(r => r.UpdatedAt, StringComparer.Ordinal).ThenBy(r => r.Id, StringComparer.Ordinal).Take(resultLimit).ToList();
        RebuildChips(sorted);
        totalCount = sorted.Count;
        var shown = filterProvider switch
        {
            null => sorted,
            // 下载分区：做种多的在前（没查到按 -1），再按更新时间倒序
            DownloadKey => sorted.Where(r => r.IsDownload).OrderByDescending(r => r.Seeders ?? -1).ThenByDescending(r => r.UpdatedAt, StringComparer.Ordinal).ThenBy(r => r.Id, StringComparer.Ordinal).ToList(),
            _ => sorted.Where(r => r.Provider == filterProvider).ToList(),
        };

        var selected = list.SelectedItem as Res;
        Res? anchor = null;
        double anchorRel = 0;
        if (keepAnchor && listScroll != null && items.Count > 0)
        {
            var offset = listScroll.VerticalOffset;
            if (selected != null && items.IndexOf(selected) is var si && si >= 0)
            {
                anchor = selected;
                anchorRel = si - offset;
            }
            else if (offset > 0.01)
            {
                var first = (int)Math.Floor(offset);
                if (first < items.Count)
                {
                    anchor = items[first];
                    anchorRel = first - offset;
                }
            }
        }

        // 列表内容没变时不刷新（同一批次只更新了已有资源的字段）
        var same = shown.Count == items.Count;
        if (same)
            for (var i = 0; i < shown.Count; i++)
                if (!ReferenceEquals(shown[i], items[i])) { same = false; break; }

        if (!same)
        {
            suppressSelection = true;
            try
            {
                items.ResetTo(shown);
                if (selected != null && shown.Contains(selected)) list.SelectedItem = selected;
            }
            finally
            {
                suppressSelection = false;
            }
            if (selected != null && list.SelectedItem == null) CloseDetail();
            if (anchor != null && listScroll != null)
            {
                var ni = shown.IndexOf(anchor);
                if (ni >= 0)
                {
                    list.UpdateLayout();
                    listScroll.ScrollToVerticalOffset(Math.Max(0, ni - anchorRel));
                }
            }
        }
        else
        {
            InvalidateRows();
        }

        // 空状态
        if (shown.Count > 0)
        {
            emptyState.Visibility = Visibility.Collapsed;
        }
        else if (query.Length == 0)
        {
            ShowEmptyState();
        }
        else
        {
            emptyState.Visibility = Visibility.Visible;
            emptyWelcome.Visibility = Visibility.Collapsed;
            emptyMessage.Visibility = Visibility.Visible;
            emptyMessage.Text = searching ? "正在搜索…" : filterProvider == DownloadKey ? "没有下载地址" : filterProvider != null ? "这个网盘没有结果" : "没有找到「" + query + "」";
        }
    }

    private void ShowEmptyState()
    {
        emptyState.Visibility = Visibility.Visible;
        emptyWelcome.Visibility = Visibility.Visible;
        emptyMessage.Visibility = Visibility.Collapsed;
    }

    /// <summary>空状态下的最近搜索（标签形式，点击即搜）</summary>
    private async Task LoadEmptyStateHistory()
    {
        JArr hist;
        try
        {
            hist = await Core.CallArr("history.list", Json.O("limit", 10));
        }
        catch (CoreException)
        {
            return;
        }
        emptyRecent.Children.Clear();
        foreach (var h in hist.Objs().Take(10))
        {
            var kw = h.Str("keyword");
            if (kw.Length == 0) continue;
            var b = Ui.Styled(new ToggleButton(), Styles.Chip);
            b.Content = new TextBlock { Text = kw, MaxWidth = 200, TextTrimming = TextTrimming.CharacterEllipsis };
            b.Margin = new Thickness(4);
            b.Click += (_, _) =>
            {
                b.IsChecked = false;
                searchBox.Text = kw;
                searchBox.CaretIndex = kw.Length;
                StartSearch();
            };
            emptyRecent.Children.Add(b);
        }
    }

    // ======================= 资源操作 =======================

    public void CopyLink(Res r) => CopyText(r.CopyText);

    public void CopyText(string text)
    {
        ShowToast(Ui.Copy(text) ? "已复制" : "复制失败：剪贴板被其他程序占用");
    }

    public void ShowToast(string text)
    {
        toastText.Text = text;
        toastText.SetResourceReference(TextBlock.ForegroundProperty, Theme.K.Card);
        toast.Visibility = Visibility.Visible;
        toastTimer?.Stop();
        toastTimer = Ui.After(TimeSpan.FromSeconds(1.5), () => toast.Visibility = Visibility.Collapsed);
    }

    /// <summary>检测有效性（列表右键菜单与详情面板共用）；返回新状态</summary>
    public async Task<string?> CheckResource(Res r)
    {
        try
        {
            var res = await Core.CallObj("resource.check", Json.O("id", r.Id));
            r.HealthStatus = res.Str("health_status", r.HealthStatus);
            // 磁力：做种 / 下载中人数一起写回列表那一项
            if (res.IntOrNull("seeders") is { } seeders) r.Seeders = seeders;
            if (res.IntOrNull("leechers") is { } leechers) r.Leechers = leechers;
            InvalidateRows();
            if (ReferenceEquals(detail.Current, r)) detail.Refresh();
            return r.HealthStatus;
        }
        catch (CoreException e)
        {
            ShowToast(e.Message);
            return null;
        }
    }

    /// <summary>右键菜单的检测：结果用提示条告知</summary>
    private async Task CheckFromMenu(Res r)
    {
        var st = await CheckResource(r);
        if (st == null) return;
        if (r.Provider == "magnet") ShowToast(st == "UNKNOWN" ? "查不到做种人数" : r.SwarmText ?? "查不到做种人数");
        else ShowToast(st == "VALID" ? "链接有效" : st == "INVALID" ? "链接已失效" : "无法判断");
    }

    public void InvalidateRows()
    {
        foreach (var row in FindChildren<ResultRow>(list)) row.InvalidateVisual();
    }

    // ======================= 键盘、设置 =======================

    private void OnPreviewKeyDown(object sender, KeyEventArgs e)
    {
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (Ui.CtrlDown && (key == Key.F || key == Key.L))
        {
            searchBox.Focus();
            searchBox.SelectAll();
            e.Handled = true;
        }
        else if (Ui.CtrlDown && key == Key.OemComma)
        {
            OpenSettings(-1);
            e.Handled = true;
        }
        else if (key == Key.Escape)
        {
            if (historyPopup.IsOpen || failedPopup.IsOpen)
            {
                ClosePopups();
            }
            else if (searching)
            {
                CancelSearch(silent: false);
            }
            else if (searchBox.Text.Length > 0 || all.Count > 0)
            {
                ClearSearch();
                searchBox.Focus();
            }
            e.Handled = true;
        }
    }

    private void ClosePopups()
    {
        historyPopup.IsOpen = false;
        failedPopup.IsOpen = false;
    }

    /// <summary>打开设置窗口（page：0 通用 1 网络 2 频道 3 我的网盘 4 MCP 5 更新 6 关于；-1 保持上次）</summary>
    public void OpenSettings(int page)
    {
        ClosePopups();
        SettingsWindow.Open(this, page, () =>
        {
            // 设置窗口关闭后：网盘配置、检测设置可能变了，刷新详情
            if (detail.Current != null) detail.Refresh(reloadDrive: true);
            if (query.Length == 0) _ = RefreshIdleStatus();
        });
    }

    private void OnThemeChanged()
    {
        Theme.ApplyWindowFrame(this);
        InvalidateRows();
        detail.OnThemeChanged();
    }

    // ======================= 可视树工具 =======================

    public static T? FindAncestor<T>(DependencyObject? d) where T : DependencyObject
    {
        while (d != null)
        {
            if (d is T t) return t;
            d = d is Visual or System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(d) : LogicalTreeHelper.GetParent(d);
        }
        return null;
    }

    public static T? FindChild<T>(DependencyObject root) where T : DependencyObject
    {
        var n = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < n; i++)
        {
            var c = VisualTreeHelper.GetChild(root, i);
            if (c is T t) return t;
            if (FindChild<T>(c) is { } found) return found;
        }
        return null;
    }

    public static IEnumerable<T> FindChildren<T>(DependencyObject root) where T : DependencyObject
    {
        var n = VisualTreeHelper.GetChildrenCount(root);
        for (var i = 0; i < n; i++)
        {
            var c = VisualTreeHelper.GetChild(root, i);
            if (c is T t) yield return t;
            foreach (var x in FindChildren<T>(c)) yield return x;
        }
    }
}
