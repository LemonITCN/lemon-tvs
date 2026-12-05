//! 网站：小宇影视 xykmovie（https://xykmovie.com）
//! 参考 PanSou 插件 xiaoyu（MIT）。
//! 搜索方式：GET /s/1/<词> 取 `.search-list .item`，网盘地址在 `.name a.open` 的 data-url 里（Base64，常省略 https://），
//! 提取码在 data-code，`.atips` 依次是更新时间和简介；不进详情页。

use super::super::{enc, Hit, Site};
use super::{get_ref, sel, text};
use crate::links::extract_links;
use base64::Engine;
use scraper::Html;

pub struct Xiaoyu;
pub static X: Xiaoyu = Xiaoyu;

const BASE: &str = "https://xykmovie.com";

fn decode_url(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    let engines = [base64::engine::general_purpose::STANDARD, base64::engine::general_purpose::STANDARD_NO_PAD];
    let raw = engines.iter().find_map(|e| e.decode(v).ok())?;
    let s = String::from_utf8(raw).ok()?;
    let s = s.trim().trim_end_matches('#').to_string();
    if s.is_empty() {
        None
    } else if s.contains("://") || s.starts_with("magnet:") {
        Some(s)
    } else {
        Some(format!("https://{s}"))
    }
}

impl Site for Xiaoyu {
    fn id(&self) -> &'static str {
        "xiaoyu"
    }
    fn name(&self) -> &'static str {
        "小宇影视"
    }
    fn home(&self) -> &'static str {
        "https://xykmovie.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/s/1/{}", enc(q));
        let html = get_ref(&url, &format!("{BASE}/")).map_err(|e| format!("小宇影视搜索失败：{e}"))?;
        let doc = Html::parse_document(&html);
        let open_sel = sel(".name a.open");
        let tips_sel = sel(".atips");
        let mut out = vec![];
        for it in doc.select(&sel(".search-list .item")) {
            let Some(a) = it.select(&open_sel).next() else { continue };
            let title = text(a);
            let Some(link) = a.value().attr("data-url").and_then(decode_url) else { continue };
            let code = a.value().attr("data-code").unwrap_or("").trim();
            let tips: Vec<String> = it.select(&tips_sel).map(text).collect();
            // 提取码写成「提取码：xxxx」让链接解析器认出来（地址里已带 pwd 时以地址为准）
            let nearby = if code.is_empty() { String::new() } else { format!(" 提取码：{code}") };
            let links = extract_links(&format!("{link}{nearby}"), &[]);
            if links.is_empty() {
                continue;
            }
            let note = tips.get(1).cloned().unwrap_or_default();
            let mut h = Hit::new(&title, if note.is_empty() { &title } else { &note }, &url, "", &[]);
            h.date = tips.first().cloned().unwrap_or_default();
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
