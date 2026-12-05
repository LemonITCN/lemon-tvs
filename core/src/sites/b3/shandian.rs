//! 闪电优汐（http://sd.sduc.site，备用 http://sduc.cloud）
//! 参考 PanSou 插件 shandian（MIT）。
//! 搜索方式：苹果 CMS 模板，GET /index.php/vod/search/wd/<关键词>.html 取 `.module-search-item`，
//! 再进详情页（最多 12 个）从 `#download-list` 的 data-clipboard-text / href 取网盘链接。

use super::super::{abs, enc, fetch_all, get_text, Hit, Site};
use super::squash;
use scraper::{ElementRef, Html, Selector};
use std::sync::LazyLock;

pub struct Shandian;
pub static X: Shandian = Shandian;

const BASES: &[&str] = &["http://sd.sduc.site", "http://sduc.cloud"];

fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}
static ITEM: LazyLock<Selector> = LazyLock::new(|| sel(".module-search-item"));
static PIC_A: LazyLock<Selector> = LazyLock::new(|| sel(".module-item-pic a[href]"));
static TITLE_A: LazyLock<Selector> = LazyLock::new(|| sel(".video-info-header h3 a"));
static SERIAL: LazyLock<Selector> = LazyLock::new(|| sel(".video-serial"));
static INFO: LazyLock<Selector> = LazyLock::new(|| sel(".video-info-items"));
static AUX: LazyLock<Selector> = LazyLock::new(|| sel(".video-info-aux .tag-link a"));
static DL: LazyLock<Selector> = LazyLock::new(|| sel("#download-list [data-clipboard-text], #download-list a[href]"));

struct Item {
    title: String,
    url: String,
    note: String,
}

fn text(e: ElementRef) -> String {
    squash(&e.text().collect::<Vec<_>>().join(" "))
}

impl Site for Shandian {
    fn id(&self) -> &'static str {
        "shandian"
    }
    fn name(&self) -> &'static str {
        "闪电优汐"
    }
    fn home(&self) -> &'static str {
        BASES[0]
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let mut last = String::new();
        let mut found = None;
        for base in BASES {
            let url = format!("{base}/index.php/vod/search/wd/{}.html", enc(&q));
            match get_text(&url).map(unwrap_json) {
                Ok(h) if h.contains("module-search-item") || h.contains("module-items") => {
                    found = Some((url, h));
                    break;
                }
                Ok(_) => last = "页面结构不对（可能改版）".into(),
                Err(e) => last = e,
            }
        }
        let Some((list_url, html)) = found else {
            return Err(format!("闪电优汐请求失败：{last}"));
        };
        let items = parse_list(&html, &list_url);
        let urls: Vec<String> = items.iter().map(|i| i.url.clone()).collect();
        let pages = fetch_all(&urls);
        let mut out = vec![];
        for (it, page) in items.iter().zip(pages) {
            let Ok(page) = page.map(unwrap_json) else { continue };
            let doc = Html::parse_document(&page);
            let hrefs: Vec<String> = doc
                .select(&DL)
                .filter_map(|e| e.value().attr("data-clipboard-text").or_else(|| e.value().attr("href")))
                .map(|s| s.trim().to_string())
                .collect();
            let h = Hit::new(&it.title, &it.note, &it.url, "", &hrefs);
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}

/// 站点（ThinkPHP）见到 Accept 里有 application/json 时会把整页 HTML 包成一个 JSON 字符串返回，这里解开
fn unwrap_json(body: String) -> String {
    if body.trim_start().starts_with('"') {
        serde_json::from_str::<String>(body.trim()).unwrap_or(body)
    } else {
        body
    }
}

fn parse_list(html: &str, base: &str) -> Vec<Item> {
    let doc = Html::parse_document(html);
    let mut out: Vec<Item> = vec![];
    for it in doc.select(&ITEM) {
        let Some(href) = it.select(&PIC_A).next().and_then(|a| a.value().attr("href")) else { continue };
        if !href.contains("/vod/detail/") {
            continue;
        }
        let url = abs(base, href);
        let title = it.select(&TITLE_A).next().map(text).unwrap_or_default();
        if title.is_empty() || out.iter().any(|x| x.url == url) {
            continue;
        }
        let mut note = vec![];
        if let Some(s) = it.select(&SERIAL).next().map(text).filter(|s| !s.is_empty()) {
            note.push(s);
        }
        let tags: Vec<String> = it.select(&AUX).map(text).filter(|s| !s.is_empty()).collect();
        if !tags.is_empty() {
            note.push(tags.join(" / "));
        }
        for info in it.select(&INFO) {
            let t = text(info);
            if !t.is_empty() {
                note.push(t);
            }
        }
        out.push(Item { title, url, note: note.join("\n") });
        if out.len() >= 12 {
            break;
        }
    }
    out
}
