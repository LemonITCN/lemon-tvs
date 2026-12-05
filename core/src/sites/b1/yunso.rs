//! 小云搜索（https://www.yunso.net），参考 PanSou 插件 yunso（MIT）。
//! 搜索方式：网站公开的开放搜索接口 `/api/opensearch.php?wd=<词>`（JSON，Data[] 里直接给分享链接与提取码）。
//! PanSou 原插件走的 `/api/Core/search2` 现在对游客要求先过搜索验证，网站提示程序化获取请改用开放搜索接口，这里照此实现。

use super::super::{enc, get_json, Hit, Site};

pub struct Yunso;
pub static X: Yunso = Yunso;

impl Site for Yunso {
    fn id(&self) -> &'static str {
        "yunso"
    }
    fn name(&self) -> &'static str {
        "小云搜索"
    }
    fn home(&self) -> &'static str {
        "https://www.yunso.net/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let v = get_json(&format!("https://www.yunso.net/api/opensearch.php?wd={}", enc(q)))?;
        let Some(list) = v["Data"].as_array() else {
            return Err("小云搜索接口返回格式变了".into());
        };
        let page = format!("https://www.yunso.net/index/user/s?wd={}", enc(q));
        let mut out = vec![];
        for it in list {
            let title = it["ScrName"].as_str().unwrap_or("").trim();
            let url = it["Scrurl"].as_str().unwrap_or("").trim().trim_end_matches(['?', '&']);
            if url.is_empty() {
                continue;
            }
            let pass = it["Scrpass"].as_str().unwrap_or("").trim();
            let text = if pass.is_empty() { url.to_string() } else { format!("{url} 提取码：{pass}") };
            let mut h = Hit::new(title, title, &page, &text, &[]);
            h.date = date_of(&it["addtime"]);
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}

/// addtime 是毫秒时间戳（数字或字符串）
fn date_of(v: &serde_json::Value) -> String {
    let ms = v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0);
    if ms <= 0 {
        return String::new();
    }
    time::OffsetDateTime::from_unix_timestamp(ms / 1000).map(crate::util::fmt_iso).unwrap_or_default()
}
