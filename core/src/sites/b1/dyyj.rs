//! 电影云集论坛（https://bbs.dyyjmax.org），参考 PanSou 插件 dyyj（MIT）。
//! 搜索方式：网站是 Flarum 论坛，直接用 Flarum 自带接口
//! `/api/discussions?filter[q]=<词>&include=firstPost`（JSON），一次请求拿到主题与首帖正文 HTML，从首帖里取网盘链接；
//! PanSou 原插件是解析搜索页 noscript 再逐个打开详情页，这里省掉了详情页请求。

use super::super::{enc, get_json, Hit, Site};
use super::text_and_hrefs;
use scraper::Html;
use std::collections::HashMap;

pub struct Dyyj;
pub static X: Dyyj = Dyyj;

const BASE: &str = "https://bbs.dyyjmax.org";

impl Site for Dyyj {
    fn id(&self) -> &'static str {
        "dyyj"
    }
    fn name(&self) -> &'static str {
        "电影云集论坛"
    }
    fn home(&self) -> &'static str {
        "https://bbs.dyyjmax.org/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let url = format!("{BASE}/api/discussions?filter%5Bq%5D={}&include=firstPost&page%5Blimit%5D=20", enc(q));
        let v = get_json(&url)?;
        let Some(list) = v["data"].as_array() else {
            return Err("电影云集论坛接口返回格式变了".into());
        };
        let posts: HashMap<&str, &str> = v["included"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["type"] == "posts")
            .filter_map(|x| Some((x["id"].as_str()?, x["attributes"]["contentHtml"].as_str()?)))
            .collect();
        let mut out = vec![];
        for d in list {
            let a = &d["attributes"];
            let title = a["title"].as_str().unwrap_or("").trim();
            let Some(html) = d["relationships"]["firstPost"]["data"]["id"].as_str().and_then(|id| posts.get(id)) else { continue };
            let frag = Html::parse_fragment(html);
            let (text, hrefs) = text_and_hrefs(frag.root_element());
            let page = match (d["id"].as_str(), a["slug"].as_str()) {
                (Some(id), Some(slug)) if !slug.is_empty() => format!("{BASE}/d/{id}-{slug}"),
                (Some(id), _) => format!("{BASE}/d/{id}"),
                _ => format!("{BASE}/"),
            };
            let mut h = Hit::new(title, &text, &page, &text, &hrefs);
            h.date = a["createdAt"].as_str().unwrap_or("").to_string();
            if !h.links.is_empty() {
                out.push(h);
            }
        }
        Ok(out)
    }
}
