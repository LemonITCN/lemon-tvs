//! 种子站：BTDigg https://btdig.com/（DHT 爬虫，收录量大）
//! 搜索方式：GET `/search?q=<关键词>`，每条 `.one_result`：`.torrent_name a` 标题与详情页、`.torrent_size` 大小、`.torrent_magnet a` 磁力。

use super::super::{enc, get_text, Hit, Site};
use regex::Regex;
use std::sync::LazyLock;

pub struct Btdig;
pub static X: Btdig = Btdig;

static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)class="torrent_name"[^>]*><a[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap());
static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"class="torrent_size"[^>]*>([^<]+)<"#).unwrap());
static MAGNET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)class="torrent_magnet".*?href="(magnet:[^"]+)""#).unwrap());

impl Site for Btdig {
    fn id(&self) -> &'static str {
        "btdig"
    }
    fn name(&self) -> &'static str {
        "BTDigg"
    }
    fn home(&self) -> &'static str {
        "https://btdig.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("https://btdig.com/search?q={}&order=0", enc(q))).map_err(|e| format!("BTDigg 搜索失败：{e}"))?;
        if !html.contains("one_result") && !html.contains("torrent_name") {
            if html.contains("captcha") {
                return Err("BTDigg 要求验证".into());
            }
            return Ok(vec![]);
        }
        Ok(parse(&html))
    }
}

fn parse(html: &str) -> Vec<Hit> {
    html.split("class=\"one_result\"")
        .skip(1)
        .filter_map(|block| {
            let n = NAME.captures(block)?;
            let size = SIZE.captures(block).map(|c| c[1].to_string()).unwrap_or_default();
            let magnet = MAGNET.captures(block)?;
            super::magnet_hit(&n[2], &magnet[1], &n[1], "", &size)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_results() {
        let html = r#"<div class="one_result"><div class="torrent_name" style="x"><a style="y" href="https://btdig.com/2421/x">[BB]<b style="c">走马上任</b>.全40集</a></div><span class="torrent_size" style="z">60.49 GB</span><div class="torrent_magnet" style="w"><div class="fa"><a style="p" href="magnet:?xt=urn:btih:242133add8253892018c2e27410e18def574bc95&amp;dn=x">m</a></div></div></div>"#;
        let v = super::parse(html);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "[BB]走马上任.全40集");
        assert_eq!(v[0].size, "60.49 GB");
    }
}
