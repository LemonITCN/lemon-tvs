//! 爱看影视（ikantvs.com）开放搜索接口 api.naspt.vip/api/open/pansou/search（用户同意接入）。
//! 参考 fish2018/pansou 的 ikantv 插件（MIT）。返回 JSON：data[] 每项 title / content / datetime / links[{type,url,password}]。

use super::{enc, Hit, Site};
use crate::links::parse_share_link;
use crate::net::{self, Request};

pub struct IkanTv;
pub static X: IkanTv = IkanTv;

impl Site for IkanTv {
    fn id(&self) -> &'static str {
        "ikantv"
    }
    fn name(&self) -> &'static str {
        "爱看影视"
    }
    fn home(&self) -> &'static str {
        "https://ikantvs.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("https://api.naspt.vip/api/open/pansou/search?kw={}&limit=50", enc(q));
        let mut last = String::new();
        for i in 0..2 {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            let r = match net::send(
                Request::get(&url).header("User-Agent", net::UA_BROWSER).header("Referer", "https://api.naspt.vip/").header("Accept", "application/json").timeout(20),
            ) {
                Ok(r) => r,
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            if !r.ok() {
                last = format!("HTTP {}", r.status);
                continue;
            }
            let d = r.json()?;
            if d["code"].as_i64() != Some(0) {
                return Err(format!("接口返回错误：{}", d["message"].as_str().unwrap_or("")));
            }
            let mut out = vec![];
            for item in d["data"].as_array().into_iter().flatten() {
                let mut links = vec![];
                for l in item["links"].as_array().into_iter().flatten() {
                    let raw = l["url"].as_str().unwrap_or("").trim();
                    let pwd = l["password"].as_str().unwrap_or("").trim();
                    let nearby = if pwd.is_empty() { String::new() } else { format!(" 提取码 {pwd}") };
                    if let Some(mut p) = parse_share_link(raw, &nearby) {
                        if p.password.is_empty() {
                            p.password = pwd.to_string();
                        }
                        links.push(p);
                    }
                }
                if links.is_empty() {
                    continue;
                }
                out.push(Hit {
                    title: item["title"].as_str().unwrap_or("").chars().take(200).collect(),
                    note: item["content"].as_str().unwrap_or("").chars().take(2000).collect(),
                    page: "https://ikantvs.com/".into(),
                    date: item["datetime"].as_str().unwrap_or("").to_string(),
                    links,
                    size: String::new(),
                });
            }
            return Ok(out);
        }
        Err(if last.is_empty() { "请求失败".into() } else { last })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore]
    fn live() {
        let hits = X.search("凡人修仙传").unwrap();
        println!("ikantv {} 条", hits.len());
        assert!(!hits.is_empty());
    }
}
