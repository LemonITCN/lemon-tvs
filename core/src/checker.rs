//! 链接有效性检测：夸克、迅雷走分享接口精确判断，其余网页链接按 404/410 判断。
//! 网络失败、验证码、限流都不算失效，保持「未知」。

use crate::net::{self, Request};
use serde_json::json;

pub fn check(core: &crate::Core, id: &str) -> Result<String, String> {
    let r = core.db.resource(id).ok_or("资源不存在")?;
    let mut status = "UNKNOWN";
    match r.provider.as_str() {
        "quark" => {
            let body = json!({"pwd_id": r.share_id, "passcode": r.password});
            if let Ok(resp) = net::send(
                Request::post_json("https://drive-pc.quark.cn/1/clouddrive/share/sharepage/token?pr=ucpro&fr=pc", &body)
                    .header("Referer", "https://pan.quark.cn/")
                    .header("User-Agent", net::UA_BROWSER)
                    .timeout(8),
            ) {
                if let Ok(d) = resp.json() {
                    let code = d["code"].as_i64().unwrap_or(-1);
                    if code == 0 && d["data"]["stoken"].as_str().is_some_and(|s| !s.is_empty()) {
                        status = "VALID";
                    } else if code == 41019 {
                        status = "INVALID";
                    }
                }
            }
        }
        "xunlei" => {
            let url = format!(
                "https://api-pan.xunlei.com/drive/v1/share?share_id={}&pass_code={}",
                enc(&r.share_id),
                enc(&r.password)
            );
            if let Ok(resp) = net::send(Request::get(&url).timeout(8)) {
                if let Ok(d) = resp.json() {
                    let st = d["share_status"].as_str().unwrap_or("");
                    let has_files = d["file_infos"].as_array().is_some_and(|a| !a.is_empty())
                        || d["files"].as_array().is_some_and(|a| !a.is_empty());
                    if st == "OK" && has_files {
                        status = "VALID";
                    } else if matches!(st, "NOT_FOUND" | "EXPIRED" | "DELETED") {
                        status = "INVALID";
                    }
                }
            }
        }
        _ if r.url.starts_with("https:") => {
            if let Ok(resp) = net::send(Request::get(&r.url).header("User-Agent", net::UA_BROWSER).timeout(8)) {
                if resp.status == 404 || resp.status == 410 {
                    status = "INVALID";
                }
            }
        }
        _ => {}
    }
    core.db.set_health(id, status);
    Ok(status.to_string())
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}
