//! 网站来源第 2 组。每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。
//!
//! 本组公用的小工具也放在这里（HTML 取文字 / 取属性里的链接、带 Referer 的请求、苹果 CMS 模板站）。

use super::{Hit, Site};
use crate::links::{extract_links, ParsedLink};
use crate::net::{self, Request};
use scraper::{ElementRef, Html, Selector};
use std::sync::Mutex;

mod duoduo;
mod hdmoli;
mod kkv;
mod muou;
mod nyaa;
mod pan365;
mod quarkres;
mod sousou;
mod xiaoyu;
mod yunsou;

pub static SITES: &[&dyn Site] = &[
    &duoduo::X,
    &hdmoli::X,
    &kkv::X,
    &nyaa::X,
    &sousou::X,
    &xiaoyu::X,
    &yunsou::X,
    &quarkres::X,
    &muou::X,
    &pan365::X,
];

// ---- 本组公用工具 ----

/// 解析 CSS 选择器（只用于代码里写死的常量选择器）
fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap_or_else(|_| Selector::parse("*").expect("通配选择器"))
}

/// 元素的纯文字（空白折叠为单个空格）
fn text(el: ElementRef) -> String {
    let joined: String = el.text().collect::<Vec<_>>().join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 元素（含自身）上所有可能放链接的属性值：href / data-url / data-clipboard-text / data-link
fn attr_links(el: ElementRef) -> Vec<String> {
    const KEYS: [&str; 4] = ["href", "data-url", "data-clipboard-text", "data-link"];
    let mut out = vec![];
    let mut push = |e: ElementRef| {
        for k in KEYS {
            if let Some(v) = e.value().attr(k) {
                let v = v.trim();
                let low = v.to_ascii_lowercase();
                if low.starts_with("http") || low.starts_with("magnet:") || low.starts_with("ed2k:") {
                    out.push(v.to_string());
                }
            }
        }
    };
    push(el);
    for d in el.descendants().filter_map(ElementRef::wrap) {
        push(d);
    }
    out
}

/// 从一个元素里取网盘链接：文字里的地址 + 属性里的地址，附近的提取码一起识别
fn links_in(el: ElementRef) -> Vec<ParsedLink> {
    // 按块换行，避免相邻两条链接的提取码串在一起
    let mut buf = String::new();
    for t in el.text() {
        buf.push_str(t);
        buf.push('\n');
    }
    extract_links(&buf, &attr_links(el))
}

/// 文档里所有匹配元素中的链接（按网盘 + 分享 ID 去重）
fn links_in_all(doc: &Html, css: &str) -> Vec<ParsedLink> {
    let mut out: Vec<ParsedLink> = vec![];
    for el in doc.select(&sel(css)) {
        for l in links_in(el) {
            if !out.iter().any(|x| x.provider == l.provider && x.share_id == l.share_id) {
                out.push(l);
            }
        }
    }
    out
}

/// HTML 实体解码（&amp; &lrm; &#39; 等）
fn unescape(s: &str) -> String {
    let frag = Html::parse_fragment(s);
    let t: String = frag.root_element().text().collect();
    t.trim().to_string()
}

/// 带 Referer 的 GET（浏览器 UA，10 秒超时）。
/// Accept 里不放 application/json：苹果 CMS 站看到它会把整页 HTML 包成 JSON 字符串返回。
fn get_ref(url: &str, referer: &str) -> Result<String, String> {
    let r = net::send(
        Request::get(url)
            .header("User-Agent", net::UA_BROWSER)
            .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
            .header("Accept-Language", "zh-CN,zh;q=0.9,en;q=0.8")
            .header("Referer", referer)
            .timeout(10),
    )?;
    if !r.ok() {
        let body = r.text();
        if ["搜索太快", "过于频繁", "太频繁"].iter().any(|k| body.contains(k)) {
            return Err(format!("HTTP {}（网站提示搜索太频繁，稍后再试）", r.status));
        }
        return Err(format!("HTTP {}", r.status));
    }
    Ok(r.text())
}

/// 并发（≤4）取多个页面，都带同一个 Referer，结果与输入同序
fn fetch_all(urls: &[String], referer: &str) -> Vec<Result<String, String>> {
    let out: Mutex<Vec<Option<Result<String, String>>>> = Mutex::new(vec![None; urls.len()]);
    let idx: Vec<usize> = (0..urls.len()).collect();
    net::map_concurrent(&idx, 4, |&i| {
        let r = get_ref(&urls[i], referer);
        if let Ok(mut o) = out.lock() {
            o[i] = Some(r);
        }
    });
    out.into_inner()
        .unwrap_or_default()
        .into_iter()
        .map(|x| x.unwrap_or_else(|| Err("未请求".into())))
        .collect()
}

/// 苹果 CMS（maccms）常见模板站：`/index.php/vod/search/wd/<词>.html` 搜索，
/// 结果 `.module-search-item`，详情页 `#download-list` 里放网盘地址（data-clipboard-text / href）。
fn maccms_search(base: &str, q: &str) -> Result<Vec<Hit>, String> {
    let url = format!("{base}/index.php/vod/search/wd/{}.html", super::enc(q));
    let html = get_ref(&url, &format!("{base}/"))?;
    let items: Vec<(String, String, String)> = {
        let doc = Html::parse_document(&html);
        let a_sel = sel(".video-info-header h3 a");
        doc.select(&sel(".module-search-item"))
            .filter_map(|it| {
                let a = it.select(&a_sel).next()?;
                let href = a.value().attr("href")?;
                let title = a.value().attr("title").map(str::to_string).unwrap_or_else(|| text(a));
                let mut note = vec![];
                for css in [".video-serial", ".video-info-items"] {
                    for e in it.select(&sel(css)) {
                        note.push(text(e));
                    }
                }
                Some((title, super::abs(&url, href), note.join("\n")))
            })
            .take(12)
            .collect()
    };
    if items.is_empty() {
        return Ok(vec![]);
    }
    let pages: Vec<String> = items.iter().map(|x| x.1.clone()).collect();
    let mut out = vec![];
    for ((title, page, note), res) in items.into_iter().zip(fetch_all(&pages, &url)) {
        let Ok(body) = res else { continue };
        let doc = Html::parse_document(&body);
        let links = links_in_all(&doc, "#download-list");
        if links.is_empty() {
            continue;
        }
        let mut h = Hit::new(&title, &note, &page, "", &[]);
        h.links = links;
        out.push(h);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::SITES;
    use crate::db::Resource;
    use std::sync::Mutex;
    use std::time::Instant;

    /// 联网实测一个网站：搜索、打印前几条，抽查链接有效性
    fn run(id: &str, q: &str) {
        let site = SITES.iter().find(|s| s.id() == id).expect("网站未注册");
        let t = Instant::now();
        let hits = match site.search(q) {
            Ok(h) => h,
            Err(e) => panic!("[{id}] 搜索失败：{e}"),
        };
        let cost = t.elapsed();
        for h in hits.iter().take(3) {
            println!("[{id}] {} | {} | {} | {:?}", h.title, h.page, h.date, h.links.first().map(|l| (&l.url, &l.password)));
        }
        let links: Vec<_> = hits.iter().flat_map(|h| h.links.clone()).collect();
        let counts = Mutex::new([0usize; 3]);
        let sample: Vec<_> = links.iter().take(40).collect();
        crate::net::map_concurrent(&sample, 6, |l| {
            let r = Resource {
                id: "t".into(),
                title: String::new(),
                note: String::new(),
                url: l.url.clone(),
                password: l.password.clone(),
                provider: l.provider.clone(),
                share_id: l.share_id.clone(),
                source: String::new(),
                source_url: String::new(),
                discovered_at: String::new(),
                updated_at: String::new(),
                health_status: "UNKNOWN".into(),
                health_checked_at: None,
                size: String::new(),
                seeders: None,
                leechers: None,
            };
            let i = match crate::checker::probe(&r) {
                "VALID" => 0,
                "INVALID" => 1,
                _ => 2,
            };
            if let Ok(mut c) = counts.lock() {
                c[i] += 1;
            }
        });
        let c = counts.lock().map(|c| *c).unwrap_or_default();
        println!(
            "[{id}] 测试词「{q}」 结果 {} 条，链接 {} 条，耗时 {:.1}s；抽查 {} 条：VALID {} / INVALID {} / UNKNOWN {}",
            hits.len(),
            links.len(),
            cost.as_secs_f32(),
            sample.len(),
            c[0],
            c[1],
            c[2]
        );
        assert!(hits.iter().any(|h| !h.links.is_empty()), "[{id}] 没有拿到带链接的结果");
    }

    #[test]
    #[ignore]
    fn duoduo() {
        run("duoduo", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn hdmoli() {
        run("hdmoli", "流浪地球");
    }
    #[test]
    #[ignore]
    fn kkv() {
        run("kkv", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn nyaa() {
        run("nyaa", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn sousou() {
        run("sousou", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn xiaoyu() {
        run("xiaoyu", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn yunsou() {
        run("yunsou", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn quarkres() {
        run("quarkres", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn muou() {
        run("muou", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn pan365() {
        run("pan365", "凡人修仙传");
    }
}
