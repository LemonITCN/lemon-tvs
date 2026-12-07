//! 公开的 PanSou 实例（so.252035.xyz，fish2018/pansou 的部署，匿名 /api/search 可用）：
//! 一次请求带回它启用的频道与插件的合并结果，覆盖一些我们没移植的网站。
//! 返回 data.merged_by_type.<网盘>[{url,password,note,datetime,source}]。

use super::{enc, Hit, Site};
use crate::links::parse_share_link;
use crate::net::{self, Request};

pub struct PanSou;
pub static X: PanSou = PanSou;

impl Site for PanSou {
    fn id(&self) -> &'static str {
        "pansou"
    }
    fn name(&self) -> &'static str {
        "PanSou 公共实例"
    }
    fn home(&self) -> &'static str {
        "https://so.252035.xyz/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("https://so.252035.xyz/api/search?kw={}&res=merge&src=all", enc(q));
        let r = net::send(Request::get(&url).header("User-Agent", net::UA_BROWSER).header("Accept", "application/json").timeout(20))?;
        if !r.ok() {
            return Err(format!("HTTP {}", r.status));
        }
        let d = r.json()?;
        let mut out = vec![];
        if let Some(m) = d["data"]["merged_by_type"].as_object() {
            for list in m.values() {
                for it in list.as_array().into_iter().flatten() {
                    let raw = it["url"].as_str().unwrap_or("").trim();
                    let pwd = it["password"].as_str().unwrap_or("").trim();
                    let nearby = if pwd.is_empty() { String::new() } else { format!(" 提取码 {pwd}") };
                    let Some(mut link) = parse_share_link(raw, &nearby) else { continue };
                    if link.password.is_empty() {
                        link.password = pwd.to_string();
                    }
                    let note = it["note"].as_str().unwrap_or("").trim();
                    out.push(Hit {
                        title: crate::links::clean_title(note),
                        note: note.chars().take(2000).collect(),
                        page: "https://so.252035.xyz/".into(),
                        date: it["datetime"].as_str().unwrap_or("").to_string(),
                        links: vec![link],
                        size: String::new(),
                    });
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn live() {
        let hits = X.search("庆余年").unwrap();
        println!("pansou {} 条", hits.len());
    }
}
