//! 网盘分享链接解析：识别 13 种网盘 / 磁力 / ED2K，取出分享 ID 与提取码，规范化地址。

use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;
use url::Url;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ParsedLink {
    pub url: String,
    pub password: String,
    pub provider: String,
    pub share_id: String,
}

pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub full_name: &'static str,
    /// 界面上的识别色（只用于小色点 / 徽标，不用平台标志图）
    pub color: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "quark", name: "夸克", full_name: "夸克网盘", color: "#3A7BFF" },
    Provider { id: "baidu", name: "百度", full_name: "百度网盘", color: "#2468F2" },
    Provider { id: "xunlei", name: "迅雷", full_name: "迅雷云盘", color: "#1D8CF8" },
    Provider { id: "aliyun", name: "阿里", full_name: "阿里云盘", color: "#7B61FF" },
    Provider { id: "uc", name: "UC", full_name: "UC 网盘", color: "#FF7A1A" },
    Provider { id: "tianyi", name: "天翼", full_name: "天翼云盘", color: "#E8463A" },
    Provider { id: "mobile", name: "移动", full_name: "移动云盘", color: "#1AA0E8" },
    Provider { id: "115", name: "115", full_name: "115 网盘", color: "#2F6BD8" },
    Provider { id: "123", name: "123", full_name: "123 云盘", color: "#1F7AE0" },
    Provider { id: "pikpak", name: "PikPak", full_name: "PikPak", color: "#3C8CF0" },
    Provider { id: "guangya", name: "光鸭", full_name: "光鸭云盘", color: "#F5A623" },
    Provider { id: "magnet", name: "磁力", full_name: "磁力链接", color: "#D9474F" },
    Provider { id: "ed2k", name: "ED2K", full_name: "ED2K 链接", color: "#6B7A8F" },
];

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

static CODES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:提取码|提取碼|访问码|访问碼|密码|密碼|口令|pwd|password)\s*[:：=]?\s*([a-zA-Z0-9]{4,8})").unwrap()
});
static TRAILING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[。；，、）】》」]+$").unwrap());
static MAGNET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[?&]xt=urn:btih:([a-z2-7]{32}|[a-f0-9]{40})(?:&|$)").unwrap());
static ED2K: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^ed2k://\|file\|[^|]+\|\d+\|([a-f0-9]{32})\|").unwrap());
static ANY_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?i)(?:https?://[^\\s<>\"\u{200b}]+|magnet:\\?[^\\s<>\"\u{200b}]+|ed2k://[^\\s<>\"\u{200b}]+)").unwrap()
});
static S_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/s/([\w-]+)").unwrap());
static BAIDU_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/s/(1[\w-]+)").unwrap());
static TIANYI_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/t/([\w-]+)").unwrap());
static MOBILE_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/(?:m|w|shareweb)/i?/([\w-]+)").unwrap());

fn query(u: &Url, key: &str) -> Option<String> {
    u.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned()).filter(|v| !v.is_empty())
}

fn set_query(u: &mut Url, key: &str, value: Option<&str>) {
    let pairs: Vec<(String, String)> =
        u.query_pairs().filter(|(k, _)| k != key).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let mut all = pairs;
    if let Some(v) = value {
        all.push((key.to_string(), v.to_string()));
    }
    if all.is_empty() {
        u.set_query(None);
    } else {
        u.query_pairs_mut().clear().extend_pairs(all);
    }
}

fn cap(re: &Regex, s: &str) -> String {
    re.captures(s).and_then(|c| c.get(1)).map(|m| m.as_str().to_string()).unwrap_or_default()
}

