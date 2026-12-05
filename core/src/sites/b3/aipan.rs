//! 爱盼（https://www.aipan.me）
//! 参考 PanSou 插件 aipan（MIT）。
//! 搜索方式：GET /api/movies/search?q= 取影片列表（JSON），再并发取 /api/movies/detail/<id>（最多 12 部，并发 4），
//! 详情里的 panLinks（网盘）与 resources（磁力 / ED2K）就是链接。

use super::super::{enc, Hit, Site};
use super::{json_req, squash};
use crate::links::{parse_share_link, ParsedLink};
use serde_json::Value;
use std::sync::Mutex;

pub struct Aipan;
pub static X: Aipan = Aipan;

const BASE: &str = "https://www.aipan.me";

impl Site for Aipan {
    fn id(&self) -> &'static str {
        "aipan"
    }
    fn name(&self) -> &'static str {
        "爱盼"
    }
    fn home(&self) -> &'static str {
        BASE
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let h = [("Referer", format!("{BASE}/")), ("Origin", BASE.to_string())];
        let v = json_req(&format!("{BASE}/api/movies/search?q={}", enc(&q)), None, &h).map_err(|e| format!("爱盼请求失败：{e}"))?;
        let mut ids: Vec<(String, String)> = vec![];
        for m in v["movies"].as_array().into_iter().flatten() {
            let id = match &m["id"] {
                Value::String(s) => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            let title = squash(m["title"].as_str().unwrap_or(""));
            if id.is_empty() || title.is_empty() || ids.iter().any(|(x, _)| *x == id) {
                continue;
            }
            ids.push((id, title));
            if ids.len() >= 12 {
                break;
            }
        }
        let out: Mutex<Vec<Option<Hit>>> = Mutex::new(vec![None; ids.len()]);
        let idx: Vec<usize> = (0..ids.len()).collect();
        crate::net::map_concurrent(&idx, 4, |&i| {
            let (id, title) = &ids[i];
            let referer = [("Referer", format!("{BASE}/movie/{id}")), ("Origin", BASE.to_string())];
            let Ok(d) = json_req(&format!("{BASE}/api/movies/detail/{}", enc(id)), None, &referer) else { return };
            let hit = to_hit(&d, id, title);
            if let Ok(mut o) = out.lock() {
                o[i] = hit;
            }
        });
        Ok(out.into_inner().unwrap_or_default().into_iter().flatten().collect())
    }
}

fn to_hit(d: &Value, id: &str, fallback: &str) -> Option<Hit> {
    let title = squash(d["title"].as_str().unwrap_or(""));
    let title = if title.is_empty() { fallback.to_string() } else { title };
    let mut links: Vec<ParsedLink> = vec![];
    let mut names = vec![];
    let lists = [("panLinks", "title"), ("resources", "name")];
    for (key, label) in lists {
        for r in d[key].as_array().into_iter().flatten() {
            let lab = r[label].as_str().unwrap_or("");
            // 提取码优先取地址里的 pwd，其次取说明文字里的「提取码：xxxx」
            let Some(l) = parse_share_link(r["url"].as_str().unwrap_or("").trim(), lab) else { continue };
            if links.iter().any(|x| x.provider == l.provider && x.share_id == l.share_id) {
                continue;
            }
            if key == "resources" && !lab.is_empty() {
                let size = r["sizeLabel"].as_str().unwrap_or("");
                names.push(if size.is_empty() { squash(lab) } else { format!("{} [{size}]", squash(lab)) });
            }
            links.push(l);
            if links.len() >= 64 {
                break;
            }
        }
    }
    if links.is_empty() {
        return None;
    }
    let mut parts = vec![];
    if let Some(y) = d["year"].as_i64().filter(|y| *y > 0) {
        parts.push(format!("年份：{y}"));
    }
    if let Some(r) = d["region"].as_str().filter(|s| !s.is_empty()) {
        parts.push(format!("地区：{r}"));
    }
    let join = |k: &str| d[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" / ")).unwrap_or_default();
    for (k, label) in [("genres", "类型"), ("directors", "导演"), ("actors", "主演")] {
        let s = join(k);
        if !s.is_empty() {
            parts.push(format!("{label}：{s}"));
        }
    }
    if let Some(s) = d["synopsis"].as_str().map(squash).filter(|s| !s.is_empty()) {
        parts.push(s);
    }
    if !names.is_empty() {
        parts.push(format!("资源：{}", names.join("；")));
    }
    let mut h = Hit::new(&title, &parts.join("\n"), &format!("{BASE}/movie/{id}"), "", &[]);
    h.links = links;
    Some(h)
}
