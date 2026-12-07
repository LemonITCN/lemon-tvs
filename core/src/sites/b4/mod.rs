//! 网站来源第 4 组。每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。

use super::Site;
use crate::net::{self, Request};
use std::sync::Mutex;

mod clmao;
mod duanjuw;
mod erxiaopan;
mod feikuai;
mod hunhepan;
mod meitizy;
mod xiaokupan;
mod zxzj;

pub static SITES: &[&dyn Site] = &[
    &feikuai::X,
    &hunhepan::X,
    &meitizy::X,
    &xiaokupan::X,
    &zxzj::X,
    &duanjuw::X,
    &clmao::X,
    &erxiaopan::X,
];

// ---- 本组公用的小工具 ----

/// 带额外请求头的 GET，返回文本（浏览器 UA，10 秒超时）
fn get_with(url: &str, headers: &[(&'static str, String)]) -> Result<String, String> {
    let mut req = Request::get(url).header("User-Agent", net::UA_BROWSER).header("Accept-Language", "zh-CN,zh;q=0.9").timeout(10);
    for (k, v) in headers {
        req = req.header(k, v.clone());
    }
    let r = net::send(req)?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    Ok(r.text())
}

/// 只要 HTML 的 GET。框架的 get_text 的 Accept 里带 application/json，
/// maccms 模板的网站（在线之家、二小盘）见到它会把整页 HTML 编码成一个 JSON 字符串返回，所以这里单独发。
fn get_html(url: &str) -> Result<String, String> {
    get_with(url, &[("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".into())])
}

/// 并发（≤4）取多个 HTML 页面，返回与输入同序的结果
fn fetch_html_all(urls: &[String]) -> Vec<Result<String, String>> {
    let out: Mutex<Vec<Option<Result<String, String>>>> = Mutex::new(vec![None; urls.len()]);
    let idx: Vec<usize> = (0..urls.len()).collect();
    net::map_concurrent(&idx, 4, |&i| {
        let r = get_html(&urls[i]);
        if let Ok(mut o) = out.lock() {
            o[i] = Some(r);
        }
    });
    out.into_inner().unwrap_or_default().into_iter().map(|x| x.unwrap_or_else(|| Err("未请求".into()))).collect()
}

/// POST JSON，返回 JSON（浏览器 UA，10 秒超时）
fn post_json(url: &str, body: &serde_json::Value, headers: &[(&'static str, String)]) -> Result<serde_json::Value, String> {
    let mut req = Request::post_json(url, body)
        .header("User-Agent", net::UA_BROWSER)
        .header("Accept", "application/json, text/plain, */*")
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .timeout(10);
    for (k, v) in headers {
        req = req.header(k, v.clone());
    }
    let r = net::send(req)?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    r.json()
}

/// 把提取码拼到链接后面，交给 extract_links 识别
fn with_pwd(url: &str, pwd: &str) -> String {
    let pwd = pwd.trim();
    if pwd.is_empty() {
        url.trim().to_string()
    } else {
        format!("{} 提取码：{}", url.trim(), pwd)
    }
}

/// 元素的纯文本（空白折叠成一个空格）
fn text_of(el: &scraper::ElementRef) -> String {
    el.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 去掉 HTML 标签（只用于搜索高亮这类简单片段）
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::super::{Hit, Site};
    use crate::db::Resource;
    use std::sync::Mutex;

    /// 联网实测：搜索、断言有带链接的结果，并统计链接有效率
    fn run(site: &dyn Site, q: &str) {
        let t = std::time::Instant::now();
        let hits: Vec<Hit> = match site.search(q) {
            Ok(h) => h,
            Err(e) => panic!("[{}] 搜索「{q}」失败：{e}", site.id()),
        };
        let elapsed = t.elapsed();
        let with_links: Vec<&Hit> = hits.iter().filter(|h| !h.links.is_empty()).collect();
        let links: Vec<_> = with_links.iter().flat_map(|h| h.links.iter().map(move |l| (h.title.clone(), l.clone()))).collect();
        println!("[{}] 搜「{q}」用时 {:.1}s，结果 {} 条（带链接 {} 条），链接 {} 个", site.id(), elapsed.as_secs_f32(), hits.len(), with_links.len(), links.len());
        for h in with_links.iter().take(3) {
            println!("  - {} | {} | {} | {}", h.title, h.date, h.page, h.links[0].url);
        }
        assert!(!with_links.is_empty(), "[{}] 搜「{q}」没有带链接的结果", site.id());
        // 有效率：最多抽 40 个链接检测
        let sample: Vec<_> = links.into_iter().take(40).collect();
        let counts = Mutex::new((0, 0, 0));
        crate::net::map_concurrent(&sample, 4, |(title, l)| {
            let r = Resource {
                id: format!("t-{}", l.share_id),
                title: title.clone(),
                note: String::new(),
                url: l.url.clone(),
                password: l.password.clone(),
                provider: l.provider.clone(),
                share_id: l.share_id.clone(),
                source: format!("site:{}", site.id()),
                source_url: String::new(),
                discovered_at: String::new(),
                updated_at: String::new(),
                health_status: "UNKNOWN".into(),
                health_checked_at: None,
                size: String::new(),
                seeders: None,
                leechers: None,
            };
            let s = crate::checker::probe(&r);
            let mut c = counts.lock().unwrap();
            match s {
                "VALID" => c.0 += 1,
                "INVALID" => c.1 += 1,
                _ => c.2 += 1,
            }
        });
        let (v, i, u) = counts.into_inner().unwrap();
        println!("[{}] 有效率（抽检 {} 个）：VALID {v} / INVALID {i} / UNKNOWN {u}", site.id(), sample.len());
    }

    #[test]
    #[ignore]
    fn feikuai() {
        run(&super::feikuai::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn hunhepan() {
        run(&super::hunhepan::X, "短剧");
    }

    #[test]
    #[ignore]
    fn meitizy() {
        run(&super::meitizy::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn xiaokupan() {
        run(&super::xiaokupan::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn zxzj() {
        run(&super::zxzj::X, "黑袍纠察队");
    }

    #[test]
    #[ignore]
    fn duanjuw() {
        run(&super::duanjuw::X, "霸道总裁");
    }

    #[test]
    #[ignore]
    fn clmao() {
        run(&super::clmao::X, "流浪地球");
    }

    #[test]
    #[ignore]
    fn erxiaopan() {
        run(&super::erxiaopan::X, "凡人修仙传");
    }

    #[test]
    fn strip_tags_works() {
        assert_eq!(super::strip_tags("<em>凡人</em>修仙&amp;传"), "凡人修仙&传");
        assert_eq!(super::with_pwd("https://a/s/1", "ab12"), "https://a/s/1 提取码：ab12");
    }
}
