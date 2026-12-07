//! 网站来源：各种影视 / 网盘搜索网站（参考 fish2018/pansou 的插件，MIT，逐个用 Rust 重写）。
//!
//! 新增一个网站：
//! 1. 在本目录建 `<id>.rs`，实现 [`Site`]（只用 crate::net 发请求，crate::links 解析链接）；
//! 2. 在所在组目录 bN/mod.rs 里加 `mod <id>;` 并把实例加进 `SITES`；
//! 3. 在 tests 里加一个 `#[ignore]` 的联网测试，`cargo test -p lemon-tvs-core sites:: -- --ignored --nocapture` 实测。
//!
//! 约定：
//! - `search` 只返回带网盘链接的条目；每条的 title 尽量是片名，note 放网站上的简介 / 原文（不超过 2000 字）。
//! - 需要进详情页才能拿到链接的，详情页最多取前 12 个，并发 ≤ 4（用 [`fetch_all`]）。
//! - 单次请求超时 ≤ 10 秒；整个 search 尽量 15 秒内结束。
//! - 网站失效 / 被墙 / 改版时返回 Err（中文原因），不要 panic。

use crate::db::Candidate;
use crate::links::{extract_links, ParsedLink};
use crate::net::{self, Request};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub trait Site: Sync {
    /// 唯一标识（英文小写），也是 source 字段里 `site:<id>` 的 id
    fn id(&self) -> &'static str;
    /// 显示名（中文网站名）
    fn name(&self) -> &'static str;
    /// 网站首页
    fn home(&self) -> &'static str;
    fn search(&self, q: &str) -> Result<Vec<Hit>, String>;
}

/// 网站返回的一条结果
#[derive(Debug, Clone, Default)]
pub struct Hit {
    pub title: String,
    pub note: String,
    /// 网站上这条资源的页面（没有就填搜索页）
    pub page: String,
    /// 发布 / 更新时间（RFC 3339 或 YYYY-MM-DD，可空）
    pub date: String,
    pub links: Vec<ParsedLink>,
    /// 文件大小（种子站给的，如「1.75 GB」）
    pub size: String,
}

impl Hit {
    /// 从一段文字（及超链接）里取链接
    pub fn new(title: &str, note: &str, page: &str, text_with_links: &str, hrefs: &[String]) -> Hit {
        Hit {
            title: title.trim().chars().take(200).collect(),
            note: note.trim().chars().take(2000).collect(),
            page: page.to_string(),
            date: String::new(),
            links: extract_links(text_with_links, hrefs),
            size: String::new(),
        }
    }
}

// ---- 网站列表：分 4 组，每组目录 bN/ 的 mod.rs 导出 SITES ----
mod b1;
mod b2;
mod b3;
mod b4;
mod dl;
mod ikantv;
mod pansou;

pub static ALL: LazyLock<Vec<&'static dyn Site>> =
    LazyLock::new(|| [&[&ikantv::X as &dyn Site, &pansou::X][..], b1::SITES, b2::SITES, b3::SITES, b4::SITES, dl::SITES].concat());

/// 下载类来源（种子站）：结果放在「下载」分区
pub fn is_download_site(id: &str) -> bool {
    dl::SITES.iter().any(|s| s.id() == id) || id == "clmao"
}

pub fn find(id: &str) -> Option<&'static dyn Site> {
    ALL.iter().copied().find(|s| s.id() == id)
}

// ---- 公用工具 ----

/// GET 文本（浏览器 UA）
pub fn get_text(url: &str) -> Result<String, String> {
    let r = net::send(Request::get(url).header("User-Agent", net::UA_BROWSER).header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8").timeout(10))?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    Ok(r.text())
}

/// GET JSON
pub fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let r = net::send(Request::get(url).header("User-Agent", net::UA_BROWSER).header("Accept", "application/json").timeout(10))?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    r.json()
}

/// 并发取多个页面（≤4 并发），返回与输入同序的结果
pub fn fetch_all(urls: &[String]) -> Vec<Result<String, String>> {
    let out: Mutex<Vec<Option<Result<String, String>>>> = Mutex::new(vec![None; urls.len()]);
    let idx: Vec<usize> = (0..urls.len()).collect();
    net::map_concurrent(&idx, 4, |&i| {
        let r = get_text(&urls[i]);
        out.lock().unwrap()[i] = Some(r);
    });
    out.into_inner().unwrap().into_iter().map(|x| x.unwrap_or_else(|| Err("未请求".into()))).collect()
}

pub fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// 相对地址转绝对地址
pub fn abs(base: &str, href: &str) -> String {
    url::Url::parse(base).and_then(|b| b.join(href)).map(|u| u.to_string()).unwrap_or_else(|_| href.to_string())
}

static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Vec<Candidate>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn clear_cache() {
    CACHE.lock().unwrap().clear();
}

/// 搜索一个网站并转成索引候选（15 分钟缓存）
pub fn search_site(site: &dyn Site, q: &str) -> Result<Vec<Candidate>, String> {
    let key = format!("{}:{}", site.id(), q.to_lowercase());
    if let Some((at, v)) = CACHE.lock().unwrap().get(&key) {
        if at.elapsed() < Duration::from_secs(15 * 60) {
            return Ok(v.clone());
        }
    }
    let hits = site.search(q)?;
    let now = crate::util::now_iso();
    let mut out = vec![];
    for h in hits {
        let date = normalize_date(&h.date).unwrap_or_else(|| now.clone());
        for l in &h.links {
            out.push(Candidate {
                title: if h.title.is_empty() { crate::links::clean_title(&h.note) } else { h.title.clone() },
                note: if h.note.is_empty() { h.title.clone() } else { h.note.clone() },
                url: l.url.clone(),
                password: l.password.clone(),
                provider: l.provider.clone(),
                share_id: l.share_id.clone(),
                source: format!("site:{}", site.id()),
                source_url: if h.page.is_empty() { site.home().to_string() } else { h.page.clone() },
                discovered_at: date.clone(),
                size: h.size.clone(),
            });
        }
    }
    let mut cache = CACHE.lock().unwrap();
    if cache.len() > 300 {
        cache.clear();
    }
    cache.insert(key, (Instant::now(), out.clone()));
    Ok(out)
}

fn normalize_date(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(x) = crate::util::parse_iso(s) {
        return Some(x);
    }
    // YYYY-MM-DD[ HH:MM[:SS]]
    let d: String = s.chars().take(10).collect();
    if d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' {
        let t = s.get(11..).unwrap_or("").trim();
        let t = if t.len() >= 5 { format!("{}:00", &t[..5]) } else { "00:00:00".into() };
        let t = if t.len() > 8 { t[..8].to_string() } else { t };
        return crate::util::parse_iso(&format!("{d}T{t}+08:00"));
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::normalize_date("2026-11-02").as_deref(), Some("2026-11-01T16:00:00.000Z"));
        assert_eq!(super::normalize_date("2026-11-02 10:30").as_deref(), Some("2026-11-02T02:30:00.000Z"));
        assert!(super::normalize_date("昨天").is_none());
    }
}
