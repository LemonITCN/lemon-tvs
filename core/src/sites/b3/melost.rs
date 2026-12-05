//! 影盘社（https://www.melost.cn）
//! 参考 PanSou 插件 melost（MIT）。
//! 搜索方式：POST JSON 到 /v1/search/disk（与网页搜索同一接口），返回列表直接带网盘地址、提取码、文件名。

use super::super::{Hit, Site};
use super::{json_req, share, squash, strip_tags};
use serde_json::json;

pub struct Melost;
pub static X: Melost = Melost;

const BASE: &str = "https://www.melost.cn";
const API: &str = "https://www.melost.cn/v1/search/disk";

impl Site for Melost {
    fn id(&self) -> &'static str {
        "melost"
    }
    fn name(&self) -> &'static str {
        "影盘社"
    }
    fn home(&self) -> &'static str {
        BASE
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let body = json!({
            "page": 1, "q": q, "user": "", "exact": false, "user_distinct": false, "format": [],
            "share_time": "", "share_year": "", "size": 30, "order": "", "type": "", "search_ticket": "",
            "exclude_user": [],
            "adv_params": {"wechat_pwd": "", "search_code": "", "platform": "pc", "fp_data": "", "automated": "0"}
        });
        let headers = [("Origin", BASE.to_string()), ("Referer", format!("{BASE}/search"))];
        let v = json_req(API, Some(&body), &headers).map_err(|e| format!("影盘社请求失败：{e}"))?;
        if v["code"].as_i64() != Some(200) {
            return Err(format!("影盘社接口返回错误：{}", v["msg"].as_str().unwrap_or("未知原因")));
        }
        let page = format!("{BASE}/search?q={}", super::super::enc(&q));
        let mut out = vec![];
        for it in v["data"]["list"].as_array().into_iter().flatten() {
            let Some(link) = share(it["link"].as_str().unwrap_or(""), it["disk_pass"].as_str().unwrap_or("")) else {
                continue;
            };
            let title = strip_tags(it["disk_name"].as_str().unwrap_or(""));
            if title.is_empty() {
                continue;
            }
            let mut note = vec![];
            let files = strip_tags(it["files"].as_str().unwrap_or(""));
            if !files.is_empty() {
                note.push(files);
            }
            if let Some(u) = it["share_user"].as_str().filter(|s| !s.is_empty()) {
                note.push(format!("分享者：{u}"));
            }
            let mut h = Hit::new(&title, &note.join("\n"), &page, "", &[]);
            h.date = it["shared_time"].as_str().unwrap_or("").to_string();
            h.links = vec![link];
            out.push(h);
        }
        Ok(out)
    }
}
