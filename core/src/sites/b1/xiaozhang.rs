//! 校长影视（https://xzys.fun），参考 PanSou 插件 xiaozhang（MIT）。
//! 搜索方式：`/search.html?keyword=<词>` 的 HTML 列表（.list-boxes a.text_title_p），
//! 再进详情页（最多 12 个）从正文段落 p a[href] 取网盘链接。站内以课程、软件、短剧类资源为主。

use super::super::{abs, enc, fetch_all, get_text, Hit, Site};
use super::{sel, text_and_hrefs, text_of};
use scraper::Html;

pub struct Xiaozhang;
pub static X: Xiaozhang = Xiaozhang;

const BASE: &str = "https://xzys.fun";

impl Site for Xiaozhang {
    fn id(&self) -> &'static str {
        "xiaozhang"
    }
    fn name(&self) -> &'static str {
        "校长影视"
    }
    fn home(&self) -> &'static str {
        "https://xzys.fun/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("{BASE}/search.html?keyword={}", enc(q)))?;
        // (标题, 简介, 详情页, 日期)
        let items: Vec<(String, String, String, String)> = {
            let doc = Html::parse_document(&html);
            doc.select(&sel(".list-boxes"))
                .filter_map(|b| {
                    let a = b.select(&sel("a.text_title_p")).next()?;
                    let href = a.value().attr("href")?;
                    let title = text_of(a).trim_matches(|c| c == '「' || c == '」').to_string();
                    let note = b.select(&sel("p.text_p")).next().map(text_of).unwrap_or_default();
                    let date = b.select(&sel(".list-actions span")).next().map(text_of).unwrap_or_default();
                    (!title.is_empty()).then(|| (title, note, abs(BASE, href), date))
                })
                .take(12)
                .collect()
        };
        let pages: Vec<String> = items.iter().map(|x| x.2.clone()).collect();
        let details = fetch_all(&pages);
        let mut out = vec![];
        for ((title, note, page, date), d) in items.into_iter().zip(details) {
            let Ok(d) = d else { continue };
            let doc = Html::parse_document(&d);
            let mut text = String::new();
            let mut hrefs = vec![];
            for p in doc.select(&sel("p")) {
                let (t, h) = text_and_hrefs(p);
                text.push_str(&t);
                text.push('\n');
                hrefs.extend(h);
            }
            let mut h = Hit::new(&title, &note, &page, &text, &hrefs);
            h.date = date;
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}
