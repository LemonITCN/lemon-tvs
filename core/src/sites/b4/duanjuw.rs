//! 网站：短剧搜索助手 https://sm3.cc/
//! 参考 PanSou 插件 duanjuw（MIT）。
//! 搜索方式：GET `/so/search.php?act=search&q=<词>&page=<n>`，结果是聊天气泡式页面，
//! `.message.system .bubble` 里按「N、《剧名》<br>夸克链接：<a href=…>」逐条列出（每页 5 条），
//! 不用进详情页；并发取前 3 页。只收短剧。

use super::super::{enc, get_text, Hit, Site};
use super::strip_tags;
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::{LazyLock, Mutex};

pub struct Duanjuw;
pub static X: Duanjuw = Duanjuw;

const BASE: &str = "https://sm3.cc";

static ITEM_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s*\d+\s*[、.．]\s*《").unwrap());
static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
static HREF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)href\s*=\s*["']([^"']+)["']"#).unwrap());

impl Site for Duanjuw {
    fn id(&self) -> &'static str {
        "duanjuw"
    }
    fn name(&self) -> &'static str {
        "短剧搜索助手"
    }
    fn home(&self) -> &'static str {
        "https://sm3.cc/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let urls: Vec<String> = (1..=3).map(|p| format!("{BASE}/so/search.php?act=search&q={}&page={p}", enc(q))).collect();
        let pages: Mutex<Vec<(usize, Result<String, String>)>> = Mutex::new(vec![]);
        let idx: Vec<usize> = (0..urls.len()).collect();
        crate::net::map_concurrent(&idx, 3, |&i| {
            let r = get_text(&urls[i]);
            pages.lock().unwrap().push((i, r));
        });
        let mut pages = pages.into_inner().unwrap_or_default();
        pages.sort_by_key(|(i, _)| *i);
        if pages.first().map(|(_, r)| r.is_err()).unwrap_or(true) {
            let e = pages.into_iter().find_map(|(_, r)| r.err()).unwrap_or_default();
            return Err(format!("短剧搜索助手搜索失败：{e}"));
        }
        let mut out: Vec<Hit> = vec![];
        for (i, r) in pages {
            let Ok(html) = r else { continue };
            for h in parse(&html, &urls[i]) {
                if !out.iter().any(|o| o.links[0].share_id == h.links[0].share_id) {
                    out.push(h);
                }
            }
        }
        Ok(out)
    }
}

fn parse(html: &str, page: &str) -> Vec<Hit> {
    let doc = Html::parse_document(html);
    let Ok(s) = Selector::parse(".message.system .bubble") else { return vec![] };
    let mut out = vec![];
    for bubble in doc.select(&s) {
        let inner = BR.replace_all(&bubble.inner_html(), "\n").to_string();
        let starts: Vec<usize> = ITEM_START.find_iter(&inner).map(|m| m.start()).collect();
        for (k, &st) in starts.iter().enumerate() {
            let end = starts.get(k + 1).copied().unwrap_or(inner.len());
            let seg = &inner[st..end];
            let Some(open) = seg.find('《') else { continue };
            let rest = &seg[open + '《'.len_utf8()..];
            let Some(close) = rest.find('》') else { continue };
            let title = strip_tags(&rest[..close]);
            if title.is_empty() {
                continue;
            }
            let hrefs: Vec<String> = HREF.captures_iter(seg).map(|c| c[1].replace("&amp;", "&")).collect();
            let text = strip_tags(seg);
            let h = Hit::new(&title, &text, page, &text, &hrefs);
            if !h.links.is_empty() {
                out.push(h);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_bubble() {
        let html = r#"<div class="message system"><div class="bubble">找到以下相关短剧（共2条）：<br>
<br>
1、《<span style="color:red">霸道总裁</span>爱上我》<br>
夸克链接：<a href="https://pan.quark.cn/s/30f2f5683a3f" target="_blank">https://pan.quark.cn/s/30f2f5683a3f</a><br>
<br>
2、《新<span>霸道总裁</span>爱上我》<br>
夸克链接：<a href="https://pan.quark.cn/s/b10a5a20a9e6" target="_blank">https://pan.quark.cn/s/b10a5a20a9e6</a><br>
</div></div>"#;
        let hits = super::parse(html, "https://sm3.cc/");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "霸道总裁爱上我");
        assert_eq!(hits[1].links[0].share_id, "b10a5a20a9e6");
    }
}
