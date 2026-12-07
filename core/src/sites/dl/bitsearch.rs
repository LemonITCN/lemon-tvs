//! 种子站：Bitsearch https://bitsearch.to/（带做种 / 下载人数）
//! 搜索方式：GET `/search?q=<关键词>`，每条 `.torrent-result-card`：`h3 a` 标题与详情页，
//! `fa-download` 后面是大小，`fa-calendar` 后面是日期（MM/DD/YYYY），`a[href^=magnet]` 磁力。

use super::super::{abs, enc, get_text, Hit, Site};
use regex::Regex;
use std::sync::LazyLock;

pub struct Bitsearch;
pub static X: Bitsearch = Bitsearch;

const BASE: &str = "https://bitsearch.to";

static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<h3[^>]*>\s*<a href="([^"]+)"[^>]*>(.*?)</a>"#).unwrap());
static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)fa-download"></i>\s*<span>([^<]+)</span>"#).unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)fa-calendar"></i>\s*<span>(\d{1,2})/(\d{1,2})/(\d{4})</span>"#).unwrap());
static MAGNET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="(magnet:[^"]+)""#).unwrap());

impl Site for Bitsearch {
    fn id(&self) -> &'static str {
        "bitsearch"
    }
    fn name(&self) -> &'static str {
        "Bitsearch"
    }
    fn home(&self) -> &'static str {
        "https://bitsearch.to/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("{BASE}/search?q={}", enc(q))).map_err(|e| format!("Bitsearch 搜索失败：{e}"))?;
        Ok(parse(&html))
    }
}

fn parse(html: &str) -> Vec<Hit> {
    html.split("torrent-result-card")
        .skip(1)
        .filter_map(|block| {
            let t = TITLE.captures(block)?;
            let size = SIZE.captures(block).map(|c| c[1].to_string()).unwrap_or_default();
            let date = DATE.captures(block).map(|c| format!("{}-{:0>2}-{:0>2}", &c[3], &c[1], &c[2])).unwrap_or_default();
            let magnet = MAGNET.captures(block)?;
            super::magnet_hit(&t[2], &magnet[1], &abs(BASE, &t[1]), &date, &size)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_cards() {
        let html = r#"<div class="torrent-result-card x"><h3 class="t">
            <a href="/torrent/6b03" data-x="1">
                走马上任16-29
            </a></h3><span class="i"><i class="fas fa-download"></i>
                <span>15.92 GB</span></span><span><i class="fas fa-calendar"></i>
                <span>11/22/2026</span></span>
            <a href="magnet:?xt&#x3D;urn:btih:F24405355BACFAD9CFA321560954A72B3405D7BE&amp;dn&#x3D;x">M</a></div>"#;
        let v = super::parse(html);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "走马上任16-29");
        assert_eq!(v[0].size, "15.92 GB");
        assert_eq!(v[0].date, "2026-11-22");
        assert_eq!(v[0].page, "https://bitsearch.to/torrent/6b03");
        assert_eq!(v[0].links[0].share_id, "f24405355bacfad9cfa321560954a72b3405d7be");
    }
}
