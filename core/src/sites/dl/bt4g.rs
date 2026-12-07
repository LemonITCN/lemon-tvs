//! 种子站：BT4G https://bt4gprx.com/
//! 搜索方式：GET `/search?q=<关键词>&page=rss`，RSS 每条 `<link>` 就是磁力，`<description>` 里是「标题<br>大小<br>分类<br>hash」。

use super::super::{enc, get_text, Hit, Site};
use regex::Regex;
use std::sync::LazyLock;

pub struct Bt4g;
pub static X: Bt4g = Bt4g;

const BASE: &str = "https://bt4gprx.com";

static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<item>(.*?)</item>").unwrap());
static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<title>(.*?)</title>").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<link>(magnet:.*?)</link>").unwrap());
static GUID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<guid[^>]*>(.*?)</guid>").unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<pubDate>(.*?)</pubDate>").unwrap());
static DESC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<description><!\[CDATA\[(.*?)\]\]></description>").unwrap());

impl Site for Bt4g {
    fn id(&self) -> &'static str {
        "bt4g"
    }
    fn name(&self) -> &'static str {
        "BT4G"
    }
    fn home(&self) -> &'static str {
        "https://bt4gprx.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let xml = get_text(&format!("{BASE}/search?q={}&page=rss", enc(q))).map_err(|e| format!("BT4G 搜索失败：{e}"))?;
        if !xml.contains("<rss") {
            return Err("BT4G 返回的不是 RSS（可能被拦截）".into());
        }
        Ok(parse(&xml))
    }
}

fn cap<'a>(re: &Regex, s: &'a str) -> &'a str {
    re.captures(s).and_then(|c| c.get(1)).map(|m| m.as_str()).unwrap_or("")
}

fn parse(xml: &str) -> Vec<Hit> {
    ITEM.captures_iter(xml)
        .filter_map(|c| {
            let it = c.get(1)?.as_str();
            let desc = cap(&DESC, it);
            let size = desc.split("<br>").nth(1).unwrap_or("");
            let date = rfc2822_to_iso(cap(&DATE, it));
            super::magnet_hit(cap(&TITLE, it), cap(&LINK, it), cap(&GUID, it), &date, size)
        })
        .collect()
}

/// 「Sat,28 Nov 2026 13:03:39 -0000」→ RFC 3339
fn rfc2822_to_iso(s: &str) -> String {
    let s = s.replace(",", ", ").replace("  ", " ");
    time::OffsetDateTime::parse(s.trim(), &time::format_description::well_known::Rfc2822)
        .map(crate::util::fmt_iso)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_rss() {
        let xml = r#"<rss><channel><item><title>走马上任 第24集 4K</title><link>magnet:?xt=urn:btih:f2a6b4c990a36933525cff28ea4ef2f0fb4996cb&amp;dn=x</link><guid isPermaLink="true">https://bt4gprx.com/magnet/HX</guid><pubDate>Sat,28 Nov 2026 04:43:26 -0000</pubDate><description><![CDATA[走马上任 第24集 4K<br>1.75GB<br>Movie<br>f2a6]]></description></item></channel></rss>"#;
        let v = super::parse(xml);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].size, "1.75 GB");
        assert_eq!(v[0].date, "2026-11-28T04:43:26.000Z");
        assert_eq!(v[0].links[0].share_id, "f2a6b4c990a36933525cff28ea4ef2f0fb4996cb");
        assert!(!v[0].links[0].url.contains("&amp;"));
    }
}
