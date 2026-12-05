//! 网站：网盘影视 wpys.cc（云搜）
//! 参考 PanSou 插件 yunsou（MIT）。
//! 搜索方式：GET https://wpys.cc/s/<词>.html 取 `.list .item`，网盘地址与提取码在「复制分享」按钮的
//! copyText($event,'标题','地址','提取码') 里，`.type.time` 是日期；不进详情页。

use super::super::{abs, enc, Hit, Site};
use super::{get_ref, sel, text, unescape};
use crate::links::extract_links;
use regex::Regex;
use scraper::{ElementRef, Html};
use std::sync::LazyLock;

pub struct Yunsou;
pub static X: Yunsou = Yunsou;

const BASE: &str = "https://wpys.cc";

static COPY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"copyText\(\s*\$event\s*,\s*'[^']*'\s*,\s*'([^']+)'\s*,\s*'([^']*)'").expect("copyText 正则"));

/// 条目里所有 copyText(...) 给出的（地址, 提取码）
fn copies(it: ElementRef) -> Vec<(String, String)> {
    fn scan(s: &str, out: &mut Vec<(String, String)>) {
        for c in COPY.captures_iter(s) {
            let pair = (unescape(&c[1]), c[2].trim().to_string());
            if !out.contains(&pair) {
                out.push(pair);
            }
        }
    }
    let mut out = vec![];
    for e in std::iter::once(it).chain(it.descendants().filter_map(ElementRef::wrap)) {
        for (_, v) in e.value().attrs() {
            if v.contains("copyText") {
                scan(v, &mut out);
            }
        }
    }
    if out.is_empty() {
        scan(&it.html(), &mut out);
    }
    out
}

impl Site for Yunsou {
    fn id(&self) -> &'static str {
        "yunsou"
    }
    fn name(&self) -> &'static str {
        "网盘影视"
    }
    fn home(&self) -> &'static str {
        "https://wpys.cc/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/s/{}.html", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("网盘影视搜索失败：{e}"))?;
        let doc = Html::parse_document(&html);
        let title_sel = sel(".title");
        let time_sel = sel(".type.time");
        let type_sel = sel(".type");
        let detail_sel = sel("a[href^=\"/d/\"]");
        let mut out = vec![];
        for it in doc.select(&sel(".list .item")) {
            let pairs = copies(it);
            if pairs.is_empty() {
                continue;
            }
            let title = it
                .value()
                .attr("data-title")
                .map(str::to_string)
                .or_else(|| it.select(&title_sel).next().map(text))
                .unwrap_or_default();
            let mut links = vec![];
            for (u, code) in pairs {
                let nearby = if code.is_empty() { String::new() } else { format!(" 提取码：{code}") };
                for l in extract_links(&format!("{u}{nearby}"), &[]) {
                    if !links.iter().any(|x: &crate::links::ParsedLink| x.provider == l.provider && x.share_id == l.share_id) {
                        links.push(l);
                    }
                }
            }
            if links.is_empty() {
                continue;
            }
            let source: Vec<String> = it.select(&type_sel).map(text).filter(|t| t.starts_with("来源")).collect();
            let page = it.select(&detail_sel).next().and_then(|a| a.value().attr("href")).map(|h| abs(BASE, h)).unwrap_or_else(|| url.clone());
            let note = if source.is_empty() { title.clone() } else { format!("{title}\n{}", source.join(" ")) };
            let mut h = Hit::new(&title, &note, &page, "", &[]);
            h.date = it.select(&time_sel).next().map(text).unwrap_or_default();
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
