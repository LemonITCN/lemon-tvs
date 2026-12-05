//! 电影云集 Pro（https://dyyjpro.com），参考 PanSou 插件 dyyjpro（MIT）。
//! 搜索方式：WordPress 站内搜索 `/?cat=&s=<词>` 的 HTML 列表（article.post-item），
//! 再进详情页（最多 12 个）从正文 article.post-content 里取网盘链接。

use super::super::{abs, enc, fetch_all, get_text, Hit, Site};
use super::{sel, text_and_hrefs, text_of};
use scraper::Html;

pub struct Dyyjpro;
pub static X: Dyyjpro = Dyyjpro;

const BASE: &str = "https://dyyjpro.com";

struct Item {
    title: String,
    note: String,
    page: String,
    date: String,
}

impl Site for Dyyjpro {
    fn id(&self) -> &'static str {
        "dyyjpro"
    }
    fn name(&self) -> &'static str {
        "电影云集Pro"
    }
    fn home(&self) -> &'static str {
        "https://dyyjpro.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/?cat=&s={}", enc(q));
        let html = get_text(&url)?;
        let items = parse_list(&html);
        if items.is_empty() {
            return Ok(vec![]);
        }
        let pages: Vec<String> = items.iter().map(|x| x.page.clone()).collect();
        let details = fetch_all(&pages);
        let mut out = vec![];
        for (it, d) in items.iter().zip(details) {
            let Ok(d) = d else { continue };
            let doc = Html::parse_document(&d);
            let Some(content) = doc.select(&sel("article.post-content")).next() else { continue };
            let (text, hrefs) = text_and_hrefs(content);
            let mut h = Hit::new(&it.title, &it.note, &it.page, &text, &hrefs);
            h.date = it.date.clone();
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}

fn parse_list(html: &str) -> Vec<Item> {
    let doc = Html::parse_document(html);
    let mut out = vec![];
    for art in doc.select(&sel("article.post-item")) {
        let Some(a) = art.select(&sel("h2.entry-title a")).next() else { continue };
        let Some(href) = a.value().attr("href") else { continue };
        let title = text_of(a);
        if title.is_empty() {
            continue;
        }
        let cat: Vec<String> = art.select(&sel(".entry-cat-dot a")).map(text_of).collect();
        let desc = art.select(&sel(".entry-desc")).next().map(text_of).unwrap_or_default();
        let note = [cat.join(" / "), desc].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
        let date = art
            .select(&sel("time.pub-date"))
            .next()
            .and_then(|t| t.value().attr("datetime"))
            .unwrap_or("")
            .to_string();
        out.push(Item { title, note, page: abs(BASE, href), date });
        if out.len() >= 12 {
            break;
        }
    }
    out
}