/// 解析一条分享链接；`nearby` 是链接后面紧跟的文字，用来找提取码。
pub fn parse_share_link(raw: &str, nearby: &str) -> Option<ParsedLink> {
    let text = raw.replace("&amp;", "&");
    let text = TRAILING.replace(text.trim(), "").to_string();
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("magnet:?") {
        let id = cap(&MAGNET, &text);
        if id.is_empty() {
            return None;
        }
        return Some(ParsedLink { url: text, password: String::new(), provider: "magnet".into(), share_id: id.to_lowercase() });
    }
    if lower.starts_with("ed2k://") {
        let id = cap(&ED2K, &text);
        if id.is_empty() {
            return None;
        }
        return Some(ParsedLink { url: text, password: String::new(), provider: "ed2k".into(), share_id: id.to_lowercase() });
    }
    let mut u = Url::parse(&text).ok()?;
    if !matches!(u.scheme(), "https" | "http") {
        return None;
    }
    if !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    if let Some(p) = u.port() {
        if p != 443 && p != 80 {
            return None;
        }
    }
    let host = u.host_str()?.to_ascii_lowercase();
    let path = u.path().to_string();
    let (provider, id): (&str, String) = match host.as_str() {
        "pan.quark.cn" => ("quark", cap(&S_PATH, &path)),
        "pan.baidu.com" | "yun.baidu.com" => {
            let mut id = cap(&BAIDU_PATH, &path);
            if id.is_empty() {
                if let Some(s) = query(&u, "surl") {
                    id = format!("1{s}");
                }
            }
            ("baidu", id)
        }
        "pan.xunlei.com" | "pan.xunlei.cn" => ("xunlei", cap(&S_PATH, &path)),
        "www.alipan.com" | "alipan.com" | "www.aliyundrive.com" | "aliyundrive.com" => ("aliyun", cap(&S_PATH, &path)),
        "drive.uc.cn" => ("uc", cap(&S_PATH, &path)),
        "cloud.189.cn" => {
            let mut id = cap(&TIANYI_PATH, &path);
            if id.is_empty() {
                id = query(&u, "code").unwrap_or_default();
            }
            ("tianyi", id)
        }
        "caiyun.139.com" | "yun.139.com" => {
            // 新版分享页把 ID 放在 # 后面：/shareweb/#/w/i/<ID>
            let frag = u.fragment().unwrap_or("").to_string();
            let mut id = cap(&MOBILE_PATH, &path);
            if id.is_empty() {
                id = cap(&MOBILE_PATH, &frag);
            }
            if id.is_empty() {
                id = query(&u, "linkID")
                    .or_else(|| query(&u, "shareId"))
                    .or_else(|| path.split('/').filter(|s| !s.is_empty()).last().map(str::to_string))
                    .unwrap_or_default();
            }
            ("mobile", id)
        }
        "115.com" | "115cdn.com" | "anxia.com" => ("115", cap(&S_PATH, &path)),
        "www.123pan.com" | "123pan.com" | "www.123pan.cn" | "123pan.cn" | "www.123684.com" | "www.123865.com"
        | "www.123912.com" => ("123", cap(&S_PATH, &path)),
        "mypikpak.com" | "www.mypikpak.com" => ("pikpak", cap(&S_PATH, &path)),
        "pan.guangyapan.com" | "www.guangyapan.com" | "guangyapan.com" | "pan.guangya.com" => {
            ("guangya", cap(&S_PATH, &path))
        }
        _ => return None,
    };
    if id.is_empty() {
        return None;
    }
    let password = ["pwd", "password", "passcode", "accessCode", "e"]
        .iter()
        .find_map(|k| query(&u, k))
        .or_else(|| CODES.captures(nearby).and_then(|c| c.get(1)).map(|m| m.as_str().to_string()))
        .unwrap_or_default();
    let _ = u.set_scheme("https");
    let keep_fragment = provider == "mobile" && u.fragment().is_some_and(|f| f.contains(&id));
    if !keep_fragment {
        u.set_fragment(None);
    }
    if provider == "baidu" && u.path() == "/share/init" {
        u.set_path(&format!("/s/{id}"));
        u.set_query(None);
    }
    if provider == "aliyun" {
        let _ = u.set_host(Some("www.alipan.com"));
    }
    // 支持的网盘把提取码写进地址，复制后粘到浏览器直接能打开
    if !password.is_empty() && matches!(provider, "baidu" | "xunlei" | "123") {
        set_query(&mut u, "pwd", Some(&password));
    }
    if !password.is_empty() && provider == "115" {
        set_query(&mut u, "password", Some(&password));
    }
    for k in ["utm_source", "utm_medium", "utm_campaign", "from", "entry"] {
        if query(&u, k).is_some() || u.query_pairs().any(|(kk, _)| kk == k) {
            set_query(&mut u, k, None);
        }
    }
    Some(ParsedLink { url: u.to_string(), password, provider: provider.into(), share_id: id })
}

/// 从一段文字（以及消息里的超链接）中取出全部分享链接，按 网盘+分享 ID 去重。
pub fn extract_links(text: &str, hrefs: &[String]) -> Vec<ParsedLink> {
    let matches: Vec<_> = ANY_LINK.find_iter(text).collect();
    let mut out: Vec<ParsedLink> = Vec::new();
    let push = |item: ParsedLink, out: &mut Vec<ParsedLink>| {
        if let Some(i) = out.iter().position(|x| x.provider == item.provider && x.share_id == item.share_id) {
            out[i] = item;
        } else {
            out.push(item);
        }
    };
    for (i, m) in matches.iter().enumerate() {
        let end = m.end();
        let next = matches.get(i + 1).map(|n| n.start()).unwrap_or(text.len());
        let mut stop = (end + 80).min(next);
        while !text.is_char_boundary(stop) {
            stop -= 1;
        }
        if let Some(item) = parse_share_link(m.as_str(), &text[end..stop]) {
            push(item, &mut out);
        }
    }
    for h in hrefs {
        let nearby = if hrefs.len() == 1 && matches.is_empty() { text } else { "" };
        if let Some(item) = parse_share_link(h, nearby) {
            if !out.iter().any(|x| x.provider == item.provider && x.share_id == item.share_id) {
                out.push(item);
            }
        }
    }
    out
}

