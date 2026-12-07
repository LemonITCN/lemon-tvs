using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using System.Windows.Threading;

namespace LemonTVs;

/// <summary>界面构建小工具（全部在界面线程使用）</summary>
internal static class Ui
{
    public static TextBlock Text(string text, double size = Theme.FontSize, string brush = Theme.K.Text, FontWeight? weight = null)
    {
        var t = new TextBlock { Text = text, FontSize = size, FontWeight = weight ?? FontWeights.Normal, VerticalAlignment = VerticalAlignment.Center };
        t.SetResourceReference(TextBlock.ForegroundProperty, brush);
        return t;
    }

    public static TextBlock Icon(string glyph, double size = 14, string brush = Theme.K.Text2)
    {
        var t = new TextBlock
        {
            Text = glyph,
            FontFamily = Theme.IconFont,
            FontSize = size,
            VerticalAlignment = VerticalAlignment.Center,
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        t.SetResourceReference(TextBlock.ForegroundProperty, brush);
        return t;
    }

    public static T Styled<T>(T e, string styleKey) where T : FrameworkElement
    {
        e.SetResourceReference(FrameworkElement.StyleProperty, styleKey);
        return e;
    }

    /// <summary>普通按钮（可带图标）</summary>
    public static Button Button(string text, Action onClick, string? glyph = null, bool primary = false, string? tip = null)
    {
        var b = Styled(new Button(), primary ? Styles.PrimaryButton : Styles.Button);
        b.Content = glyph == null ? text : IconText(glyph, text);
        if (tip != null) b.ToolTip = tip;
        b.Click += (_, _) => onClick();
        return b;
    }

    public static StackPanel IconText(string glyph, string text)
    {
        var sp = new StackPanel { Orientation = Orientation.Horizontal };
        var ic = new TextBlock { Text = glyph, FontFamily = Theme.IconFont, FontSize = 13, VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 1, 7, 0) };
        ic.SetBinding(TextBlock.ForegroundProperty, new System.Windows.Data.Binding("Foreground") { RelativeSource = new System.Windows.Data.RelativeSource(System.Windows.Data.RelativeSourceMode.FindAncestor, typeof(ButtonBase), 1) });
        sp.Children.Add(ic);
        sp.Children.Add(new TextBlock { Text = text, VerticalAlignment = VerticalAlignment.Center });
        return sp;
    }

    /// <summary>只有图标的按钮（说明放悬停提示）</summary>
    public static Button IconButton(string glyph, string tip, Action onClick, double size = 32)
    {
        var b = Styled(new Button(), Styles.IconButton);
        b.Content = glyph;
        b.ToolTip = tip;
        b.Width = size;
        b.Height = size;
        AutomationName(b, tip);
        b.Click += (_, _) => onClick();
        return b;
    }

    public static Button Link(string text, Action onClick, double size = Theme.FontSize)
    {
        var b = Styled(new Button(), Styles.LinkButton);
        b.Content = new TextBlock { Text = text, FontSize = size, TextTrimming = TextTrimming.CharacterEllipsis };
        b.Click += (_, _) => onClick();
        return b;
    }

    public static void AutomationName(DependencyObject d, string name) => System.Windows.Automation.AutomationProperties.SetName(d, name);

    public static Border Card(UIElement child, Thickness? padding = null)
    {
        var b = new Border { CornerRadius = new CornerRadius(12), BorderThickness = new Thickness(1), Padding = padding ?? new Thickness(14), Child = child };
        b.SetResourceReference(Border.BackgroundProperty, Theme.K.Card);
        b.SetResourceReference(Border.BorderBrushProperty, Theme.K.Line);
        return b;
    }

    public static Border HLine()
    {
        var b = new Border { Height = 1 };
        b.SetResourceReference(Border.BackgroundProperty, Theme.K.Line);
        return b;
    }

    public static Ellipse Dot(string color, double size = 8) =>
        new() { Width = size, Height = size, Fill = Theme.Brush(Theme.Parse(color)), VerticalAlignment = VerticalAlignment.Center };

