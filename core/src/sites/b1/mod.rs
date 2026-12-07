//! 网站来源第 1 组。每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。

use super::Site;
use scraper::{ElementRef, Selector};
use std::sync::Mutex;

mod clxiong;
mod dyyj;
mod dyyjpro;
mod jutoushe;
mod quarktv;
mod susu;
mod xiaozhang;
mod yunso;

pub static SITES: &[&dyn Site] = &[
    &dyyjpro::X,
    &jutoushe::X,
    &quarktv::X,
    &xiaozhang::X,
    &yunso::X,
    &clxiong::X,
    &dyyj::X,
    &susu::X,
];

// ---- 本组公用的小工具 ----

/// 解析常量选择器（选择器写在代码里，写错属于编程错误）
fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap_or_else(|_| panic!("选择器写错了：{s}"))
}

/// 元素的文字，空白折叠成单个空格
fn text_of(el: ElementRef) -> String {
    el.text().collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 元素里的文字（按块换行）与全部超链接，供 [`super::Hit::new`] 取链接
fn text_and_hrefs(el: ElementRef) -> (String, Vec<String>) {
    let a = sel("a[href]");
    let hrefs = el.select(&a).filter_map(|x| x.value().attr("href")).map(|h| h.trim().to_string()).collect();
    let text = el.text().map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
    (text, hrefs)
}

/// 并发（limit 个，最多 4）执行一组任务，返回与输入同序的结果
fn par_map<T: Sync, R: Send, F: Fn(&T) -> R + Sync>(items: &[T], limit: usize, f: F) -> Vec<Option<R>> {
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    let idx: Vec<usize> = (0..items.len()).collect();
    crate::net::map_concurrent(&idx, limit.clamp(1, 4), |&i| {
        let r = f(&items[i]);
        if let Ok(mut g) = out.lock() {
            g[i] = Some(r);
        }
    });
    out.into_inner().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::Hit;
    use crate::db::Resource;

    /// 联网实测：搜索、打印、对链接做有效性检测并统计
    /// 环境变量 SITE_Q 可临时换测试词
    fn live(id: &str, q: &str) {
        let q_env = std::env::var("SITE_Q").ok().filter(|x| !x.trim().is_empty());
        let q = q_env.as_deref().unwrap_or(q);
        let site = super::super::find(id).expect("网站没注册");
        let t = std::time::Instant::now();
        let hits: Vec<Hit> = site.search(q).unwrap_or_else(|e| panic!("{id} 搜索失败：{e}"));
        let secs = t.elapsed().as_secs_f32();
        let with_links: Vec<&Hit> = hits.iter().filter(|h| !h.links.is_empty()).collect();
        let mut links = vec![];
        for h in &with_links {
            println!("[{id}] {} | {} | {} 条链接 | {}", h.title, h.date, h.links.len(), h.page);
            for l in &h.links {
                println!("    {} {} {}", l.provider, l.url, l.password);
                links.push((h.title.clone(), l.clone()));
            }
        }
        links.truncate(40);
        let status = super::par_map(&links, 4, |(title, l)| {
            let r = Resource {
                id: "t".into(),
                title: title.clone(),
                note: String::new(),
                url: l.url.clone(),
                password: l.password.clone(),
                provider: l.provider.clone(),
                share_id: l.share_id.clone(),
                source: format!("site:{id}"),
                source_url: String::new(),
                discovered_at: String::new(),
                updated_at: String::new(),
                health_status: "UNKNOWN".into(),
                health_checked_at: None,
                size: String::new(),
                seeders: None,
                leechers: None,
            };
            crate::checker::probe(&r)
        });
        let count = |s: &str| status.iter().filter(|x| x.as_deref() == Some(s)).count();
        println!(
            "[{id}] 测试词「{q}」 结果 {} 条（带链接 {}），检测 {} 条链接：VALID {} / INVALID {} / UNKNOWN {}，用时 {secs:.1}s",
            hits.len(),
            with_links.len(),
            links.len(),
            count("VALID"),
            count("INVALID"),
            count("UNKNOWN")
        );
        assert!(!with_links.is_empty(), "{id} 没拿到带链接的结果");
    }

    #[test]
    #[ignore]
    fn dyyjpro() {
        live("dyyjpro", "庆余年");
    }
    #[test]
    #[ignore]
    fn jutoushe() {
        live("jutoushe", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn quarktv() {
        live("quarktv", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn xiaozhang() {
        live("xiaozhang", "短剧");
    }
    #[test]
    #[ignore]
    fn yunso() {
        live("yunso", "凡人修仙传");
    }
    #[test]
    #[ignore]
    fn clxiong() {
        live("clxiong", "流浪地球");
    }
    #[test]
    #[ignore]
    fn dyyj() {
        live("dyyj", "庆余年");
    }
    #[test]
    #[ignore]
    fn susu() {
        live("susu", "斯嘉丽");
    }
}
