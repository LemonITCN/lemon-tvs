//! 网站：美体资源 https://video.451024.xyz/
//! 参考 PanSou 插件 meitizy（MIT）。
//! 搜索方式：POST JSON 到 `https://apis.451024.xyz/api/media/search`（title/page/size，size 只接受 10），
//! 返回 data 数组，每条直接带分享地址（link，提取码在 ?pwd= 里），并发取前 3 页。

use super::super::{Hit, Site};
use super::post_json;
use serde_json::json;
use std::sync::Mutex;

pub struct Meitizy;
pub static X: Meitizy = Meitizy;

const API: &str = "https://apis.451024.xyz/api/media/search";
const FRONT: &str = "https://video.451024.xyz";

impl Site for Meitizy {
    fn id(&self) -> &'static str {
        "meitizy"
    }
    fn name(&self) -> &'static str {
        "美体资源"
    }
    fn home(&self) -> &'static str {
        "https://video.451024.xyz/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let pages = [1, 2, 3];
        let results: Mutex<Vec<(i32, Result<serde_json::Value, String>)>> = Mutex::new(vec![]);
        crate::net::map_concurrent(&pages, 3, |&p| {
            let r = post_json(
                API,
                &json!({"title": q, "page": p, "size": 10}),
                &[("Origin", FRONT.into()), ("Referer", format!("{FRONT}/"))],
            );
            results.lock().unwrap().push((p, r));
        });
        let mut results = results.into_inner().unwrap_or_default();
        results.sort_by_key(|(p, _)| *p);
        if results.iter().all(|(_, r)| r.is_err()) {
            let e = results.into_iter().find_map(|(_, r)| r.err()).unwrap_or_default();
            return Err(format!("美体资源搜索失败：{e}"));
        }
        let mut out: Vec<Hit> = vec![];
        for (_, r) in results {
            let Ok(v) = r else { continue };
            let list = v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default();
            for it in list {
                let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let link = s("link");
                if link.is_empty() {
                    continue;
                }
                // 只从 link 本身取链接与提取码（content 里会混着其他网盘的提取码）
                let mut h = Hit::new(s("title").trim_end_matches('*'), &s("content"), "", &link, &[]);
                h.date = if s("created_at").is_empty() { s("updated_at") } else { s("created_at") };
                if h.links.is_empty() || out.iter().any(|o| o.links[0].share_id == h.links[0].share_id) {
                    continue;
                }
                out.push(h);
            }
        }
        Ok(out)
    }
}
