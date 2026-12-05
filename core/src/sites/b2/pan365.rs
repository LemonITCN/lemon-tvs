//! 网站：365 网盘聚合（https://pan.365wp.top）
//! 参考 PanSou 插件 pan365（MIT）。
//! 搜索方式：GET /api/interface/search?keyword=<词>&disk_type=quark|baidu&page=1&pageSize=20 拿到加密的地址，
//! 再逐条 POST /api/transfer-share/transfer-share {"encrypted_url": ...} 换出分享地址（换地址接口较慢，每种网盘 2 条、合计 4 条一轮并发，单次 8 秒超时）。
//! 换出的 share_url 是网站转存后的新分享、时效短，优先收 original_url（原始分享），没有时才用 share_url。

use super::super::{enc, Hit, Site};
use crate::links::{extract_links, ParsedLink};
use crate::net::{self, Request};
use serde_json::{json, Value};
use std::sync::Mutex;

pub struct Pan365;
pub static X: Pan365 = Pan365;

const BASE: &str = "https://pan.365wp.top";

fn api_get(path: &str) -> Result<Value, String> {
    let url = format!("{BASE}{path}");
    let r = net::send(
        Request::get(&url)
            .header("User-Agent", net::UA_BROWSER)
            .header("Accept", "application/json, */*")
            .header("Referer", "https://pan.365wp.top/")
            .timeout(10),
    )?;
    if !r.ok() {
        return Err(format!("HTTP {}", r.status));
    }
    r.json()
}

fn transfer(encrypted: &str) -> Option<ParsedLink> {
    let url = format!("{BASE}/api/transfer-share/transfer-share");
    let r = net::send(
        Request::post_json(&url, &json!({ "encrypted_url": encrypted }))
            .header("User-Agent", net::UA_BROWSER)
            .header("Accept", "application/json, */*")
            .header("Referer", "https://pan.365wp.top/")
            .header("Origin", BASE)
            .timeout(8),
    )
    .ok()?;
    if !r.ok() {
        return None;
    }
    let d = r.json().ok()?;
    if d["code"].as_i64() != Some(200) {
        return None;
    }
    let data = &d["data"];
    let pass = data["passcode"].as_str().unwrap_or("");
    let nearby = if pass.is_empty() { String::new() } else { format!(" 提取码：{pass}") };
    ["original_url", "share_url"]
        .iter()
        .filter_map(|k| data[*k].as_str())
        .find_map(|u| extract_links(&format!("{u}{nearby}"), &[]).into_iter().next())
}

impl Site for Pan365 {
    fn id(&self) -> &'static str {
        "pan365"
    }
    fn name(&self) -> &'static str {
        "365 网盘聚合"
    }
    fn home(&self) -> &'static str {
        "https://pan.365wp.top/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let kw = q.trim().to_lowercase();
        // 两条线路同时搜，各取 PER_LANE 条，交替排队；换地址只跑一轮并发，保证 15 秒内结束
        const DISKS: [&str; 2] = ["quark", "baidu"];
        const PER_LANE: usize = 2;
        let res: Mutex<Vec<Result<Vec<(String, String)>, String>>> = Mutex::new(vec![Ok(vec![]); DISKS.len()]);
        let idx: Vec<usize> = (0..DISKS.len()).collect();
        net::map_concurrent(&idx, 2, |&i| {
            let disk = DISKS[i];
            let path = format!("/api/interface/search?keyword={}&disk_type={disk}&page=1&pageSize=20", enc(q));
            let r = match api_get(&path) {
                Ok(d) if d["code"].as_i64() == Some(200) => {
                    let mut lane: Vec<(String, String)> = vec![];
                    for it in d["data"]["list"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                        let title = it["title"].as_str().unwrap_or("").trim();
                        let title = title.trim_start_matches("名称：").trim_start_matches("名称:").trim();
                        let enc_url = it["url"].as_str().unwrap_or("").trim();
                        if it["disk_type"].as_str() != Some(disk) || enc_url.is_empty() || enc_url.len() > 8192 {
                            continue;
                        }
                        if !kw.is_empty() && !title.to_lowercase().contains(&kw) {
                            continue;
                        }
                        if lane.iter().any(|(_, u)| u == enc_url) {
                            continue;
                        }
                        lane.push((title.to_string(), enc_url.to_string()));
                        if lane.len() >= PER_LANE {
                            break;
                        }
                    }
                    Ok(lane)
                }
                Ok(d) => Err(format!("{disk}：{}", d["message"].as_str().unwrap_or("接口出错"))),
                Err(e) => Err(format!("{disk}：{e}")),
            };
            if let Ok(mut v) = res.lock() {
                v[i] = r;
            }
        });
        let res = res.into_inner().unwrap_or_default();
        let errors: Vec<String> = res.iter().filter_map(|r| r.as_ref().err().cloned()).collect();
        let lanes: Vec<Vec<(String, String)>> = res.into_iter().filter_map(Result::ok).collect();
        if lanes.is_empty() {
            return Err(format!("365 网盘聚合搜索失败：{}", errors.join("；")));
        }
        let mut queue: Vec<(String, String)> = vec![];
        for i in 0..PER_LANE {
            for lane in &lanes {
                if let Some(x) = lane.get(i) {
                    queue.push(x.clone());
                }
            }
        }
        let got: Mutex<Vec<Option<ParsedLink>>> = Mutex::new(vec![None; queue.len()]);
        let idx: Vec<usize> = (0..queue.len()).collect();
        net::map_concurrent(&idx, 4, |&i| {
            let l = transfer(&queue[i].1);
            if let Ok(mut g) = got.lock() {
                g[i] = l;
            }
        });
        let got = got.into_inner().unwrap_or_default();
        let mut out: Vec<Hit> = vec![];
        for ((title, _), link) in queue.into_iter().zip(got) {
            let Some(link) = link else { continue };
            if out.iter().any(|h| h.links.iter().any(|x| x.provider == link.provider && x.share_id == link.share_id)) {
                continue;
            }
            let mut h = Hit::new(&title, &title, BASE, "", &[]);
            h.links = vec![link];
            out.push(h);
        }
        Ok(out)
    }
}
