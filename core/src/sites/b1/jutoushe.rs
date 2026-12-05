//! 剧透社（https://1.star2.cn），参考 PanSou 插件 jutoushe（MIT）。
//! 搜索方式：`/search/?keyword=<词>` 的 HTML 列表（ul.erx-list li.item），
//! 再进详情页（最多 12 个）从下载区 .dlipp-cont-bd a.dlipp-dl-btn 取网盘链接。

use super::super::{abs, enc, fetch_all, get_text, Hit, Site};
use super::{sel, text_and_hrefs, text_of};
use scraper::Html;

pub struct Jutoushe;
pub static X: Jutoushe = Jutoushe;

const BASE: &str = "https://1.star2.cn";

impl Site for Jutoushe {
    fn id(&self) -> &'static str {
        "jutoushe"
    }
    fn name(&self) -> &'static str {
        "剧透社"
    }
    fn home(&self) -> &'static str {
        "https://1.star2.cn/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("{BASE}/search/?keyword={}", enc(q)))?;
        // (标题, 详情页, 日期)
        let items: Vec<(String, String, String)> = {
            let doc = Html::parse_document(&html);
            doc.select(&sel("ul.erx-list li.item"))
                .filter_map(|li| {
                    let a = li.select(&sel(".a a.main")).next()?;
                    let href = a.value().attr("href")?;
                    let title = text_of(a);
                    let date = li.select(&sel(".i span.time")).next().map(text_of).unwrap_or_default();
                    (!title.is_empty()).then(|| (title, abs(BASE, href), date))
                })
                .take(12)
                .collect()
        };
        let pages: Vec<String> = items.iter().map(|x| x.1.clone()).collect();
        let details = fetch_all(&pages);
        let mut out = vec![];
        for ((title, page, date), d) in items.into_iter().zip(details) {
            let Ok(d) = d else { continue };
            let doc = Html::parse_document(&d);
            let Some(box_) = doc.select(&sel(".dlipp-cont-bd")).next() else { continue };
            let (text, hrefs) = text_and_hrefs(box_);
            let mut h = Hit::new(&title, &title, &page, &text, &hrefs);
            h.date = date;
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}
