//! 网站：飞快影视 https://feikuai.in/
//! 参考 PanSou 插件 feikuai（MIT）。
//! 搜索方式：站内「网盘资源」面板由前端调用 `/t_search/search_proxy.php`（GET，返回 JSON），
//! 结果按网盘类型分组，每条直接带分享地址与提取码，不用进详情页。
//! （PanSou 原用的 feikuai.tv 磁力接口现已 403，网页模板也改成前端异步加载，故改走这个接口。）

use super::super::{enc, Hit, Site};
use super::{get_with, with_pwd};

pub struct Feikuai;
pub static X: Feikuai = Feikuai;

const BASE: &str = "https://feikuai.in";

impl Site for Feikuai {
    fn id(&self) -> &'static str {
        "feikuai"
    }
    fn name(&self) -> &'static str {
        "飞快影视"
    }
    fn home(&self) -> &'static str {
        "https://feikuai.in/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let page = format!("{BASE}/vodsearch/-------------.html?wd={}&ext=1", enc(q));
        let api = format!("{BASE}/t_search/search_proxy.php?wd={}&res=merge&src=all&title_only=1&max_total=200", enc(q));
        let body = get_with(&api, &[("Accept", "application/json".into()), ("Referer", page.clone())])
            .map_err(|e| format!("飞快影视搜索失败：{e}"))?;
        let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| "飞快影视返回的不是 JSON（可能是验证页面）".to_string())?;
        let Some(groups) = v.get("data").and_then(|d| d.as_object()) else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for items in groups.values() {
            let Some(items) = items.as_array() else { continue };
            for it in items {
                let s = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let url = s("url");
                if url.is_empty() {
                    continue;
                }
                let note_raw = s("note");
                let title = if !s("title").is_empty() { s("title") } else { note_raw.clone() };
                let note = [note_raw, s("desc")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
                let mut h = Hit::new(&title, &note, &page, &with_pwd(&url, &s("password")), &[]);
                h.date = s("datetime");
                if !h.links.is_empty() {
                    out.push(h);
                }
            }
        }
        Ok(out)
    }
}
