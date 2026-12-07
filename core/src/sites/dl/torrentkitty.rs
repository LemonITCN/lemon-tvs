//! 种子站：TorrentKitty https://www.torrentkitty.tv/
//! 搜索方式：GET `/search/<关键词>`，`#archiveResult tr`：`td.name` 标题、`td.date` 日期、`a[href^=magnet]` 磁力。
//! 它的「Torrent Size」是种子文件本身的大小，不是资源大小，所以不取。

use super::super::{abs, enc, get_text, Hit, Site};
use regex::Regex;
use std::sync::LazyLock;

pub struct TorrentKitty;
pub static X: TorrentKitty = TorrentKitty;

const BASE: &str = "https://www.torrentkitty.tv";

static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<td class="name">(.*?)</td>"#).unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<td class="date">(\d{4}-\d{2}-\d{2})</td>"#).unwrap());
static DETAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="(/information/[^"]+)""#).unwrap());
static MAGNET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="(magnet:[^"]+)""#).unwrap());

impl Site for TorrentKitty {
    fn id(&self) -> &'static str {
        "torrentkitty"
    }
    fn name(&self) -> &'static str {
        "TorrentKitty"
    }
    fn home(&self) -> &'static str {
        "https://www.torrentkitty.tv/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("{BASE}/search/{}", enc(q))).map_err(|e| format!("TorrentKitty 搜索失败：{e}"))?;
        Ok(parse(&html))
    }
}

fn parse(html: &str) -> Vec<Hit> {
    html.split("<tr>")
        .skip(1)
        .filter_map(|row| {
            let name = NAME.captures(row)?;
            let magnet = MAGNET.captures(row)?;
            let page = DETAIL.captures(row).map(|c| abs(BASE, &c[1])).unwrap_or_default();
            let date = DATE.captures(row).map(|c| c[1].to_string()).unwrap_or_default();
            super::magnet_hit(&name[1], &magnet[1], &page, &date, "")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_rows() {
        let html = r#"<table id="archiveResult"><tr><th>x</th></tr><tr><td class="name">走马上任[全40集]</td><td class="size">8.39 mb</td><td class="date">2026-11-18</td><td class="action"><a href="/information/FD90" rel="information">Detail</a><a href="magnet:?xt=urn:btih:FD909B01F8BC189A5CE61A83F15BC6CD60706204&dn=x" title="t">Magnet</a></td></tr></table>"#;
        let v = super::parse(html);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "走马上任[全40集]");
        assert_eq!(v[0].size, "");
        assert_eq!(v[0].page, "https://www.torrentkitty.tv/information/FD90");
    }
}
