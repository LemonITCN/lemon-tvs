//! 磁力熊（https://www.cilixiong.org），参考 PanSou 插件 clxiong（MIT）。
//! 搜索方式：帝国 CMS 搜索，POST `/e/search/index.php`（classid=1,2 电影+剧集，按标题搜），
//! 网站 302 跳到 `/e/search/result/?searchid=N` 的结果页（自动跟随），
//! 再进详情页（最多 12 个）从 .mv_down 里取磁力链接。

use super::super::{abs, fetch_all, Hit, Site};
use super::{sel, text_of};
use crate::net::{self, Request};
use scraper::Html;

pub struct Clxiong;
pub static X: Clxiong = Clxiong;

const BASE: &str = "https://www.cilixiong.org";

impl Site for Clxiong {
    fn id(&self) -> &'static str {
        "clxiong"
    }
    fn name(&self) -> &'static str {
        "磁力熊"
    }
    fn home(&self) -> &'static str {
        "https://www.cilixiong.org/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let form = [("classid", "1,2".to_string()), ("show", "title".into()), ("tempid", "1".into()), ("keyboard", q.to_string())];
        let r = net::send(
            Request::post_form(&format!("{BASE}/e/search/index.php"), &form)
                .header("User-Agent", net::UA_BROWSER)
                .header("Referer", format!("{BASE}/"))
                .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
                .timeout(10),
        )?;
        if !r.ok() {
            return Err(format!("HTTP {}", r.status));
        }
        let html = r.text();
        if html.contains("没有搜索到相关的内容") {
            return Ok(vec![]);
        }
        // (标题, 评分与年份, 详情页)
        let items: Vec<(String, String, String)> = {
            let doc = Html::parse_document(&html);
            doc.select(&sel(".row.row-cols-2.row-cols-lg-4 .col"))
                .filter_map(|c| {
                    let a = c.select(&sel("a[href*='/drama/'], a[href*='/movie/']")).next()?;
                    let href = a.value().attr("href")?;
                    let title = a.select(&sel("h2")).next().map(text_of)?;
                    let rank = c.select(&sel(".rank")).next().map(text_of).unwrap_or_default();
                    let year = c.select(&sel(".small")).last().map(text_of).unwrap_or_default();
                    let meta = [(!year.is_empty()).then(|| format!("年份：{year}")), (!rank.is_empty()).then(|| format!("评分：{rank}"))]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" ");
                    (!title.is_empty()).then(|| (title, meta, abs(BASE, href)))
                })
                .take(12)
                .collect()
        };
        let pages: Vec<String> = items.iter().map(|x| x.2.clone()).collect();
        let details = fetch_all(&pages);
        let mut out = vec![];
        for ((title, meta, page), d) in items.into_iter().zip(details) {
            let Ok(d) = d else { continue };
            let doc = Html::parse_document(&d);
            let hrefs: Vec<String> = doc
                .select(&sel(".mv_down a[href^='magnet:']"))
                .filter_map(|a| a.value().attr("href"))
                .map(str::to_string)
                .collect();
            let files: Vec<String> = doc.select(&sel(".mv_down a[href^='magnet:']")).map(text_of).collect();
            let detail: Vec<String> = doc.select(&sel(".mv_detail p")).map(text_of).filter(|x| !x.is_empty()).collect();
            let date = detail
                .iter()
                .find_map(|x| x.split_once("最后更新于：").map(|(_, d)| pad_date(d.trim())))
                .unwrap_or_default();
            let note = [meta, detail.join("\n"), files.join("\n")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
            let mut h = Hit::new(&title, &note, &page, "", &hrefs);
            h.date = date;
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}

/// 2025-8-6 / 2025/8/6 → 2025-08-06
fn pad_date(s: &str) -> String {
    let p: Vec<&str> = s.split(['-', '/']).collect();
    match p.as_slice() {
        [y, m, d] if y.len() == 4 => match (m.parse::<u32>(), d.parse::<u32>()) {
            (Ok(m), Ok(d)) => format!("{y}-{m:02}-{d:02}"),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
