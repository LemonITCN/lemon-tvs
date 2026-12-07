//! 网站来源第 3 组。每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。

use super::Site;
use crate::links::{parse_share_link, ParsedLink};
use crate::net::{self, Request};

mod aipan;
mod buerchen;
mod haitunsou;
mod melost;
mod shandian;
mod xb6v;
mod yingso;

pub static SITES: &[&dyn Site] =
    &[&haitunsou::X, &melost::X, &xb6v::X, &yingso::X, &shandian::X, &aipan::X, &buerchen::X];

// ---- 本组公用小工具 ----

/// 一条分享地址 + 网站单独给出的提取码 → 规范化链接
pub(super) fn share(url: &str, code: &str) -> Option<ParsedLink> {
    let code = code.trim();
    let nearby = if code.is_empty() { String::new() } else { format!(" 提取码:{code}") };
    parse_share_link(url.trim(), &nearby)
}

/// 合并空白
pub(super) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 去掉 HTML 标签（接口返回的高亮 <em> 等）
pub(super) fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    squash(&out.replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\""))
}

/// 标题里每个关键词（空格分隔）都出现才算相关
pub(super) fn matches(title: &str, q: &str) -> bool {
    let t = title.to_lowercase();
    q.to_lowercase().split_whitespace().all(|w| t.contains(w))
}

/// 带自定义请求头发 JSON 请求（POST 时 body 为 Some）
pub(super) fn json_req(url: &str, body: Option<&serde_json::Value>, headers: &[(&str, String)]) -> Result<serde_json::Value, String> {
    let mut req = match body {
        Some(b) => Request::post_json(url, b),
        None => Request::get(url),
    };
    req = req.header("User-Agent", net::UA_BROWSER).header("Accept", "application/json, text/plain, */*").timeout(10);
    for (k, v) in headers {
        req = req.header(k, v.clone());
    }
    let r = net::send(req)?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    r.json()
}

#[cfg(test)]
mod tests {
    use super::super::Site;
    use crate::db::Resource;

    /// 联网实测：搜索 → 至少 1 条带链接 → 逐条探测有效率并打印
    fn live(site: &dyn Site, q: &str) {
        let t = std::time::Instant::now();
        let hits = match site.search(q) {
            Ok(h) => h,
            Err(e) => panic!("{} 搜索失败：{e}", site.id()),
        };
        let with_links: Vec<_> = hits.iter().filter(|h| !h.links.is_empty()).collect();
        let links: Vec<_> = with_links.iter().flat_map(|h| h.links.iter().map(move |l| (h.title.clone(), l.clone()))).collect();
        println!("[{}] 词「{q}」结果 {} 条（带链接 {}），链接 {} 条，用时 {:?}", site.id(), hits.len(), with_links.len(), links.len(), t.elapsed());
        for h in with_links.iter().take(3) {
            println!("  - {} | {} | {}", h.title, h.date, h.links.first().map(|l| l.url.as_str()).unwrap_or(""));
        }
        assert!(!with_links.is_empty(), "{} 没有拿到带链接的结果", site.id());
        let (mut v, mut inv, mut unk) = (0, 0, 0);
        let sample: Vec<_> = links.iter().take(30).collect();
        let out = std::sync::Mutex::new(vec![]);
        crate::net::map_concurrent(&sample, 4, |(title, l)| {
            let r = Resource {
                id: "t".into(),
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
            out.lock().unwrap().push(s);
        });
        for s in out.into_inner().unwrap() {
            match s {
                "VALID" => v += 1,
                "INVALID" => inv += 1,
                _ => unk += 1,
            }
        }
        println!("[{}] 有效率（抽查前 {} 条）：VALID {v} / INVALID {inv} / UNKNOWN {unk}", site.id(), sample.len());
    }

    #[test]
    #[ignore]
    fn haitunsou() {
        live(&super::haitunsou::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn melost() {
        live(&super::melost::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn xb6v() {
        live(&super::xb6v::X, "流浪地球");
    }

    #[test]
    #[ignore]
    fn yingso() {
        live(&super::yingso::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn shandian() {
        live(&super::shandian::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn aipan() {
        live(&super::aipan::X, "凡人修仙传");
    }

    #[test]
    #[ignore]
    fn buerchen() {
        live(&super::buerchen::X, "凡人修仙传");
    }

    #[test]
    fn helpers() {
        assert_eq!(super::strip_tags("<em>凡人</em> 修仙&amp;传"), "凡人 修仙&传");
        assert!(super::matches("凡人修仙传 年番", "凡人 年番"));
        let l = super::share("https://pan.baidu.com/s/1abcDEF", "x1y2").unwrap();
        assert_eq!(l.password, "x1y2");
    }
}
