//! SuSu Share（https://susuifa.com），参考 PanSou 插件 susu（MIT）。
//! 搜索方式：WordPress（B2 主题）站内搜索 `/?type=post&s=<词>` 的 HTML 列表（.post-list-item，id=item-<文章ID>），
//! 每篇文章先 POST `getDownloadData` 拿下载按钮列表，再逐个按钮 POST `getDownloadPageData`，
//! 返回的 button.url 是 JWT，解出载荷里的 data.url 即网盘链接。文章最多 8 篇，全部请求并发 ≤ 4。

use super::super::{enc, get_text, Hit, Site};
use super::{par_map, sel, text_of};
use crate::net::{self, Request};
use base64::Engine;
use scraper::Html;

pub struct Susu;
pub static X: Susu = Susu;

const BASE: &str = "https://susuifa.com";
const MAX_POSTS: usize = 8;

struct Item {
    id: String,
    title: String,
    note: String,
    date: String,
}

impl Site for Susu {
    fn id(&self) -> &'static str {
        "susu"
    }
    fn name(&self) -> &'static str {
        "SuSu Share"
    }
    fn home(&self) -> &'static str {
        "https://susuifa.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let html = get_text(&format!("{BASE}/?type=post&s={}", enc(q)))?;
        let items = parse_list(&html);
        if items.is_empty() {
            return Ok(vec![]);
        }
        // 第一步：每篇文章的按钮（组序号, 按钮序号, 按钮名）
        let groups = par_map(&items, 4, |it| buttons(&it.id));
        let mut tasks: Vec<(usize, usize, usize, String)> = vec![];
        for (k, g) in groups.into_iter().enumerate() {
            let Some(Ok(list)) = g else { continue };
            for (gi, bi, name) in list {
                tasks.push((k, gi, bi, name));
            }
        }
        // 第二步：逐个按钮取真实链接
        let links = par_map(&tasks, 4, |(k, gi, bi, _)| button_url(&items[*k].id, *gi, *bi));
        let mut texts: Vec<String> = vec![String::new(); items.len()];
        for ((k, _, _, name), r) in tasks.iter().zip(links) {
            if let Some(Ok(u)) = r {
                texts[*k].push_str(&format!("{name}：{u}\n"));
            }
        }
        let mut out = vec![];
        for (it, text) in items.iter().zip(texts) {
            let page = format!("{BASE}/{}.html", it.id);
            let mut h = Hit::new(&it.title, &it.note, &page, &text, &[]);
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
    for li in doc.select(&sel(".post-list-item")) {
        let Some(id) = li.value().attr("id").and_then(|x| x.strip_prefix("item-")).filter(|x| x.chars().all(|c| c.is_ascii_digit())) else {
            continue;
        };
        let Some(title) = li.select(&sel(".post-info h2 a")).next().map(text_of).filter(|x| !x.is_empty()) else { continue };
        let excerpt = li.select(&sel(".post-excerpt")).next().map(text_of).unwrap_or_default();
        let cats: Vec<String> = li.select(&sel(".post-list-cat-item")).map(text_of).collect();
        let note = [cats.join(" / "), excerpt].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
        let date = li.select(&sel("time.b2timeago")).next().and_then(|t| t.value().attr("datetime")).unwrap_or("").to_string();
        out.push(Item { id: id.to_string(), title, note, date });
        if out.len() >= MAX_POSTS {
            break;
        }
    }
    out
}

fn post(url: &str, form: &[(&str, String)], referer: String) -> Result<serde_json::Value, String> {
    let r = net::send(
        Request::post_form(url, form)
            .header("User-Agent", net::UA_BROWSER)
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", BASE)
            .header("Referer", referer)
            .timeout(10),
    )?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    r.json()
}

fn buttons(post_id: &str) -> Result<Vec<(usize, usize, String)>, String> {
    let v = post(
        &format!("{BASE}/?rest_route=/b2/v1/getDownloadData"),
        &[("post_id", post_id.to_string()), ("guest", String::new())],
        format!("{BASE}/{post_id}.html"),
    )?;
    let mut out = vec![];
    for (gi, g) in v.as_array().into_iter().flatten().enumerate() {
        for (bi, b) in g["button"].as_array().into_iter().flatten().enumerate() {
            out.push((gi, bi, b["name"].as_str().unwrap_or("").trim().to_string()));
        }
    }
    Ok(out)
}

fn button_url(post_id: &str, gi: usize, bi: usize) -> Result<String, String> {
    let v = post(
        &format!("{BASE}/?rest_route=/b2/v1/getDownloadPageData"),
        &[("post_id", post_id.to_string()), ("index", gi.to_string()), ("i", bi.to_string()), ("guest", String::new())],
        format!("{BASE}/download?post_id={post_id}&index={gi}&i={bi}"),
    )?;
    let raw = v["button"]["url"].as_str().unwrap_or("").trim();
    if raw.is_empty() {
        return Err("按钮没有链接".into());
    }
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Ok(raw.to_string());
    }
    // JWT：取第二段载荷
    let payload = raw.split('.').nth(1).ok_or("链接格式不对")?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| "链接解码失败".to_string())?;
    let p: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| "链接解码失败".to_string())?;
    p["data"]["url"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(|| "链接为空".into())
}
