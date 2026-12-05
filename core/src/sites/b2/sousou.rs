//! 网站：盘搜 panso.vip（原 sousou.pro，现跳转到 panso.vip）
//! 参考 PanSou 插件 sousou（MIT）。
//! 搜索方式：GET https://www.panso.vip/search?q=<词> 取 `.search-item`（标题、文件列表、分享时间），
//! 再进资源页 /doc/<id>（最多 12 个）取 `a.jump-link` 的网盘地址；提取码从条目文字里识别。

use super::super::{abs, enc, Hit, Site};
use super::{fetch_all, get_ref, sel, text};
use crate::links::extract_links;
use regex::Regex;
use scraper::Html;
use std::sync::LazyLock;

pub struct Sousou;
pub static X: Sousou = Sousou;

const BASE: &str = "https://www.panso.vip";

static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}-\d{2}-\d{2}(?: \d{2}:\d{2}(?::\d{2})?)?").expect("日期正则"));

impl Site for Sousou {
    fn id(&self) -> &'static str {
        "sousou"
    }
    fn name(&self) -> &'static str {
        "盘搜"
    }
    fn home(&self) -> &'static str {
        "https://www.panso.vip/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/search?q={}", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("盘搜搜索失败：{e}"))?;
        // (标题, 资源页, 简介, 日期, 整条文字)
        let items: Vec<(String, String, String, String, String)> = {
            let doc = Html::parse_document(&html);
            let a_sel = sel("a.search-item-title");
            let info_sel = sel(".search-item-info");
            let meta_sel = sel(".search-item-meta");
            doc.select(&sel(".search-item"))
                .filter_map(|it| {
                    let a = it.select(&a_sel).next()?;
                    let href = a.value().attr("href")?;
                    let title = a.value().attr("title").map(str::to_string).unwrap_or_else(|| text(a));
                    let info: Vec<String> = it.select(&info_sel).map(text).collect();
                    let date = it
                        .select(&meta_sel)
                        .map(text)
                        .find_map(|m| DATE.find(&m).map(|d| d.as_str().to_string()))
                        .unwrap_or_default();
                    Some((title, abs(BASE, href), info.join("\n"), date, text(it)))
                })
                .take(12)
                .collect()
        };
        if items.is_empty() {
            return Ok(vec![]);
        }
        // 资源页带搜索页做 Referer 并发取
        let urls: Vec<String> = items.iter().map(|x| x.1.clone()).collect();
        let pages = fetch_all(&urls, &url);
        let jump_sel = sel("a.jump-link[href]");
        let mut out = vec![];
        for ((title, page, info, date, whole), body) in items.into_iter().zip(pages) {
            let Ok(body) = body else { continue };
            let hrefs: Vec<String> = {
                let doc = Html::parse_document(&body);
                // 页面上另有一个跳回本站的 jump-link，去掉，只留网盘地址（只有一条时才会用整条文字找提取码）
                doc.select(&jump_sel)
                    .filter_map(|a| a.value().attr("href"))
                    .filter(|h| !h.contains("panso.vip"))
                    .map(str::to_string)
                    .collect()
            };
            let links = extract_links(&whole, &hrefs);
            if links.is_empty() {
                continue;
            }
            let mut h = Hit::new(&title, &info, &page, "", &[]);
            h.date = date;
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
