//! 影搜（https://yingso.fun）
//! 参考 PanSou 插件 yingso（MIT）。
//! 搜索方式：网页前端调用 ysapi.yingso.fun 的 JSON 接口，请求体按站点前端的做法做 UTF-16 异或：
//! 1. GET /test1 取接口配置（data 用固定串异或，解出 url_version / user_id / 异或区间）；
//! 2. POST /<url_version>/search 得到条目（id、标题、网盘类型 root）；
//! 3. 每条再 POST /<url_version>/getKey… 取真实分享 ID（最多 12 条，并发 4）。

use super::super::{Hit, Site};
use super::{json_req, matches, share, squash};
use crate::links::ParsedLink;
use serde_json::{json, Value};
use std::sync::Mutex;

pub struct Yingso;
pub static X: Yingso = Yingso;

const WEB: &str = "https://yingso.fun";
const API: &str = "https://ysapi.yingso.fun";
/// 站点 2026-09 起：配置接口 /test1 + 密钥 672134612；旧版 /test + 12345678
const CONFIGS: &[(&str, &str)] = &[("/test1", "672134612"), ("/test", "12345678")];
const GET_KEYS: &[&str] = &["/getKey670I23762183", "/getKey"];

struct Config {
    version: String,
    user_id: String,
    start: usize,
    end: usize,
}

impl Site for Yingso {
    fn id(&self) -> &'static str {
        "yingso"
    }
    fn name(&self) -> &'static str {
        "影搜"
    }
    fn home(&self) -> &'static str {
        WEB
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let cfg = config()?;
        let payload = json!({"pageSize": 30, "pageNum": 1, "title": q, "root": 0, "cat": "all", "userId": cfg.user_id});
        let v = call(&format!("{API}/{}/search", cfg.version), &payload, &cfg).map_err(|e| format!("影搜搜索失败：{e}"))?;
        if v["code"].as_i64() != Some(200) {
            return Err(format!("影搜搜索接口异常：{}", v["msg"].as_str().unwrap_or("未知原因")));
        }
        let items: Vec<(i64, String, i64)> = v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|it| Some((it["id"].as_i64()?, squash(it["title"].as_str().unwrap_or("")), it["root"].as_i64().unwrap_or(0))))
            .filter(|(_, t, r)| !t.is_empty() && (1..=5).contains(r) && matches(t, &q))
            .take(12)
            .collect();
        let out: Mutex<Vec<Option<ParsedLink>>> = Mutex::new(vec![None; items.len()]);
        let idx: Vec<usize> = (0..items.len()).collect();
        crate::net::map_concurrent(&idx, 4, |&i| {
            let l = resolve(&cfg, items[i].0, items[i].2);
            if let Ok(mut o) = out.lock() {
                o[i] = l;
            }
        });
        let links = out.into_inner().unwrap_or_default();
        let mut hits = vec![];
        for ((_, title, _), link) in items.iter().zip(links) {
            let Some(link) = link else { continue };
            if hits.iter().any(|h: &Hit| h.links.iter().any(|l| l.url == link.url)) {
                continue;
            }
            let mut h = Hit::new(title, title, &format!("{WEB}/"), "", &[]);
            h.links = vec![link];
            hits.push(h);
        }
        Ok(hits)
    }
}

fn headers() -> [(&'static str, String); 2] {
    [("Origin", WEB.to_string()), ("Referer", format!("{WEB}/"))]
}

fn config() -> Result<Config, String> {
    let mut last = String::from("未知原因");
    for (path, key) in CONFIGS {
        let v = match json_req(&format!("{API}{path}"), None, &headers()) {
            Ok(v) => v,
            Err(e) => {
                last = e;
                continue;
            }
        };
        let Some(data) = v["data"].as_str().filter(|_| v["code"].as_i64() == Some(200)) else {
            last = format!("配置接口返回 {}", v["msg"].as_str().unwrap_or("异常"));
            continue;
        };
        let Ok(c) = serde_json::from_str::<Value>(&xor16(data, key)) else {
            last = "配置解密失败".into();
            continue;
        };
        let cfg = Config {
            version: c["url_version"].as_str().unwrap_or("").to_string(),
            user_id: c["user_id"].as_str().unwrap_or("").to_string(),
            start: c["start"].as_u64().unwrap_or(0) as usize,
            end: c["end"].as_u64().unwrap_or(0) as usize,
        };
        if cfg.version.is_empty() || cfg.user_id.is_empty() || cfg.end <= cfg.start || cfg.end > 24 {
            last = "配置缺少必要字段".into();
            continue;
        }
        return Ok(cfg);
    }
    Err(format!("影搜取接口配置失败：{last}"))
}

/// 加密请求体并 POST
fn call(url: &str, payload: &Value, cfg: &Config) -> Result<Value, String> {
    let no = token(24)?;
    let key = no.get(cfg.start..cfg.end).ok_or("加密区间无效")?;
    let body = json!({"no": no, "info": xor16(&payload.to_string(), key)});
    json_req(url, Some(&body), &headers())
}

fn resolve(cfg: &Config, id: i64, root: i64) -> Option<ParsedLink> {
    let payload = json!({"id": id, "userId": cfg.user_id});
    for p in GET_KEYS {
        let Ok(v) = call(&format!("{API}/{}{p}", cfg.version), &payload, cfg) else { continue };
        let Some(key) = v["data"].as_str().map(str::trim).filter(|s| !s.is_empty() && v["code"].as_i64() == Some(200)) else {
            continue;
        };
        let prefix = match root {
            1 => "https://www.alipan.com/s/",
            2 => "https://pan.quark.cn/s/",
            3 => "https://pan.xunlei.com/s/",
            4 => "https://pan.baidu.com/s/",
            5 => "https://drive.uc.cn/s/",
            _ => return None,
        };
        let url = if key.starts_with("http://") || key.starts_with("https://") {
            key.to_string()
        } else {
            format!("{prefix}{}", key.trim_start_matches('/'))
        };
        return share(&url, "");
    }
    None
}

fn token(n: usize) -> Result<String, String> {
    const ABC: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).map_err(|_| "生成随机数失败".to_string())?;
    Ok(buf.iter().map(|b| ABC[*b as usize % ABC.len()] as char).collect())
}

/// 按 UTF-16 码元逐个异或（与站点前端 charCodeAt ^ key.charCodeAt 一致）
fn xor16(input: &str, key: &str) -> String {
    let k: Vec<u16> = key.encode_utf16().collect();
    if k.is_empty() {
        return String::new();
    }
    let units: Vec<u16> = input.encode_utf16().enumerate().map(|(i, u)| u ^ k[i % k.len()]).collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    #[test]
    fn xor_roundtrip() {
        let s = r#"{"title":"凡人修仙传"}"#;
        assert_eq!(super::xor16(&super::xor16(s, "abc123"), "abc123"), s);
    }
}
