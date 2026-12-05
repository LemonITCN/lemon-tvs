//! 网站：小悠家（http://kkv.q-23.cn，WordPress）
//! 参考 PanSou 插件 kkv（MIT）。
//! 搜索方式：GET /?s=<词> 取 `article.post`，再进文章页（最多 12 个）从 `.entry-content` 的文字和超链接里取网盘地址与提取码。

use super::super::{abs, enc, Hit, Site};
use super::{fetch_all, get_ref, links_in_all, sel, text};
use scraper::Html;

pub struct Kkv;
pub static X: Kkv = Kkv;

const BASE: &str = "http://kkv.q-23.cn";

impl Site for Kkv {
    fn id(&self) -> &'static str {
        "kkv"
    }
    fn name(&self) -> &'static str {
        "小悠家"
    }
    fn home(&self) -> &'static str {
        "http://kkv.q-23.cn/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/?s={}", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("小悠家搜索失败：{e}"))?;
        // (标题, 文章页, 摘要, 日期)
        let items: Vec<(String, String, String, String)> = {
            let doc = Html::parse_document(&html);
            let a_sel = sel("h2.entry-title a");
            let sum_sel = sel(".entry-summary");
            let time_sel = sel("time.updated, time.entry-date");
            doc.select(&sel("article.post"))
                .filter_map(|it| {
                    let a = it.select(&a_sel).next()?;
                    let href = a.value().attr("href")?;
                    let note = it.select(&sum_sel).next().map(text).unwrap_or_default();
                    let date = it.select(&time_sel).next().and_then(|t| t.value().attr("datetime")).unwrap_or("").to_string();
                    Some((text(a), abs(BASE, href), note, date))
                })
                .take(12)
                .collect()
        };
        let pages: Vec<String> = items.iter().map(|x| x.1.clone()).collect();
        let mut out = vec![];
        for ((title, page, note, date), res) in items.into_iter().zip(fetch_all(&pages, &url)) {
            let Ok(body) = res else { continue };
            let doc = Html::parse_document(&body);
            let links = links_in_all(&doc, ".entry-content");
            if links.is_empty() {
                continue;
            }
            let mut h = Hit::new(&title, &note, &page, "", &[]);
            h.date = date;
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
