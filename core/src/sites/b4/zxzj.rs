//! 网站：在线之家 https://www.zxzj.run/（原域名 www.zxzjys.com 现跳转到这里）
//! 参考 PanSou 插件 zxzj（MIT）。
//! 搜索方式：三级页面。
//! 1. 搜索页 `/vodsearch/-------------.html?wd=<词>&submit=`，取 `ul.stui-vodlist li` 的详情页；
//! 2. 详情页（前 12 个）里找标题含「百度 / 夸克 / 迅雷」的线路（`.stui-vodlist__head h3`），取其后播放列表的地址；
//! 3. 播放页的 `player_aaaa` JSON 里 url 就是网盘分享地址。
//!    网站以海外剧为主（美剧 / 韩剧 / 日剧等）。

use super::super::{abs, enc, Hit, Site};
use super::{fetch_html_all, get_html, text_of};
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::LazyLock;

pub struct Zxzj;
pub static X: Zxzj = Zxzj;

const BASE: &str = "https://www.zxzj.run";
/// 单次搜索最多取的网盘播放页
const MAX_PLAY_PAGES: usize = 16;

static PLAYER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"var\s+player_aaaa\s*=\s*(\{.*?\})\s*</script>").unwrap());
static PLAYER_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""url"\s*:\s*"([^"]+)""#).unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"更新：\s*(\d{4}-\d{2}-\d{2}(?: \d{2}:\d{2}(?::\d{2})?)?)").unwrap());

struct Detail {
    title: String,
    page: String,
    note: String,
    date: String,
    plays: Vec<String>,
}

impl Site for Zxzj {
    fn id(&self) -> &'static str {
        "zxzj"
    }
    fn name(&self) -> &'static str {
        "在线之家"
    }
    fn home(&self) -> &'static str {
        "https://www.zxzj.run/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/vodsearch/-------------.html?wd={}&submit=", enc(q));
        let html = get_html(&url).map_err(|e| format!("在线之家搜索失败：{e}"))?;
        let items = parse_search(&html);
        if items.is_empty() {
            return Ok(vec![]);
        }
        let urls: Vec<String> = items.iter().map(|(_, u)| u.clone()).collect();
        let mut details = vec![];
        for (i, r) in fetch_html_all(&urls).into_iter().enumerate() {
            let Ok(page) = r else { continue };
            let d = parse_detail(&page, &items[i].0, &urls[i]);
            if !d.plays.is_empty() {
                details.push(d);
            }
        }
        // 播放页：按详情顺序摊平，限量
        let mut plays: Vec<(usize, String)> = vec![];
        for (i, d) in details.iter().enumerate() {
            for p in &d.plays {
                if plays.len() < MAX_PLAY_PAGES {
                    plays.push((i, p.clone()));
                }
            }
        }
        let play_urls: Vec<String> = plays.iter().map(|(_, u)| u.clone()).collect();
        let mut out: Vec<Hit> = vec![];
        for (k, r) in fetch_html_all(&play_urls).into_iter().enumerate() {
            let Ok(page) = r else { continue };
            let Some(link) = player_url(&page) else { continue };
            let d = &details[plays[k].0];
            let mut h = Hit::new(&d.title, &d.note, &d.page, &link, &[]);
            h.date = d.date.clone();
            if h.links.is_empty() {
                continue;
            }
            // 同一部剧的多条线路合并成一条结果
            if let Some(o) = out.iter_mut().find(|o| o.page == h.page) {
                for l in h.links {
                    if !o.links.iter().any(|x| x.share_id == l.share_id) {
                        o.links.push(l);
                    }
                }
            } else {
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
    for a in doc.select(&sel("ul.stui-vodlist li .stui-vodlist__detail h4 a")) {
        let Some(href) = a.value().attr("href") else { continue };
        let title = a.value().attr("title").map(str::to_string).unwrap_or_else(|| text_of(&a));
        let u = abs(BASE, href);
        if title.is_empty() || out.iter().any(|(_, x)| *x == u) {
            continue;
        }
        out.push((title, u));
        if out.len() >= 12 {
            break;
        }
    }
    out
}

fn parse_detail(html: &str, fallback_title: &str, page: &str) -> Detail {
    let doc = Html::parse_document(html);
    let title = doc.select(&sel(".stui-content__detail h1.title")).next().map(|e| text_of(&e)).filter(|t| !t.is_empty()).unwrap_or_else(|| fallback_title.to_string());
    let mut note_parts: Vec<String> = doc.select(&sel(".stui-content__detail p.data")).map(|e| text_of(&e)).collect();
    if let Some(d) = doc.select(&sel(".stui-content__detail .detail-content")).next() {
        note_parts.push(text_of(&d));
    }
    let note = note_parts.join("\n");
    let date = DATE.captures(&note).map(|c| c[1].to_string()).unwrap_or_default();
    // 按文档顺序遍历「线路标题」与「播放列表」，网盘线路后面的列表才要
    let mut plays = vec![];
    let mut pan_line = false;
    for e in doc.select(&sel(".stui-vodlist__head, ul.stui-content__playlist")) {
        if e.value().name() != "ul" {
            let h3 = e.select(&sel("h3")).next().map(|h| text_of(&h)).unwrap_or_default();
            pan_line = ["百度", "夸克", "迅雷", "网盘"].iter().any(|k| h3.contains(k));
            continue;
        }
        if !pan_line {
            continue;
        }
        for a in e.select(&sel("li a")) {
            if let Some(href) = a.value().attr("href") {
                let u = abs(BASE, href);
                if !plays.contains(&u) {
                    plays.push(u);
                }
            }
        }
        pan_line = false;
    }
    Detail { title, page: page.to_string(), note, date, plays }
}

/// 播放页 player_aaaa 里的网盘地址
fn player_url(html: &str) -> Option<String> {
    let json = PLAYER.captures(html)?.get(1)?.as_str();
    let url = match serde_json::from_str::<serde_json::Value>(json) {
        Ok(v) => v.get("url").and_then(|u| u.as_str()).map(str::to_string),
        Err(_) => PLAYER_URL.captures(json).map(|c| c[1].replace("\\/", "/")),
    }?;
    let url = url.trim().to_string();
    // 少数地址写成「链接|提取码」
    Some(match url.split_once('|') {
        Some((u, p)) => super::with_pwd(u, p),
        None => url,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn player() {
        let html = r#"<script>var player_aaaa={"flag":"play","url":"https:\/\/pan.baidu.com\/s\/1abc?pwd=zxzj","from":"yunpan"}</script>"#;
        assert_eq!(super::player_url(html).as_deref(), Some("https://pan.baidu.com/s/1abc?pwd=zxzj"));
    }
}