    /// <summary>状态标签：有效=绿、失效=红；未检测返回 null</summary>
    /// <summary>状态标签；swarm 为磁力的做种文字（「做种 N」/「无人做种」），有时代替有效 / 失效</summary>
    public static Border? StatusTag(string status, string? swarm = null)
    {
        string text, key;
        switch (status)
        {
            case "VALID": text = "有效"; key = Theme.K.Accent; break;
            case "INVALID": text = "失效"; key = Theme.K.Danger; break;
            default:
                if (swarm == null) return null;
                text = ""; key = Theme.K.Accent; break;
        }
        if (swarm != null) text = swarm;
        var t = new TextBlock { Text = text, FontSize = 11.5 };
        t.SetResourceReference(TextBlock.ForegroundProperty, key);
        var b = new Border { CornerRadius = new CornerRadius(4), BorderThickness = new Thickness(1), Padding = new Thickness(5, 0, 5, 1), Child = t, VerticalAlignment = VerticalAlignment.Center };
        b.SetResourceReference(Border.BorderBrushProperty, key);
        return b;
    }

    /// <summary>给输入框加占位文字（输入框为空时显示）</summary>
    public static Grid WithHint(TextBox box, string hint, out TextBlock hintBlock)
    {
        var g = new Grid();
        var h = new TextBlock { Text = hint, IsHitTestVisible = false, Margin = new Thickness(9, 0, 9, 0), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis, FontSize = box.FontSize > 0 ? box.FontSize : Theme.FontSize };
        h.SetResourceReference(TextBlock.ForegroundProperty, Theme.K.Text2);
        g.Children.Add(box);
        g.Children.Add(h);
        void Sync() => h.Visibility = box.Text.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        box.TextChanged += (_, _) => Sync();
        Sync();
        hintBlock = h;
        return g;
    }

    public static Grid WithHint(TextBox box, string hint) => WithHint(box, hint, out _);

    public static Grid WithHint(PasswordBox box, string hint, out TextBlock hintBlock)
    {
        var g = new Grid();
        var h = new TextBlock { Text = hint, IsHitTestVisible = false, Margin = new Thickness(9, 0, 9, 0), VerticalAlignment = VerticalAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis };
        h.SetResourceReference(TextBlock.ForegroundProperty, Theme.K.Text2);
        g.Children.Add(box);
        g.Children.Add(h);
        void Sync() => h.Visibility = box.Password.Length == 0 ? Visibility.Visible : Visibility.Collapsed;
        box.PasswordChanged += (_, _) => Sync();
        Sync();
        hintBlock = h;
        return g;
    }

    /// <summary>只读可选中的文字（标题、链接、原文）</summary>
    public static TextBox ReadOnlyText(string text, bool wrap = true, bool mono = false, double size = Theme.FontSize)
    {
        var t = new TextBox
        {
            Text = text,
            IsReadOnly = true,
            IsReadOnlyCaretVisible = false,
            BorderThickness = new Thickness(0),
            Background = Brushes.Transparent,
            Padding = new Thickness(0),
            MinHeight = 0,
            FontSize = size,
            TextWrapping = wrap ? TextWrapping.Wrap : TextWrapping.NoWrap,
            VerticalContentAlignment = VerticalAlignment.Top,
        };
        if (mono) t.FontFamily = Theme.MonoFont;
        // 只读文本框内部的滚动区域会吞掉滚轮：转交给外层（详情面板、设置页可以继续滚动）
        t.PreviewMouseWheel += (_, e) =>
        {
            if (e.Handled) return;
            e.Handled = true;
            var forward = new MouseWheelEventArgs(e.MouseDevice, e.Timestamp, e.Delta) { RoutedEvent = UIElement.MouseWheelEvent, Source = t };
            (VisualTreeHelper.GetParent(t) as UIElement)?.RaiseEvent(forward);
        };
        return t;
    }

    public static ColumnDefinition Col(double w) => new() { Width = double.IsNaN(w) ? GridLength.Auto : w < 0 ? new GridLength(-w, GridUnitType.Star) : new GridLength(w) };
    public static RowDefinition Row(double h) => new() { Height = double.IsNaN(h) ? GridLength.Auto : h < 0 ? new GridLength(-h, GridUnitType.Star) : new GridLength(h) };
    public const double Auto = double.NaN;

