using System.Collections;
using System.Globalization;
using System.Text;

namespace LemonTVs;

/// <summary>
/// JSON 对象。值只有六种：null、bool、double、string、JObj、JArr。
/// 取值一律带默认值，缺字段、类型不符都不抛异常（内核比界面新时可能多出字段）。
/// </summary>
internal sealed class JObj : IEnumerable<KeyValuePair<string, object?>>
{
    private readonly List<string> keys = new();
    private readonly Dictionary<string, object?> map = new(StringComparer.Ordinal);

    public object? this[string k]
    {
        get => map.TryGetValue(k, out var v) ? v : null;
        set
        {
            if (!map.ContainsKey(k)) keys.Add(k);
            map[k] = value;
        }
    }

    public bool Has(string k) => map.ContainsKey(k);

    public string Str(string k, string def = "") => this[k] switch
    {
        string s => s,
        double d => d.ToString(CultureInfo.InvariantCulture),
        bool b => b ? "true" : "false",
        _ => def,
    };

    /// <summary>字符串；null 或缺失时为 null</summary>
    public string? StrOrNull(string k) => this[k] as string;

    public long Long(string k, long def = 0) => this[k] is double d ? (long)Math.Round(d) : def;
    /// <summary>整数；null 或缺失时为 null</summary>
    public int? IntOrNull(string k) => this[k] is double d ? (int?)(int)Math.Round(d) : null;
    public bool Bool(string k, bool def = false) => this[k] is bool b ? b : def;
    public JObj? Obj(string k) => this[k] as JObj;
    public JArr Arr(string k) => this[k] as JArr ?? new JArr();

    public IEnumerator<KeyValuePair<string, object?>> GetEnumerator()
    {
        foreach (var k in keys) yield return new KeyValuePair<string, object?>(k, map[k]);
    }

    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();

    public override string ToString() => Json.Stringify(this);
}

internal sealed class JArr : List<object?>
{
    public IEnumerable<JObj> Objs() => this.OfType<JObj>();
    public override string ToString() => Json.Stringify(this);
}

internal static class Json
{
    /// <summary>快速构造对象：Json.O("id", x, "enabled", true)</summary>
    public static JObj O(params object?[] kv)
    {
        var o = new JObj();
        for (var i = 0; i + 1 < kv.Length; i += 2) o[(string)kv[i]!] = Normalize(kv[i + 1]);
        return o;
    }

    private static object? Normalize(object? v) => v switch
    {
        null => null,
        string or bool or double or JObj or JArr => v,
        int i => (double)i,
        long l => (double)l,
        _ => v.ToString(),
    };

    // ---------- 生成 ----------

    public static string Stringify(object? v)
    {
        var sb = new StringBuilder();
        Write(sb, v);
        return sb.ToString();
    }

    private static void Write(StringBuilder sb, object? v)
    {
        switch (v)
        {
            case null: sb.Append("null"); break;
            case bool b: sb.Append(b ? "true" : "false"); break;
            case double d:
                if (double.IsNaN(d) || double.IsInfinity(d)) sb.Append("null");
                else if (d == Math.Floor(d) && Math.Abs(d) < 9e15) sb.Append(((long)d).ToString(CultureInfo.InvariantCulture));
                else sb.Append(d.ToString("R", CultureInfo.InvariantCulture));
                break;
            case int i: sb.Append(i.ToString(CultureInfo.InvariantCulture)); break;
            case long l: sb.Append(l.ToString(CultureInfo.InvariantCulture)); break;
            case string s: WriteString(sb, s); break;
            case JObj o:
                sb.Append('{');
                var first = true;
                foreach (var kv in o)
                {
                    if (!first) sb.Append(',');
                    first = false;
                    WriteString(sb, kv.Key);
                    sb.Append(':');
                    Write(sb, kv.Value);
                }
                sb.Append('}');
                break;
            case JArr a:
                sb.Append('[');
                for (var i = 0; i < a.Count; i++)
                {
                    if (i > 0) sb.Append(',');
                    Write(sb, a[i]);
                }
                sb.Append(']');
                break;
            default: WriteString(sb, v.ToString() ?? ""); break;
        }
    }

    private static void WriteString(StringBuilder sb, string s)
    {
        sb.Append('"');
        foreach (var c in s)
        {
            switch (c)
            {
                case '"': sb.Append("\\\""); break;
                case '\\': sb.Append("\\\\"); break;
                case '\n': sb.Append("\\n"); break;
                case '\r': sb.Append("\\r"); break;
                case '\t': sb.Append("\\t"); break;
                default:
                    if (c < 0x20) sb.Append("\\u").Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
                    else sb.Append(c);
                    break;
            }
        }
        sb.Append('"');
    }

