using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Threading;

namespace LemonTVs;

/// <summary>内核返回 ok=false 时抛出，Message 是内核给的中文错误</summary>
internal sealed class CoreException : Exception
{
    public CoreException(string message) : base(message) { }
}

/// <summary>
/// lemon_tvs_core.dll 的 C 接口（ffi/include/lemon_tvs.h，docs/api.md）。
/// 字符串一律 UTF-8：传入时手动编码成以 0 结尾的字节数组，返回的指针手动解码后用 ltv_free 释放。
/// </summary>
internal static class Native
{
    private const string Dll = "lemon_tvs_core.dll";

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate void EventCallback(IntPtr eventJson, IntPtr ctx);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    public static extern IntPtr ltv_init(byte[]? dataDir);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    public static extern IntPtr ltv_call(byte[] method, byte[]? paramsJson);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    public static extern void ltv_free(IntPtr s);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    public static extern void ltv_set_event_callback(EventCallback? cb, IntPtr ctx);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl, ExactSpelling = true)]
    public static extern IntPtr ltv_version();

    /// <summary>字符串 → 以 0 结尾的 UTF-8 字节</summary>
    public static byte[] Utf8Z(string s)
    {
        var n = Encoding.UTF8.GetByteCount(s);
        var b = new byte[n + 1];
        Encoding.UTF8.GetBytes(s, 0, s.Length, b, 0);
        return b;
    }

    /// <summary>以 0 结尾的 UTF-8 指针 → 字符串（不释放）</summary>
    public static unsafe string FromUtf8(IntPtr p)
    {
        if (p == IntPtr.Zero) return "";
        var bp = (byte*)p;
        var n = 0;
        while (bp[n] != 0) n++;
        return n == 0 ? "" : Encoding.UTF8.GetString(bp, n);
    }

    /// <summary>取内核返回的字符串并释放</summary>
    public static string TakeString(IntPtr p)
    {
        if (p == IntPtr.Zero) return "";
        try
        {
            return FromUtf8(p);
        }
        finally
        {
            ltv_free(p);
        }
    }
}

/// <summary>
/// 内核调用封装。所有方法都在后台线程执行（内核访问网络会阻塞），await 之后回到界面线程。
/// 事件在内核工作线程上到达：回调里先复制字符串，再 BeginInvoke 到界面线程分发。
/// </summary>
internal static class Core
{
    /// <summary>事件回调委托必须一直被引用，否则会被 GC 回收，内核再调用时崩溃</summary>
    private static Native.EventCallback? callback;
    private static Dispatcher? dispatcher;
    private static volatile bool ready;

    /// <summary>界面线程上触发：内核事件（type 为 search.batch / search.done / delivery.update / mcp.status）</summary>
    public static event Action<JObj>? Event;

    /// <summary>app.info（初始化时得到）</summary>
    public static JObj Info { get; private set; } = new();

    /// <summary>网盘 id → (名称, 全称, 颜色)</summary>
    public static readonly Dictionary<string, ProviderInfo> Providers = new(StringComparer.Ordinal);

    public static bool Ready => ready;

    /// <summary>初始化内核并注册事件回调（界面线程调用；ltv_init 只读本地数据库，很快）。失败返回中文错误。</summary>
    public static string? Init(Dispatcher d)
    {
        dispatcher = d;
        string raw;
        try
        {
            raw = Native.TakeString(Native.ltv_init(null));
        }
        catch (DllNotFoundException)
        {
            return "找不到内核 lemon_tvs_core.dll。请重新安装柠檬影视库。";
        }
        catch (EntryPointNotFoundException e)
        {
            return "内核 lemon_tvs_core.dll 版本不对：" + e.Message;
        }
        catch (BadImageFormatException)
        {
            return "内核 lemon_tvs_core.dll 与本程序的架构（x64 / ARM64）不一致。请下载与本机匹配的安装包。";
        }
        JObj? env;
        try
        {
            env = Json.Parse(raw) as JObj;
        }
        catch (Exception e)
        {
            return "内核返回的内容无法解析：" + e.Message;
        }
        if (env == null) return "内核没有返回内容";
        if (!env.Bool("ok")) return env.Str("error", "内核初始化失败");
        Info = env.Obj("result") ?? new JObj();
        foreach (var p in Info.Arr("providers").Objs())
        {
            var id = p.Str("id");
            if (id.Length > 0) Providers[id] = new ProviderInfo(id, p.Str("name", id), p.Str("full_name", id), p.Str("color", "#888888"));
        }
        callback = OnNativeEvent;
        Native.ltv_set_event_callback(callback, IntPtr.Zero);
        ready = true;
        return null;
    }

    /// <summary>退出前取消回调（内核线程此后不会再调进托管代码）</summary>
    public static void Shutdown()
    {
        if (!ready) return;
        ready = false;
        try
        {
            Native.ltv_set_event_callback(null, IntPtr.Zero);
        }
        catch { }
    }

    public static string Version()
    {
        try
        {
            return Native.FromUtf8(Native.ltv_version());
        }
        catch
        {
            return Info.Str("version");
        }
    }

    private static void OnNativeEvent(IntPtr json, IntPtr ctx)
    {
        // 内核工作线程：只复制字符串，绝不在这里调用内核或抛出异常
        try
        {
            if (!ready) return;
            var text = Native.FromUtf8(json);
            var d = dispatcher;
            if (d == null || d.HasShutdownStarted) return;
            d.BeginInvoke(DispatcherPriority.Normal, new Action(() => Dispatch(text)));
        }
        catch { }
    }

    private static void Dispatch(string text)
    {
        if (!ready) return;
        JObj? ev;
        try
        {
            ev = Json.Parse(text) as JObj;
        }
        catch
        {
            return;
        }
        if (ev == null) return;
        try
        {
            Event?.Invoke(ev);
        }
        catch (Exception e)
        {
            App.ReportError(e);
        }
    }

    /// <summary>同步调用（不要在界面线程上调用会访问网络的方法）。失败抛 CoreException。</summary>
    public static object? CallSync(string method, JObj? args = null)
    {
        if (!ready) throw new CoreException("内核还没有初始化");
        var m = Native.Utf8Z(method);
        var p = Native.Utf8Z(args == null ? "{}" : Json.Stringify(args));
        string raw;
        try
        {
            raw = Native.TakeString(Native.ltv_call(m, p));
        }
        catch (Exception e) when (e is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException)
        {
            throw new CoreException("内核不可用：" + e.Message);
        }
        object? parsed;
        try
        {
            parsed = Json.Parse(raw);
        }
        catch (Exception e)
        {
            throw new CoreException("内核返回的内容无法解析：" + e.Message);
        }
        if (parsed is not JObj env) throw new CoreException("内核没有返回内容");
        if (!env.Bool("ok")) throw new CoreException(env.Str("error", "未知错误"));
        return env["result"];
    }

    /// <summary>在后台线程调用内核；await 后回到调用方线程</summary>
    public static Task<object?> Call(string method, JObj? args = null) => Task.Run(() => CallSync(method, args));

    public static async Task<JObj> CallObj(string method, JObj? args = null) => await Call(method, args).ConfigureAwait(true) as JObj ?? new JObj();

    public static async Task<JArr> CallArr(string method, JObj? args = null) => await Call(method, args).ConfigureAwait(true) as JArr ?? new JArr();

    public static ProviderInfo Provider(string id) =>
        Providers.TryGetValue(id, out var p) ? p : new ProviderInfo(id, id.Length == 0 ? "未知" : id, id.Length == 0 ? "未知网盘" : id, "#888888");
}

internal sealed record ProviderInfo(string Id, string Name, string FullName, string Color);