    public static T At<T>(T e, int row, int col = 0, int colSpan = 1) where T : UIElement
    {
        Grid.SetRow(e, row);
        Grid.SetColumn(e, col);
        if (colSpan > 1) Grid.SetColumnSpan(e, colSpan);
        return e;
    }

    public static StackPanel HStack(params UIElement[] items)
    {
        var sp = new StackPanel { Orientation = Orientation.Horizontal };
        foreach (var i in items) sp.Children.Add(i);
        return sp;
    }

    public static T Margin<T>(T e, double l, double t, double r, double b) where T : FrameworkElement
    {
        e.Margin = new Thickness(l, t, r, b);
        return e;
    }

    // ---------- 转圈（只在需要时转，停止即释放动画） ----------

    public static TextBlock Spinner(double size = 13)
    {
        var t = Icon(Icons.Sync, size, Theme.K.Text2);
        t.RenderTransformOrigin = new Point(0.5, 0.5);
        t.RenderTransform = new RotateTransform();
        t.Visibility = Visibility.Collapsed;
        return t;
    }

    public static void Spin(TextBlock spinner, bool on)
    {
        if (spinner.RenderTransform is not RotateTransform rt || rt.IsFrozen)
        {
            rt = new RotateTransform();
            spinner.RenderTransform = rt;
        }
        if (on)
        {
            spinner.Visibility = Visibility.Visible;
            var a = new DoubleAnimation(0, 360, new Duration(TimeSpan.FromSeconds(1))) { RepeatBehavior = RepeatBehavior.Forever };
            Timeline.SetDesiredFrameRate(a, 30);
            rt.BeginAnimation(RotateTransform.AngleProperty, a);
        }
        else
        {
            rt.BeginAnimation(RotateTransform.AngleProperty, null);
            spinner.Visibility = Visibility.Collapsed;
        }
    }

    // ---------- 系统 ----------

    /// <summary>复制到剪贴板（剪贴板被别的程序占用时重试几次）</summary>
    public static bool Copy(string text)
    {
        if (string.IsNullOrEmpty(text)) return false;
        for (var i = 0; i < 5; i++)
        {
            try
            {
                Clipboard.SetDataObject(text, true);
                return true;
            }
            catch (COMException)
            {
                Thread.Sleep(40);
            }
            catch (ExternalException)
            {
                Thread.Sleep(40);
            }
        }
        return false;
    }

    /// <summary>系统浏览器打开（只放行网址、磁力与 ED2K 链接）</summary>
    public static void OpenUrl(string url)
    {
        url = url.Trim();
        if (url.Length == 0) return;
        var ok = url.StartsWith("http://", StringComparison.OrdinalIgnoreCase) || url.StartsWith("https://", StringComparison.OrdinalIgnoreCase)
                 || url.StartsWith("magnet:", StringComparison.OrdinalIgnoreCase) || url.StartsWith("ed2k://", StringComparison.OrdinalIgnoreCase);
        if (!ok) return;
        try
        {
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true })?.Dispose();
        }
        catch (Exception e)
        {
            App.Log("打开链接失败：" + e.Message);
        }
    }

    /// <summary>在资源管理器中显示文件夹</summary>
    public static void RevealFolder(string dir)
    {
        if (string.IsNullOrEmpty(dir)) return;
        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", "\"" + dir + "\"") { UseShellExecute = true })?.Dispose();
        }
        catch (Exception e)
        {
            App.Log("打开文件夹失败：" + e.Message);
        }
    }

    /// <summary>延迟执行一次（界面线程）</summary>
    public static DispatcherTimer After(TimeSpan delay, Action a)
    {
        var t = new DispatcherTimer { Interval = delay };
        t.Tick += (_, _) =>
        {
            t.Stop();
            a();
        };
        t.Start();
        return t;
    }

    public static bool CtrlDown => (Keyboard.Modifiers & ModifierKeys.Control) == ModifierKeys.Control;
}
