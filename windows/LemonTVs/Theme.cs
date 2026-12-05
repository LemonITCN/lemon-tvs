using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Microsoft.Win32;

namespace LemonTVs;

/// <summary>
/// 配色（docs/design.md「品牌与颜色」）：浅色 / 深色跟随系统（注册表 AppsUseLightTheme）。
/// 控件用 SetResourceReference 绑定资源键，换主题时只替换资源里的画刷；自绘部分读这里的颜色并订阅 Changed。
/// </summary>
internal static class Theme
{
    public static class K
    {
        public const string Window = "ltv.window", Card = "ltv.card", Line = "ltv.line", Text = "ltv.text", Text2 = "ltv.text2",
            Primary = "ltv.primary", PrimaryText = "ltv.primaryText", Accent = "ltv.accent", HighlightBg = "ltv.highlightBg",
            Danger = "ltv.danger", Selected = "ltv.selected", Hover = "ltv.hover", Pressed = "ltv.pressed", Input = "ltv.input",
            InputBorder = "ltv.inputBorder", ScrollThumb = "ltv.scrollThumb", UiFont = "ltv.uiFont", MonoFont = "ltv.monoFont", IconFont = "ltv.iconFont";
    }

    public static event Action? Changed;
    public static bool Dark { get; private set; }

    public static Color Window, Card, Line, Text, Text2, Primary, PrimaryText, Accent, HighlightBg, Danger, Selected, Hover, Pressed, Input, InputBorder;

    public static readonly FontFamily UiFont = new("Segoe UI, Microsoft YaHei UI, Microsoft YaHei");
    public static readonly FontFamily MonoFont = new("Cascadia Mono, Consolas, Microsoft YaHei UI");
    /// <summary>系统图标字体：Windows 11 的 Segoe Fluent Icons，Windows 10 的 Segoe MDL2 Assets（码位相同）</summary>
    public static readonly FontFamily IconFont = new("Segoe Fluent Icons, Segoe MDL2 Assets");
    public const double FontSize = 13;

    public static bool SystemIsDark()
    {
        try
        {
            using var k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            if (k?.GetValue("AppsUseLightTheme") is int v) return v == 0;
        }
        catch { }
        return false;
    }

    /// <summary>按系统设置应用一次；主题没变时什么也不做（force 为真时总是应用）</summary>
    public static void Apply(bool force = false)
    {
        var dark = SystemIsDark();
        if (!force && dark == Dark) return;
        Dark = dark;
        Color P(string light, string darkHex) => Parse(dark ? darkHex : light);
        Window = P("#F8FAF3", "#15181A");
        Card = P("#FFFFFF", "#1E2225");
        Line = P("#E6EAE0", "#2C3134");
        Text = P("#1F2A20", "#ECEFE8");
        Text2 = P("#6B766C", "#9AA39B");
        Primary = Parse("#FFE73C");
        PrimaryText = Parse("#23341E");
        Accent = P("#286C2D", "#7BE36F");
        HighlightBg = P("#FFF6B8", "#4A4520");
        Danger = P("#D64545", "#FF7B7B");
        Selected = P("#FFF8CC", "#3A3820");
        Hover = WithAlpha(Text, dark ? 0.07 : 0.05);
        Pressed = WithAlpha(Text, dark ? 0.12 : 0.09);
        Input = P("#FFFFFF", "#1A1D20");
        InputBorder = P("#D5DACF", "#3A4044");
        UpdateResources();
        Changed?.Invoke();
    }

    private static void UpdateResources()
    {
        var app = Application.Current;
        if (app == null) return;
        var r = app.Resources;
        void S(string k, Color c) => r[k] = Brush(c);
        S(K.Window, Window);
        S(K.Card, Card);
        S(K.Line, Line);
        S(K.Text, Text);
        S(K.Text2, Text2);
        S(K.Primary, Primary);
        S(K.PrimaryText, PrimaryText);
        S(K.Accent, Accent);
        S(K.HighlightBg, HighlightBg);
        S(K.Danger, Danger);
        S(K.Selected, Selected);
        S(K.Hover, Hover);
        S(K.Pressed, Pressed);
        S(K.Input, Input);
        S(K.InputBorder, InputBorder);
        S(K.ScrollThumb, WithAlpha(Text, Dark ? 0.25 : 0.25));
        r[K.UiFont] = UiFont;
        r[K.MonoFont] = MonoFont;
        r[K.IconFont] = IconFont;
    }

