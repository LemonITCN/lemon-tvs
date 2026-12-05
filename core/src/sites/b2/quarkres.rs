//! 网站：热门夸克资源 squark.cc.cd（数据来自 TG 频道 quark_res）
//! 参考 PanSou 插件 quarkres（MIT）。
//! 搜索方式：GET https://squark.cc.cd/api/search?kw=<词>，JSON 的 data[] 里有 title / content / datetime / links[]（只收夸克链接）。

use super::super::{enc, Hit, Site};
use crate::links::extract_links;
use crate::net::{self, Request};

pub struct Quarkres;
pub static X: Quarkres = Quarkres;

const BASE: &str = "https://squark.cc.cd";

impl Site for Quarkres {
    fn id(&self) -> &'static str {
        "quarkres"
    }
    fn name(&self) -> &'static str {
        "热门夸克资源"
    }
    fn home(&self) -> &'static str {
        "https://squark.cc.cd/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/api/search?kw={}", enc(q));
        let r = net::send(
            Request::get(&url)
                .header("User-Agent", net::UA_BROWSER)
                .header("Accept", "application/json, text/plain, */*")
                .header("Referer", "https://squark.cc.cd/")
                .timeout(10),
        )
        .map_err(|e| format!("热门夸克资源搜索失败：{e}"))?;
        if !r.ok() {
            return Err(format!("热门夸克资源搜索失败：HTTP {}", r.status));
        }
        let d = r.json().map_err(|e| format!("热门夸克资源返回的不是 JSON：{e}"))?;
        if d["code"].as_i64() != Some(200) {
            return Err(format!("热门夸克资源接口出错：{}", d["message"].as_str().unwrap_or("未知原因")));
        }
        let mut out = vec![];
        for it in d["data"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let title = it["title"].as_str().unwrap_or("");
            let content = it["content"].as_str().unwrap_or("");
            let mut links = vec![];
            for l in it["links"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                let u = l["url"].as_str().unwrap_or("");
                if !u.contains("pan.quark.cn") {
                    continue;
                }
                let pwd = l["password"].as_str().unwrap_or("");
                let nearby = if pwd.is_empty() { String::new() } else { format!(" 提取码：{pwd}") };
                links.extend(extract_links(&format!("{u}{nearby}"), &[]));
            }
            if links.is_empty() {
                continue;
            }
            let mut h = Hit::new(title, content, BASE, "", &[]);
            h.date = it["datetime"].as_str().unwrap_or("").to_string();
            h.links = links;
            out.push(h);
        }
        Ok(out)
    }
}