    // ---------- 解析 ----------

    public static object? Parse(string s)
    {
        var i = 0;
        var v = ParseValue(s, ref i);
        SkipWs(s, ref i);
        if (i != s.Length) throw new FormatException("JSON 末尾有多余内容");
        return v;
    }

    private static void SkipWs(string s, ref int i)
    {
        while (i < s.Length && (s[i] == ' ' || s[i] == '\t' || s[i] == '\n' || s[i] == '\r')) i++;
    }

    private static object? ParseValue(string s, ref int i)
    {
        SkipWs(s, ref i);
        if (i >= s.Length) throw new FormatException("JSON 不完整");
        var c = s[i];
        switch (c)
        {
            case '{':
            {
                i++;
                var o = new JObj();
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == '}') { i++; return o; }
                while (true)
                {
                    SkipWs(s, ref i);
                    if (i >= s.Length || s[i] != '"') throw new FormatException("JSON 对象键不是字符串");
                    var k = ParseString(s, ref i);
                    SkipWs(s, ref i);
                    if (i >= s.Length || s[i] != ':') throw new FormatException("JSON 缺少冒号");
                    i++;
                    o[k] = ParseValue(s, ref i);
                    SkipWs(s, ref i);
                    if (i >= s.Length) throw new FormatException("JSON 不完整");
                    if (s[i] == ',') { i++; continue; }
                    if (s[i] == '}') { i++; return o; }
                    throw new FormatException("JSON 对象格式不对");
                }
            }
            case '[':
            {
                i++;
                var a = new JArr();
                SkipWs(s, ref i);
                if (i < s.Length && s[i] == ']') { i++; return a; }
                while (true)
                {
                    a.Add(ParseValue(s, ref i));
                    SkipWs(s, ref i);
                    if (i >= s.Length) throw new FormatException("JSON 不完整");
                    if (s[i] == ',') { i++; continue; }
                    if (s[i] == ']') { i++; return a; }
                    throw new FormatException("JSON 数组格式不对");
                }
            }
            case '"':
                return ParseString(s, ref i);
            case 't':
                Expect(s, ref i, "true");
                return true;
            case 'f':
                Expect(s, ref i, "false");
                return false;
            case 'n':
                Expect(s, ref i, "null");
                return null;
            default:
            {
                var start = i;
                while (i < s.Length && "+-0123456789.eE".IndexOf(s[i]) >= 0) i++;
                if (i == start) throw new FormatException("JSON 有无法识别的字符");
                return double.Parse(s.Substring(start, i - start), NumberStyles.Float, CultureInfo.InvariantCulture);
            }
        }
    }

    private static void Expect(string s, ref int i, string word)
    {
        if (string.CompareOrdinal(s, i, word, 0, word.Length) != 0) throw new FormatException("JSON 有无法识别的字符");
        i += word.Length;
    }

    private static string ParseString(string s, ref int i)
    {
        i++; // 开头的引号
        var start = i;
        // 快速路径：没有转义
        while (i < s.Length && s[i] != '"' && s[i] != '\\') i++;
        if (i < s.Length && s[i] == '"')
        {
            var r = s.Substring(start, i - start);
            i++;
            return r;
        }
        var sb = new StringBuilder(s, start, i - start, Math.Max(16, (i - start) * 2));
        while (i < s.Length)
        {
            var c = s[i++];
            if (c == '"') return sb.ToString();
            if (c != '\\')
            {
                sb.Append(c);
                continue;
            }
            if (i >= s.Length) break;
            var e = s[i++];
            switch (e)
            {
                case 'n': sb.Append('\n'); break;
                case 'r': sb.Append('\r'); break;
                case 't': sb.Append('\t'); break;
                case 'b': sb.Append('\b'); break;
                case 'f': sb.Append('\f'); break;
                case 'u':
                    if (i + 4 > s.Length) throw new FormatException("JSON 转义不完整");
                    sb.Append((char)int.Parse(s.Substring(i, 4), NumberStyles.HexNumber, CultureInfo.InvariantCulture));
                    i += 4;
                    break;
                default: sb.Append(e); break;
            }
        }
        throw new FormatException("JSON 字符串没有结束");
    }
}