    // ---------- 颜色工具 ----------

    private static readonly Dictionary<Color, SolidColorBrush> Brushes = new();

    public static SolidColorBrush Brush(Color c)
    {
        if (Brushes.TryGetValue(c, out var b)) return b;
        b = new SolidColorBrush(c);
        b.Freeze();
        if (Brushes.Count > 512) Brushes.Clear();
        Brushes[c] = b;
        return b;
    }

    public static Color Parse(string? s)
    {
        if (string.IsNullOrEmpty(s)) return Colors.Gray;
        var h = s!.Trim().TrimStart('#');
        try
        {
            if (h.Length == 6)
            {
                var v = Convert.ToUInt32(h, 16);
                return Color.FromRgb((byte)(v >> 16), (byte)(v >> 8 & 0xff), (byte)(v & 0xff));
            }
        }
        catch { }
        return Colors.Gray;
    }

    public static Color WithAlpha(Color c, double a) => Color.FromArgb((byte)Math.Round(255 * Math.Max(0, Math.Min(1, a))), c.R, c.G, c.B);

    // ---------- 窗口外框：深色标题栏、Windows 11 圆角 ----------

    public static void ApplyWindowFrame(System.Windows.Window w)
    {
        try
        {
            var hwnd = new WindowInteropHelper(w).Handle;
            if (hwnd == IntPtr.Zero) return;
            var dark = Dark ? 1 : 0;
            // DWMWA_USE_IMMERSIVE_DARK_MODE：Windows 10 20H1 起是 20，1809 / 1903 是 19
            if (DwmSetWindowAttribute(hwnd, 20, ref dark, sizeof(int)) != 0) DwmSetWindowAttribute(hwnd, 19, ref dark, sizeof(int));
        }
        catch { }
    }

    [DllImport("dwmapi.dll", PreserveSig = true)]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    // ---------- 图标与标志图（编进程序集的资源；缺失时返回 null） ----------

    public static ImageSource? LoadImage(string name, int decodeWidth = 0)
    {
        try
        {
            using var s = typeof(Theme).Assembly.GetManifestResourceStream(name);
            if (s == null) return null;
            if (name.EndsWith(".ico", StringComparison.OrdinalIgnoreCase))
            {
                var dec = new IconBitmapDecoder(s, BitmapCreateOptions.None, BitmapCacheOption.OnLoad);
                // 选最大的一帧（标题栏、任务栏由系统缩放）
                BitmapFrame? best = null;
                foreach (var f in dec.Frames)
                    if (best == null || f.PixelWidth > best.PixelWidth) best = f;
                best?.Freeze();
                return best;
            }
            var bmp = new BitmapImage();
            bmp.BeginInit();
            bmp.CacheOption = BitmapCacheOption.OnLoad;
            bmp.StreamSource = s;
            if (decodeWidth > 0) bmp.DecodePixelWidth = decodeWidth;
            bmp.EndInit();
            bmp.Freeze();
            return bmp;
        }
        catch
        {
            return null;
        }
    }

    private static ImageSource? appIcon;
    private static bool appIconLoaded;

    public static ImageSource? AppIcon
    {
        get
        {
            if (!appIconLoaded)
            {
                appIconLoaded = true;
                appIcon = LoadImage("LemonTVs.ico");
            }
            return appIcon;
        }
    }
}

/// <summary>Segoe Fluent Icons / Segoe MDL2 Assets 码位</summary>
internal static class Icons
{
    public const string Search = "", Settings = "", Copy = "", OpenInBrowser = "", Refresh = "", Sync = "",
        Delete = "", Close = "", Info = "", Warning = "", Check = "", Link = "", Folder = "",
        Globe = "", Network = "", List = "", Cloud = "", Code = "", History = "", View = "",
        Hide = "", Add = "", ChevronDown = "", ChevronUp = "", Message = "", Shield = "", Upload = "",
        Download = "\uE896", Update = "\uE777";
}
