using System.Globalization;

namespace LemonTVs;

/// <summary>搜索结果 / 资源详情（docs/api.md 的 Resource）</summary>
internal sealed class Res
{
    public string Id = "", Title = "", Note = "", Url = "", Password = "", Provider = "", ShareId = "", Source = "", SourceUrl = "";
    public string UpdatedAt = "", HealthStatus = "UNKNOWN";
    /// <summary>资源大小（种子站给的，如「1.75 GB」），可能为空</summary>
    public string Size = "";
    /// <summary>磁力做种 / 下载中人数（null 表示没查到）</summary>
    public int? Seeders, Leechers;

    /// <summary>「下载」分区的资源（磁力 / ED2K），不是网盘</summary>
    public static bool IsDownloadProvider(string provider) => provider is "magnet" or "ed2k";

    public bool IsDownload => IsDownloadProvider(Provider);

    /// <summary>状态标签文字：磁力显示做种人数；其他资源为 null（按有效 / 失效显示）</summary>
    public string? SwarmText
    {
        get
        {
            if (Provider != "magnet") return null;
            if (HealthStatus == "INVALID") return "无人做种";
            return Seeders is { } s ? "做种 " + s : null;
        }
    }

    public static Res? From(JObj? o)
    {
        if (o == null) return null;
        var id = o.Str("id");
        if (id.Length == 0) return null;
        return new Res
        {
            Id = id,
            Title = o.Str("title"),
            Note = o.Str("note"),
            Url = o.Str("url"),
            Password = o.Str("password"),
            Provider = o.Str("provider"),
            ShareId = o.Str("share_id"),
            Source = o.Str("source"),
            SourceUrl = o.Str("source_url"),
            UpdatedAt = o.Str("updated_at"),
            HealthStatus = o.Str("health_status", "UNKNOWN"),
            Size = o.Str("size"),
            Seeders = o.IntOrNull("seeders"),
            Leechers = o.IntOrNull("leechers"),
        };
    }

    /// <summary>后到的批次覆盖先到的（保持同一个对象，列表选中不丢）</summary>
    public void CopyFrom(Res o)
    {
        Title = o.Title;
        Note = o.Note;
        Url = o.Url;
        Password = o.Password;
        Provider = o.Provider;
        ShareId = o.ShareId;
        Source = o.Source;
        SourceUrl = o.SourceUrl;
        UpdatedAt = o.UpdatedAt;
        if (o.Size.Length > 0) Size = o.Size;
        if (o.Seeders != null) Seeders = o.Seeders;
        if (o.Leechers != null) Leechers = o.Leechers;
        // 已检测过的状态不被「未检测」覆盖
        if (o.HealthStatus != "UNKNOWN" || HealthStatus.Length == 0) HealthStatus = o.HealthStatus;
    }

    /// <summary>复制到剪贴板的文字：只要完整地址（提取码已由内核写进支持的网盘地址）</summary>
    public string CopyText => Fmt.LinkText(Url, Password);

    /// <summary>来源显示：tg:xxx → @xxx，local → 本地索引</summary>
    public string SourceLabel => Fmt.Source(Source);
}

/// <summary>转存记录（docs/api.md 的 Delivery）</summary>
internal sealed class Delivery
{
    public string Id = "", ResourceId = "", Status = "", Url = "", Password = "", Message = "", CreatedAt = "";

    public static Delivery? From(JObj? o)
    {
        if (o == null || o.Str("id").Length == 0) return null;
        return new Delivery
        {
            Id = o.Str("id"),
            ResourceId = o.Str("resource_id"),
            Status = o.Str("status"),
            Url = o.Str("url"),
            Password = o.Str("password"),
            Message = o.Str("message"),
            CreatedAt = o.Str("created_at"),
        };
    }
}

internal static class Fmt
{
    public static string LinkText(string url, string password) => url; // 只复制完整地址，提取码已写进地址

    public static string Source(string source)
    {
        if (source == "local") return "本地索引";
        if (source.StartsWith("tg:", StringComparison.Ordinal)) return "@" + source.Substring(3);
        if (source.StartsWith("site:", StringComparison.Ordinal)) return source.Substring(5);
        return source;
    }

    public static DateTime? ParseTime(string? iso)
    {
        if (string.IsNullOrEmpty(iso)) return null;
        if (DateTime.TryParse(iso, CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var t))
            return t.Kind == DateTimeKind.Unspecified ? t : t.ToLocalTime();
        return null;
    }

    /// <summary>更新日期：今年 MM-dd，往年 yyyy-MM-dd</summary>
    public static string Date(string? iso)
    {
        if (ParseTime(iso) is not { } t) return "";
        return t.Year == DateTime.Now.Year ? t.ToString("MM-dd", CultureInfo.InvariantCulture) : t.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
    }

    /// <summary>时间：今年 MM-dd HH:mm，往年 yyyy-MM-dd HH:mm</summary>
    public static string DateTimeShort(string? iso)
    {
        if (ParseTime(iso) is not { } t) return "";
        return t.ToString(t.Year == DateTime.Now.Year ? "MM-dd HH:mm" : "yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture);
    }

    public static string Count(long n) => n.ToString("N0", CultureInfo.InvariantCulture);
}
