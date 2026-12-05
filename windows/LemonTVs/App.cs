using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Threading;
using Microsoft.Win32;

namespace LemonTVs;

internal sealed class App : Application
{
    private const string MutexName = "Local\\LemonTVs-UI";
    public const string WindowTitle = "柠檬影视库";
    private static Mutex? instanceMutex;
    private static readonly object LogLock = new();

    [STAThread]
    public static int Main(string[] args)
    {
        // 单实例：已经开着就把那个窗口调到前面（安装程序卸载时也用这个互斥量判断程序是否在运行）
        instanceMutex = new Mutex(true, MutexName, out var created);
        if (!created)
        {
            ActivateExisting();
            return 0;
        }
        var app = new App { ShutdownMode = ShutdownMode.OnMainWindowClose };
        var code = app.Run();
        GC.KeepAlive(instanceMutex);
        return code;
    }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        DispatcherUnhandledException += (_, ev) =>
        {
            ReportError(ev.Exception);
            ev.Handled = true;
        };
        AppDomain.CurrentDomain.UnhandledException += (_, ev) => Log("未处理的异常：" + ev.ExceptionObject);
        TaskScheduler.UnobservedTaskException += (_, ev) =>
        {
            Log("未观察的任务异常：" + ev.Exception);
            ev.SetObserved();
        };

        Theme.Apply(force: true);
        Styles.Install(this);
        SystemEvents.UserPreferenceChanged += OnUserPreferenceChanged;

        var err = Core.Init(Dispatcher);
        if (err != null)
        {
            MessageBox.Show(err, WindowTitle, MessageBoxButton.OK, MessageBoxImage.Error);
            Shutdown(1);
            return;
        }
        var w = new MainWindow();
        MainWindow = w;
        w.Show();
        // 启动顺序（docs/api.md）：ltv_init → 注册事件回调 → mcp.autostart → update.autostart
        _ = Autostart(w);
    }

    private static async Task Autostart(global::LemonTVs.MainWindow w)
    {
        try
        {
            await Core.Call("mcp.autostart").ConfigureAwait(true);
        }
        catch (Exception e)
        {
            Log("MCP 自动启动失败：" + e.Message);
        }
        try
        {
            // 启动后与之后每天自动检查一次更新（设置里可关）；结果里带着上次更新失败的原因
            var st = await Core.CallObj("update.autostart").ConfigureAwait(true);
            w.OnUpdateStatus(st);
        }
        catch (Exception e)
        {
            Log("自动检查更新启动失败：" + e.Message);
        }
    }

    /// <summary>update.install 返回 quit：替换程序在等本进程退出，立即退出（不能被任何窗口拦住）</summary>
    public static void QuitForUpdate()
    {
        try
        {
            Core.Shutdown();
            Current?.Shutdown(0);
        }
        catch (Exception e)
        {
            Log("退出失败：" + e.Message);
        }
        // Shutdown 是异步的（等消息循环结束），保险起见稍后强制结束进程
        var t = new Thread(() =>
        {
            Thread.Sleep(1500);
            Environment.Exit(0);
        }) { IsBackground = true };
        t.Start();
    }

    protected override void OnExit(ExitEventArgs e)
    {
        SystemEvents.UserPreferenceChanged -= OnUserPreferenceChanged;
        Core.Shutdown();
        base.OnExit(e);
    }

    private void OnUserPreferenceChanged(object sender, UserPreferenceChangedEventArgs e)
    {
        // 系统事件在专用线程上到达；浅色 / 深色切换属于 General 类
        if (e.Category != UserPreferenceCategory.General && e.Category != UserPreferenceCategory.Color && e.Category != UserPreferenceCategory.VisualStyle) return;
        Dispatcher.BeginInvoke(DispatcherPriority.Background, new Action(() =>
        {
            Theme.Apply();
            foreach (Window w in Windows) Theme.ApplyWindowFrame(w);
        }));
    }

    // ---------- 错误与日志 ----------

    public static void ReportError(Exception e)
    {
        Log("界面异常：" + e);
    }

    /// <summary>写到数据目录的 ui.log（超过 1 MB 从头写）</summary>
    public static void Log(string line)
    {
        try
        {
            var dir = Core.Info.Str("data_dir");
            if (dir.Length == 0)
            {
                var appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
                dir = Path.Combine(appData, "LemonTVs");
            }
            Directory.CreateDirectory(dir);
            var path = Path.Combine(dir, "ui.log");
            lock (LogLock)
            {
                var fi = new FileInfo(path);
                if (fi.Exists && fi.Length > 1024 * 1024) fi.Delete();
                File.AppendAllText(path, DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss ") + line + Environment.NewLine, Encoding.UTF8);
            }
        }
        catch { }
    }

    // ---------- 单实例 ----------

    private static void ActivateExisting()
    {
        try
        {
            var h = FindWindow(null, WindowTitle);
            if (h == IntPtr.Zero) return;
            if (IsIconic(h)) ShowWindow(h, 9 /* SW_RESTORE */);
            SetForegroundWindow(h);
        }
        catch { }
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindow(string? cls, string title);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr h);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShowWindow(IntPtr h, int cmd);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsIconic(IntPtr h);
}
