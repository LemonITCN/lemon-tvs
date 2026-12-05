//! 夸克影视（https://www.quarktv.com），参考 PanSou 插件 quarktv（MIT）。
//! 搜索方式：WordPress 站内搜索 `/?s=<词>` 的 HTML 列表（article.excerpt），
//! 每条按文章 ID 调网站自带的 postkit 接口 `/wp-json/postkit/v1/pan_view` 取网盘链接，不必打开详情页。
//! 该接口在 Cloudflare 后面限频很严（连发 3 次左右就 429，约 5 秒 1 次可持续），
//! 所以按列表顺序逐个请求（最多 8 个），遇 429 等 4 秒重试一次，整体 12 秒截止，靠前的结果优先。

use super::super::{enc, get_text, Hit, Site};
use super::{sel, text_of};
use crate::net::{self, Request};
use scraper::Html;
use std::time::{Duration, Instant};

pub struct QuarkTv;
pub static X: QuarkTv = QuarkTv;

const BASE: &str = "https://www.quarktv.com";

struct Item {
    id: String,
    title: String,
    note: String,
    page: String,
    date: String,
}

impl Site for QuarkTv {
    fn id(&self) -> &'static str {
        "quarktv"
    }
    fn name(&self) -> &'static str {
        "夸克影视"
    }
    fn home(&self) -> &'static str {
        "https://www.quarktv.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let t0 = Instant::now();
        let html = get_text(&format!("{BASE}/?s={}", enc(q)))?;
        let items = parse_list(&html);
        let mut out = vec![];
        let mut last_err = None;
        for it in &items {
            if t0.elapsed() > Duration::from_secs(12) {
                break;
            }
            let mut r = fetch_links(it);
            if matches!(&r, Err(e) if e == "HTTP 429") && t0.elapsed() < Duration::from_secs(8) {
                std::thread::sleep(Duration::from_secs(4));
                r = fetch_links(it);
            }
            match r {
                Ok((text, hrefs)) => {
                    let mut h = Hit::new(&it.title, &it.note, &it.page, &text, &hrefs);
                    h.date = it.date.clone();
                    if !h.links.is_empty() {
                        out.push(h);
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }
        match last_err {
            Some(e) if out.is_empty() => Err(format!("取链接接口失败：{e}")),
            _ => Ok(out),
        }
    }
}

fn parse_list(html: &str) -> Vec<Item> {
    let doc = Html::parse_document(html);
    let id_re = regex::Regex::new(r"/(\d+)\.html").ok();
    let mut out = vec![];
    for art in doc.select(&sel("article.excerpt")) {
        let Some(a) = art.select(&sel("header h2 a")).next() else { continue };
        let Some(href) = a.value().attr("href") else { continue };
        let Some(id) = id_re.as_ref().and_then(|re| re.captures(href)).map(|c| c[1].to_string()) else { continue };
        let title = text_of(a);
        if title.is_empty() {
            continue;
        }
        let note = art.select(&sel("p.note")).next().map(text_of).unwrap_or_default();
        let date = art.select(&sel(".meta time")).next().map(text_of).unwrap_or_default();
        out.push(Item { id, title, note, page: href.to_string(), date });
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// 调 postkit 接口，返回（链接文字，超链接）
fn fetch_links(it: &Item) -> Result<(String, Vec<String>), String> {
    let url = format!("{BASE}/wp-json/postkit/v1/pan_view?post_id={}&visitor_id=pk_{}", it.id, crate::util::random_hex(6));
    let r = net::send(
        Request::get(&url)
            .header("User-Agent", net::UA_BROWSER)
            .header("Accept", "application/json")
            .header("Referer", it.page.clone())
            .timeout(10),
    )?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    let v = r.json()?;
    let mut text = String::new();
    let mut hrefs = vec![];
    for res in v["resources"].as_array().into_iter().flatten() {
        if let Some(u) = res["url"].as_str().map(str::trim).filter(|u| !u.is_empty()) {
            text.push_str(u);
            text.push('\n');
            hrefs.push(u.to_string());
        }
    }
    Ok((text, hrefs))
}
