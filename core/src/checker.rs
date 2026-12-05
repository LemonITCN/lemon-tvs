//! 链接有效性检测。
//! - 夸克 / UC：分享令牌接口，41xxx（分享地址已失效、好友已取消了分享…）为失效
//! - 百度：分享页，404 或页面数据 share_page_type=error / errno≠0 为失效
//! - 阿里云盘：匿名分享接口，ShareLink.*（已取消、被禁止、不存在、已过期）为失效
//! - 迅雷：分享接口（匿名常被拒，拿不到结果时为未知）
//! - 其他网页链接：404 / 410 为失效
//! 网络失败、验证码、限流都不算失效，保持「未知」。
//!
//! 搜索时用 [`validate`] 批量检测并去掉失效的；结果写回本地索引，有效的 6 小时内、未知的 1 小时内不重复检测，失效的不再检测。

use crate::db::Resource;
use crate::net::{self, Request};
use serde_json::json;
use std::sync::{Condvar, LazyLock, Mutex};

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// 只检测，不写库
pub fn probe(r: &Resource) -> &'static str {
    match r.provider.as_str() {
        "quark" | "uc" => {
            let url = if r.provider == "quark" {
                "https://drive-pc.quark.cn/1/clouddrive/share/sharepage/token?pr=ucpro&fr=pc"
            } else {
                "https://pc-api.uc.cn/1/clouddrive/share/sharepage/token?entry=ft&fr=pc&pr=UCBrowser"
            };
            let referer = if r.provider == "quark" { "https://pan.quark.cn/" } else { "https://drive.uc.cn/" };
            let Ok(resp) = net::send(
                Request::post_json(url, &json!({"pwd_id": r.share_id, "passcode": r.password}))
                    .header("Referer", referer)
                    .header("User-Agent", net::UA_BROWSER)
                    .timeout(8),
            ) else {
                return "UNKNOWN";
            };
            let Ok(d) = resp.json() else { return "UNKNOWN" };
            let code = d["code"].as_i64().unwrap_or(-1);
            if code == 0 && d["data"]["stoken"].as_str().is_some_and(|s| !s.is_empty()) {
                "VALID"
            } else if (41000..42000).contains(&code) {
                "INVALID"
            } else {
                "UNKNOWN"
            }
        }
        "baidu" => {
            let url = format!("https://pan.baidu.com/s/{}", r.share_id);
            let Ok(resp) = net::send(Request::get(&url).header("User-Agent", net::UA_BROWSER).timeout(8)) else {
                return "UNKNOWN";
            };
            if resp.status == 404 {
                return "INVALID";
            }
            if !resp.ok() {
                return "UNKNOWN";
            }
            let html = resp.text();
            if html.contains("\"share_page_type\":\"error\"") {
                return "INVALID";
            }
            match first_errno(&html) {
                Some(0) => "VALID",
                Some(_) => "INVALID",
                None => "UNKNOWN",
            }
        }
        "aliyun" => {
            let url = format!("https://api.aliyundrive.com/adrive/v3/share_link/get_share_by_anonymous?share_id={}", enc(&r.share_id));
            let Ok(resp) = net::send(Request::post_json(&url, &json!({"share_id": r.share_id})).timeout(8)) else {
                return "UNKNOWN";
            };
            let Ok(d) = resp.json() else { return "UNKNOWN" };
            if d["code"].as_str().is_some_and(|c| c.starts_with("ShareLink.")) {
                "INVALID"
            } else if !d["file_count"].is_null() || d["share_name"].as_str().is_some() {
                "VALID"
            } else {
                "UNKNOWN"
            }
        }
        "xunlei" => {
            let url = format!("https://api-pan.xunlei.com/drive/v1/share?share_id={}&pass_code={}", enc(&r.share_id), enc(&r.password));
            let Ok(resp) = net::send(Request::get(&url).timeout(8)) else { return "UNKNOWN" };
            let Ok(d) = resp.json() else { return "UNKNOWN" };
            let st = d["share_status"].as_str().unwrap_or("");
            let has_files = d["file_infos"].as_array().is_some_and(|a| !a.is_empty()) || d["files"].as_array().is_some_and(|a| !a.is_empty());
            if st == "OK" && has_files {
                "VALID"
            } else if matches!(st, "NOT_FOUND" | "EXPIRED" | "DELETED") {
                "INVALID"
            } else {
                "UNKNOWN"
            }
        }
        _ if r.url.starts_with("https:") => match net::send(Request::get(&r.url).header("User-Agent", net::UA_BROWSER).timeout(8)) {
            Ok(resp) if resp.status == 404 || resp.status == 410 => "INVALID",
            _ => "UNKNOWN",
        },
        _ => "UNKNOWN",
    }
}

/// 页面内嵌数据里第一个 "errno":N
fn first_errno(html: &str) -> Option<i64> {
    let i = html.find("\"errno\":")?;
    let rest = &html[i + 8..];
    let end = rest.find(|c: char| c != '-' && !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub fn check(core: &crate::Core, id: &str) -> Result<String, String> {
    let r = core.db.resource(id).ok_or("资源不存在")?;
    let status = probe(&r);
    core.db.set_health(id, status);
    Ok(status.to_string())
}

/// 需不需要（重新）检测
fn stale(r: &Resource) -> bool {
    let Some(at) = r.health_checked_at.as_deref() else { return true };
    let Ok(t) = time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339) else { return true };
    let age = time::OffsetDateTime::now_utc() - t;
    match r.health_status.as_str() {
        "INVALID" => false,
        "VALID" => age > time::Duration::hours(6),
        _ => age > time::Duration::hours(1),
    }
}

/// 全局并发上限，避免一次搜索对网盘发太多请求
struct Gate {
    n: Mutex<usize>,
    cv: Condvar,
}
static GATE: LazyLock<Gate> = LazyLock::new(|| Gate { n: Mutex::new(0), cv: Condvar::new() });
const MAX_CHECKS: usize = 12;

fn gated<T>(f: impl FnOnce() -> T) -> T {
    {
        let mut n = GATE.n.lock().unwrap();
        while *n >= MAX_CHECKS {
            n = GATE.cv.wait(n).unwrap();
        }
        *n += 1;
    }
    let out = f();
    *GATE.n.lock().unwrap() -= 1;
    GATE.cv.notify_one();
    out
}

/// 批量检测（只测过期的），写回索引，返回去掉失效后的列表（保持原顺序）
pub fn validate(core: &crate::Core, items: Vec<Resource>) -> Vec<Resource> {
    let results: Mutex<Vec<Option<String>>> = Mutex::new(vec![None; items.len()]);
    let idx: Vec<usize> = (0..items.len()).filter(|&i| stale(&items[i])).collect();
    net::map_concurrent(&idx, 8, |&i| {
        let st = gated(|| probe(&items[i]));
        core.db.set_health(&items[i].id, st);
        results.lock().unwrap()[i] = Some(st.to_string());
    });
    let results = results.into_inner().unwrap();
    let now = crate::util::now_iso();
    items
        .into_iter()
        .zip(results)
        .filter_map(|(mut r, st)| {
            if let Some(st) = st {
                r.health_status = st;
                r.health_checked_at = Some(now.clone());
            }
            (r.health_status != "INVALID").then_some(r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn errno_parse() {
        assert_eq!(super::first_errno(r#"x "errno":-7,"a":1"#), Some(-7));
        assert_eq!(super::first_errno(r#"{"errno":0}"#), Some(0));
        assert_eq!(super::first_errno("none"), None);
    }
}
