//! 网站：混合盘系的夸克盘搜 https://qkpanso.com/
//! 参考 PanSou 插件 hunhepan（MIT）。
//! 搜索方式：POST JSON 到 `/v1/search/disk`（page/q/size…），返回 data.list，
//! 每条直接带分享地址（link）与提取码（disk_pass），并发取前 3 页。
//! 原插件的另外三个接口现已不可用：hunhepan.com 开放接口要购买密钥、kuake8.com 返回 404、misoso.cc 连不上。
//! 注意：该站对热门影视片名返回 419「不提供该搜索词的结果」，主要能搜到短剧、纪录片、课程等。

use super::super::{Hit, Site};
use super::{post_json, strip_tags, with_pwd};
use serde_json::json;
use std::sync::Mutex;

pub struct Hunhepan;
pub static X: Hunhepan = Hunhepan;

const API: &str = "https://qkpanso.com/v1/search/disk";

impl Site for Hunhepan {
    fn id(&self) -> &'static str {
        "hunhepan"
    }
    fn name(&self) -> &'static str {
        "混合盘"
    }
    fn home(&self) -> &'static str {
        "https://qkpanso.com/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let pages = [1, 2, 3];
        let results: Mutex<Vec<(i32, Result<serde_json::Value, String>)>> = Mutex::new(vec![]);
        crate::net::map_concurrent(&pages, 3, |&p| {
            let body = json!({
                "page": p, "q": q, "user": "", "exact": false, "format": [], "share_time": "",
                "size": 30, "type": "", "exclude_user": [],
                "adv_params": {"wechat_pwd": "", "platform": "pc"}
            });
            let r = post_json(API, &body, &[("Referer", "https://qkpanso.com/search".into()), ("Origin", "https://qkpanso.com".into())]);
            results.lock().unwrap().push((p, r));
        });
        let mut results = results.into_inner().unwrap_or_default();
        results.sort_by_key(|(p, _)| *p);
        let mut out: Vec<Hit> = vec![];
        let mut last_err = String::new();
        let mut any_ok = false;
        for (_, r) in results {
            let v = match r {
                Ok(v) => v,
                Err(e) => {
                    last_err = e;
                    continue;
                }
            };
            let code = v.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
            if code == 419 {
                // 网站不提供该词的结果，不算出错
                any_ok = true;
                continue;
            }
            if code != 200 {
                last_err = v.get("msg").and_then(|m| m.as_str()).unwrap_or("接口返回错误").to_string();
                continue;
            }
            any_ok = true;
            let list = v.pointer("/data/list").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            for it in list {
                let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let link = s("link");
                if link.is_empty() {
                    continue;
                }
                let title = strip_tags(&s("disk_name"));
                let files = strip_tags(&s("files")).replace("file:", "");
                let mut h = Hit::new(&title, &files, "", &with_pwd(&link, &s("disk_pass")), &[]);
                h.date = s("shared_time");
                if h.links.is_empty() || out.iter().any(|o| o.links[0].share_id == h.links[0].share_id) {
                    continue;
                }
                out.push(h);
            }
        }
        if !any_ok && out.is_empty() {
            return Err(format!("夸克盘搜搜索失败：{last_err}"));
        }
        Ok(out)
    }
}
