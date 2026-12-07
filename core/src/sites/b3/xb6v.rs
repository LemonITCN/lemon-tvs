//! 新版6v电影网（https://www.xb6v.com）
//! 参考 PanSou 插件 xb6v（MIT）。
//! 搜索方式：帝国 CMS 表单 POST /e/search/so.php → 返回 result/?searchid=N →
//! GET 结果页取 `ul#post_container li.post` → 进详情页（最多 12 个）取磁力与网盘链接。

use super::super::{abs, fetch_all, Hit, Site};
use super::squash;
use crate::net::{self, Request};
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::LazyLock;

pub struct Xb6v;
pub static X: Xb6v = Xb6v;

const BASE: &str = "https://www.xb6v.com";

static SEARCH_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"result/\?searchid=(\d+)").unwrap());
static ITEM: LazyLock<Selector> = LazyLock::new(|| Selector::parse("ul#post_container li.post").unwrap());
static ITEM_A: LazyLock<Selector> = LazyLock::new(|| Selector::parse("h2 a[href]").unwrap());
static ITEM_DATE: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".info_date").unwrap());
static D_TITLE: LazyLock<Selector> = LazyLock::new(|| Selector::parse("#content h1, .mainleft h1").unwrap());
/// 正文区，按优先级逐个找（写成一个组合选择器会按文档顺序先命中 body）
static D_BODY: LazyLock<Vec<Selector>> =
    LazyLock::new(|| ["#post_content", ".post_content", ".context", "body"].iter().map(|x| Selector::parse(x).unwrap()).collect());
static D_A: LazyLock<Selector> = LazyLock::new(|| Selector::parse("a[href]").unwrap());

struct Item {
    title: String,
    url: String,
    date: String,
}

impl Site for Xb6v {
    fn id(&self) -> &'static str {
        "xb6v"
    }
    fn name(&self) -> &'static str {
        "新版6v电影网"
    }
    fn home(&self) -> &'static str {
        BASE
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let form = [
            ("show", "title".to_string()),
            ("tempid", "1".to_string()),
            ("tbname", "article".to_string()),
            ("mid", "1".to_string()),
            ("dopost", "search".to_string()),
            ("submit", String::new()),
            ("keyboard", q.clone()),
        ];
        let url = format!("{BASE}/e/search/so.php");
        let mut req = Request::post_form(&url, &form)
            .header("User-Agent", net::UA_BROWSER)
            .header("Referer", format!("{BASE}/"))
            .header("Accept", "text/html,*/*;q=0.8")
            .timeout(10);
        req.follow_redirects = false;
        let r = net::send(req).map_err(|e| format!("6v 电影网请求失败：{e}"))?;
        let body = r.text();
        let Some(id) = SEARCH_ID.captures(&body).and_then(|c| c.get(1)) else {
            if r.status == 200 && body.contains("没有搜索到") {
                return Ok(vec![]);
            }
            return Err(format!("6v 电影网搜索没有返回结果页（HTTP {}，可能改版）", r.status));
        };
        let list_url = format!("{BASE}/e/search/result/?searchid={}", id.as_str());
        let html = super::super::get_text(&list_url).map_err(|e| format!("6v 电影网结果页打开失败：{e}"))?;
        let items = parse_list(&html, &list_url);
        let items: Vec<Item> = items.into_iter().take(12).collect();
        let urls: Vec<String> = items.iter().map(|i| i.url.clone()).collect();
        let pages = fetch_all(&urls);
        let mut out = vec![];
        for (it, page) in items.iter().zip(pages) {
            let Ok(page) = page else { continue };
            if let Some(h) = parse_detail(&page, it) {
                out.push(h);
            }
        }
        Ok(out)
    }
}

fn parse_list(html: &str, base: &str) -> Vec<Item> {
    let doc = Html::parse_document(html);
    let mut out: Vec<Item> = vec![];
    for li in doc.select(&ITEM) {
        let Some(a) = li.select(&ITEM_A).next() else { continue };
        let href = a.value().attr("href").unwrap_or("");
        if !href.contains(".html") {
            continue;
        }
        let title = squash(&a.text().collect::<String>());
        let url = abs(base, href);
        if title.is_empty() || out.iter().any(|x| x.url == url) {
            continue;
        }
        let date = li.select(&ITEM_DATE).next().map(|d| squash(&d.text().collect::<String>())).unwrap_or_default();
        out.push(Item { title, url, date });
    }
    out
}

fn parse_detail(html: &str, it: &Item) -> Option<Hit> {
    let doc = Html::parse_document(html);
    let title = doc.select(&D_TITLE).next().map(|h| squash(&h.text().collect::<String>())).filter(|t| !t.is_empty());
    let title = title.unwrap_or_else(|| it.title.clone());
    let body = D_BODY.iter().find_map(|sel| doc.select(sel).next())?;
    // 正文里夹着 <script> / <style>，只取看得见的文字
    let text = body
        .descendants()
        .filter_map(|n| {
            let t = n.value().as_text()?;
            let parent = n.parent().and_then(|p| p.value().as_element().map(|e| e.name()));
            (!matches!(parent, Some("script" | "style"))).then(|| t.to_string())
        })
        .collect::<Vec<_>>()
        .join("\n");
    let hrefs: Vec<String> = body.select(&D_A).filter_map(|a| a.value().attr("href")).map(|h| h.trim().to_string()).collect();
    let note: String = squash(&text).chars().take(500).collect();
    let mut h = Hit::new(&title, &note, &it.url, &text, &hrefs);
    if h.links.is_empty() {
        return None;
    }
    h.date = it.date.clone();
    Some(h)
}