static TITLE_SKIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^https?:|^magnet:|^ed2k:|^(链接|連結|提取码|描述|简介)[:：]").unwrap());
/// 只有 #标签 的行（如「#动漫」）不当标题
static TITLE_TAGS_ONLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:#[^\s#]+\s*)+$").unwrap());
static TITLE_EMOJI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^[\\s📚🎬📺💻🎞\u{FE0F}📁📂🔗🧲]+").unwrap());
static TITLE_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:【?标题】?|名称|资源名称)\s*[:：]\s*").unwrap());

pub fn clean_title(text: &str) -> String {
    let line = text
        .split('\n')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .find(|x| !TITLE_SKIP.is_match(x) && !TITLE_TAGS_ONLY.is_match(x))
        .unwrap_or("网盘资源");
    let t = TITLE_EMOJI.replace(line, "");
    let t = TITLE_LABEL.replace(&t, "");
    t.chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quark_with_code() {
        let l = parse_share_link("https://pan.quark.cn/s/abc123def", " 提取码：Ab12").unwrap();
        assert_eq!(l.provider, "quark");
        assert_eq!(l.share_id, "abc123def");
        assert_eq!(l.password, "Ab12");
    }

    #[test]
    fn baidu_pwd_in_url() {
        let l = parse_share_link("http://pan.baidu.com/s/1AbCd-ef?pwd=x9y8&from=tg", "").unwrap();
        assert_eq!(l.provider, "baidu");
        assert_eq!(l.share_id, "1AbCd-ef");
        assert_eq!(l.password, "x9y8");
        assert_eq!(l.url, "https://pan.baidu.com/s/1AbCd-ef?pwd=x9y8");
    }

    #[test]
    fn baidu_surl() {
        let l = parse_share_link("https://pan.baidu.com/share/init?surl=XyZ", "密码: 1234").unwrap();
        assert_eq!(l.share_id, "1XyZ");
        assert_eq!(l.url, "https://pan.baidu.com/s/1XyZ?pwd=1234");
    }

    #[test]
    fn password_goes_into_url() {
        let l = parse_share_link("https://pan.baidu.com/s/11Gss7psZCewwbpXR5sNuag?pwd=yptv", " 提取码: yptv").unwrap();
        assert_eq!(l.url, "https://pan.baidu.com/s/11Gss7psZCewwbpXR5sNuag?pwd=yptv");
        let l = parse_share_link("https://115.com/s/sw3abc", " 访问码：k9x2").unwrap();
        assert_eq!(l.url, "https://115.com/s/sw3abc?password=k9x2");
    }

    #[test]
    fn mobile_hash_link() {
        let l = parse_share_link("https://yun.139.com/shareweb/#/w/i/2qiz1A2b3c", "").unwrap();
        assert_eq!(l.provider, "mobile");
        assert_eq!(l.share_id, "2qiz1A2b3c");
        assert_eq!(l.url, "https://yun.139.com/shareweb/#/w/i/2qiz1A2b3c");
    }

    #[test]
    fn aliyun_host_normalised() {
        let l = parse_share_link("https://www.aliyundrive.com/s/AbCdEf", "").unwrap();
        assert_eq!(l.url, "https://www.alipan.com/s/AbCdEf");
    }

    #[test]
    fn magnet_and_ed2k() {
        let m = parse_share_link("magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=x", "").unwrap();
        assert_eq!(m.provider, "magnet");
        assert_eq!(m.share_id, "0123456789abcdef0123456789abcdef01234567");
        let e = parse_share_link("ed2k://|file|a.mkv|123|0123456789ABCDEF0123456789ABCDEF|/", "").unwrap();
        assert_eq!(e.provider, "ed2k");
    }

    #[test]
    fn rejects_foreign_and_ports() {
        assert!(parse_share_link("https://example.com/s/abc", "").is_none());
        assert!(parse_share_link("https://pan.quark.cn:8443/s/abc", "").is_none());
        assert!(parse_share_link("https://u:p@pan.quark.cn/s/abc", "").is_none());
    }

    #[test]
    fn extract_dedupes_and_codes_stay_local() {
        let text = "第1集 https://pan.quark.cn/s/aaa 提取码 1111\n第2集 https://pan.baidu.com/s/1bbb 提取码 2222\n重复 https://pan.quark.cn/s/aaa";
        let links = extract_links(text, &[]);
        assert_eq!(links.len(), 2);
        let b = links.iter().find(|l| l.provider == "baidu").unwrap();
        assert_eq!(b.password, "2222");
    }

    #[test]
    fn title_cleanup() {
        assert_eq!(clean_title("📺 名称：凡人修仙传\n链接：https://x"), "凡人修仙传");
        assert_eq!(clean_title("https://pan.quark.cn/s/a"), "网盘资源");
    }
}
