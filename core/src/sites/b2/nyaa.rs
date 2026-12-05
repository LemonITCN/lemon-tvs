//! 网站：Nyaa（https://nyaa.si，动漫 BT 种子站）
//! 参考 PanSou 插件 nyaa（MIT）。
//! 搜索方式：GET /?f=0&c=0_0&q=<词>，直接解析结果表 `table.torrent-list tbody tr`，
//! 每行取标题、磁力链接、大小、做种数和发布时间（data-timestamp），不进详情页。

use super::super::{abs, enc, Hit, Site};
use super::{get_ref, sel, text};
use crate::links::extract_links;
use scraper::Html;

pub struct Nyaa;
pub static X: Nyaa = Nyaa;

const BASE: &str = "https://nyaa.si";

impl Site for Nyaa {
    fn id(&self) -> &'static str {
        "nyaa"
    }
    fn name(&self) -> &'static str {
        "Nyaa"
    }
    fn home(&self) -> &'static str {
        "https://nyaa.si/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/?f=0&c=0_0&q={}", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("Nyaa 搜索失败：{e}"))?;
        let doc = Html::parse_document(&html);
        let title_sel = sel("td[colspan=\"2\"] a:not(.comments)");
        let magnet_sel = sel("a[href^=\"magnet:\"]");
        let cat_sel = sel("td:first-child a");
        let center_sel = sel("td.text-center");
        let mut out = vec![];
        for tr in doc.select(&sel("table.torrent-list tbody tr")) {
            let Some(a) = tr.select(&title_sel).last() else { continue };
            let title = a.value().attr("title").map(str::to_string).unwrap_or_else(|| text(a));
            let page = a.value().attr("href").map(|h| abs(BASE, h)).unwrap_or_else(|| url.clone());
            let magnets: Vec<String> =
                tr.select(&magnet_sel).filter_map(|m| m.value().attr("href")).map(str::to_string).collect();
            let links = extract_links("", &magnets);
            if links.is_empty() {
                continue;
            }
            let category = tr.select(&cat_sel).next().and_then(|c| c.value().attr("title")).unwrap_or("");
            let cells: Vec<String> = tr.select(&center_sel).map(text).collect();
            // 列：链接 | 大小 | 时间 | 做种 | 下载 | 完成
            let size = cells.get(1).cloned().unwrap_or_default();
            let seeders = cells.get(3).cloned().unwrap_or_default();
            let note = format!("{title}\n分类：{category}\n大小：{size}\n做种：{seeders}");
            let mut h = Hit::new(&title, &note, &page, "", &[]);
            h.links = links;
            h.date = tr
                .select(&center_sel)
                .find_map(|td| td.value().attr("data-timestamp"))
                .and_then(|s| s.parse::<i64>().ok())
                .and_then(|ts| time::OffsetDateTime::from_unix_timestamp(ts).ok())
                .and_then(|t| t.format(&time::format_description::well_known::Rfc3339).ok())
                .unwrap_or_default();
            out.push(h);
        }
        Ok(out)
    }
}
