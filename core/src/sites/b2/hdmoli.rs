//! 网站：HDmoli（https://www.hdmoli.com）
//! 参考 PanSou 插件 hdmoli（MIT）。
//! 搜索方式：GET /search.php?searchkey=<词>&submit= 取 `#searchList > li`，
//! 再进详情页（最多 12 个），网盘地址在 `.resource-picker` 按钮的 data-url / 超链接里（老版页面是 `.downlist`）。

use super::super::{abs, enc, Hit, Site};
use super::{fetch_all, get_ref, links_in_all, sel, text};
use scraper::Html;

pub struct Hdmoli;
pub static X: Hdmoli = Hdmoli;

const BASE: &str = "https://www.hdmoli.com";

impl Site for Hdmoli {
    fn id(&self) -> &'static str {
        "hdmoli"
    }
    fn name(&self) -> &'static str {
        "HDmoli"
    }
    fn home(&self) -> &'static str {
        "https://www.hdmoli.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/search.php?searchkey={}&submit=", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("HDmoli 搜索失败：{e}"))?;
        let items: Vec<(String, String, String)> = {
            let doc = Html::parse_document(&html);
            let a_sel = sel(".detail h4.title a");
            let p_sel = sel(".detail p");
            doc.select(&sel("#searchList > li"))
                .filter_map(|li| {
                    let a = li.select(&a_sel).next()?;
                    let href = a.value().attr("href")?;
                    let note: Vec<String> =
                        li.select(&p_sel).map(text).filter(|t| !t.is_empty() && !t.starts_with("查看详情")).collect();
                    Some((text(a), abs(BASE, href), note.join("\n")))
                })
                .take(12)
                .collect()
        };
        let pages: Vec<String> = items.iter().map(|x| x.1.clone()).collect();
        let mut out = vec![];
        for ((title, page, note), res) in items.into_iter().zip(fetch_all(&pages, &url)) {
            let Ok(body) = res else { continue };
            let doc = Html::parse_document(&body);
            let links = links_in_all(&doc, ".resource-picker, .downlist");
            if links.is_empty() {
                continue;
            }
            let mut h = Hit::new(&title, &note, &page, "", &[]);
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
