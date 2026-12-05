//! 网站：二小盘 https://www.2xiaopan.one/
//! 参考 PanSou 插件 erxiaopan（MIT）。
//! 搜索方式：maccms 模板。
//! 1. 搜索页 `/index.php/vod/search/wd/<词>.html`，从 `.video-info-header h3 a` 取片名与详情页；
//! 2. 详情页（前 12 个）的「影片下载」`#download-list .module-row-one`，
//!    优先读 `data-clipboard-text`，没有再用下载按钮的 href，直接就是网盘分享地址。

use super::super::{abs, enc, Hit, Site};
use super::{fetch_html_all, get_html, text_of};
use scraper::{Html, Selector};

pub struct Erxiaopan;
pub static X: Erxiaopan = Erxiaopan;

const BASE: &str = "https://www.2xiaopan.one";

impl Site for Erxiaopan {
    fn id(&self) -> &'static str {
        "erxiaopan"
    }
    fn name(&self) -> &'static str {
        "二小盘"
    }
    fn home(&self) -> &'static str {
        "https://www.2xiaopan.one/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/index.php/vod/search/wd/{}.html", enc(q));
        let html = get_html(&url).map_err(|e| format!("二小盘搜索失败：{e}"))?;
        let items = parse_search(&html);
        let urls: Vec<String> = items.iter().map(|(_, u)| u.clone()).collect();
        let mut out = vec![];
        for (i, r) in fetch_html_all(&urls).into_iter().enumerate() {
            let Ok(page) = r else { continue };
            if let Some(h) = parse_detail(&page, &items[i].0, &urls[i]) {
                out.push(h);
            }
        }
        Ok(out)
    }
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}

/// 搜索页：(片名, 详情页地址)，最多 12 个
fn parse_search(html: &str) -> Vec<(String, String)> {
    let doc = Html::parse_document(html);
    let mut out: Vec<(String, String)> = vec![];
    for a in doc.select(&sel(".video-info-header h3 a")) {
        let Some(href) = a.value().attr("href") else { continue };
        if !href.contains("/vod/detail/") {
            continue;
        }
        let title = a.value().attr("title").map(str::to_string).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| text_of(&a));
        let u = abs(BASE, href);
        if title.is_empty() || out.iter().any(|(_, x)| *x == u) {
            continue;
        }
        out.push((title.trim().to_string(), u));
        if out.len() >= 12 {
            break;
        }
    }
    out
}

fn parse_detail(html: &str, title: &str, page: &str) -> Option<Hit> {
    let doc = Html::parse_document(html);
    let mut hrefs: Vec<String> = vec![];
    let mut text = String::new();
    for row in doc.select(&sel("#download-list .module-row-one")) {
        let link = row
            .select(&sel("[data-clipboard-text]"))
            .find_map(|e| e.value().attr("data-clipboard-text"))
            .or_else(|| row.select(&sel("a.btn-down[href]")).find_map(|e| e.value().attr("href")))
            .unwrap_or("")
            .trim()
            .to_string();
        // 站内跳转、移动云盘 `#/` 形式的地址（解析后会丢掉分享 ID）不要
        if !(link.starts_with("http") || link.starts_with("magnet:") || link.starts_with("ed2k:")) || link.contains("/#/") {
            continue;
        }
        if !hrefs.contains(&link) {
            text.push_str(&format!("{} {}\n", link, text_of(&row).replace(&link, "")));
            hrefs.push(link);
        }
    }
    if hrefs.is_empty() {
        return None;
    }
    let mut note_parts = vec![];
    if let Some(e) = doc.select(&sel(".video-info-items")).next() {
        note_parts.push(text_of(&e));
    }
    // 完整简介在 .sqjj_a（默认隐藏），没有再取整块
    let intro = doc.select(&sel(".video-info-content .sqjj_a")).next().or_else(|| doc.select(&sel(".video-info-content")).next());
    if let Some(e) = intro {
        note_parts.push(text_of(&e).replace("[收起部分]", "").replace("[展开全部]", ""));
    }
    let h = Hit::new(title, &note_parts.join("\n"), page, &text, &[]);
    if h.links.is_empty() {
        None
    } else {
        Some(h)
    }
}
