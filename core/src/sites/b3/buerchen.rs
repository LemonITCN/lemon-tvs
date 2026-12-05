//! 不二资源搜索站（https://buerchen.top）
//! 参考 PanSou 插件 buerchen（MIT）。
//! 搜索方式：只走「每日更新」：GET /api2/content?keyword= 取条目（夸克 / 百度 / 迅雷字段是加密串），
//! 再 POST /api2/decrypt 解出原始分享地址（最多 12 个，并发 4）。
//! 站点的联网搜索 SSE（/api/other/web_search）实测报错，且其结果要经 /api/other/save_url 让站点转存出新分享，
//! 会在对方账号里产生转存，这里不做。

use super::super::{enc, Hit, Site};
use super::{json_req, matches, share, squash};
use crate::links::ParsedLink;
use serde_json::json;
use std::sync::Mutex;

pub struct Buerchen;
pub static X: Buerchen = Buerchen;

const BASE: &str = "https://buerchen.top";

impl Site for Buerchen {
    fn id(&self) -> &'static str {
        "buerchen"
    }
    fn name(&self) -> &'static str {
        "不二资源搜索站"
    }
    fn home(&self) -> &'static str {
        BASE
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let h = [("Referer", format!("{BASE}/"))];
        let v = json_req(&format!("{BASE}/api2/content?keyword={}", enc(&q)), None, &h).map_err(|e| format!("不二资源请求失败：{e}"))?;
        if v["success"].as_bool() != Some(true) {
            return Err(format!("不二资源接口返回错误（code {}）", v["code"]));
        }
        // (标题, 分类, 加密串)
        let mut jobs: Vec<(String, String, String)> = vec![];
        'rows: for row in v["data"]["data"].as_array().into_iter().flatten() {
            let title = clean_title(row["title"].as_str().unwrap_or(""));
            if title.is_empty() || !matches(&title, &q) {
                continue;
            }
            for k in ["quarkLink", "baiduLink", "xunleiLink"] {
                let raw = row[k].as_str().unwrap_or("").trim();
                if raw.is_empty() || raw.len() > 8192 || jobs.iter().any(|j| j.2 == raw) {
                    continue;
                }
                jobs.push((title.clone(), row["type"].as_str().unwrap_or("").to_string(), raw.to_string()));
                if jobs.len() >= 12 {
                    break 'rows;
                }
            }
        }
        let out: Mutex<Vec<Option<ParsedLink>>> = Mutex::new(vec![None; jobs.len()]);
        let idx: Vec<usize> = (0..jobs.len()).collect();
        crate::net::map_concurrent(&idx, 4, |&i| {
            let hd = [("Referer", format!("{BASE}/")), ("Origin", BASE.to_string())];
            let Ok(d) = json_req(&format!("{BASE}/api2/decrypt"), Some(&json!({"encryptUrl": jobs[i].2})), &hd) else { return };
            if d["success"].as_bool() != Some(true) {
                return;
            }
            let l = share(d["data"]["url"].as_str().unwrap_or(""), "");
            if let Ok(mut o) = out.lock() {
                o[i] = l;
            }
        });
        let links = out.into_inner().unwrap_or_default();
        let mut hits: Vec<Hit> = vec![];
        for ((title, kind, _), link) in jobs.iter().zip(links) {
            let Some(link) = link else { continue };
            if hits.iter().any(|h| h.links.iter().any(|l| l.provider == link.provider && l.share_id == link.share_id)) {
                continue;
            }
            // 同一标题的多个网盘合到一条
            if let Some(h) = hits.iter_mut().find(|h| h.title == *title) {
                h.links.push(link);
                continue;
            }
            let note = if kind.is_empty() { "每日更新".to_string() } else { format!("每日更新 · {kind}") };
            let mut h = Hit::new(title, &note, &format!("{BASE}/"), "", &[]);
            h.links = vec![link];
            hits.push(h);
        }
        if hits.is_empty() && !jobs.is_empty() {
            return Err("不二资源解密分享地址全部失败".into());
        }
        Ok(hits)
    }
}

/// 去掉标题开头的装饰符号（🔥 等）
fn clean_title(s: &str) -> String {
    squash(s.trim_start_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '【' | '《' | '[' | '(' | '（')))
}
