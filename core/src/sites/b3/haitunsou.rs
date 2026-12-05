//! 海豚搜（https://www.haitunsou.com）
//! 参考 PanSou 插件 haitunsou（MIT）。
//! 搜索方式：GET /s/<关键词>.html，结果以 `JSON.parse('...')` 的形式内嵌在页面脚本里，
//! 取出单引号字符串、按 JS 规则反转义后解析 JSON，每条直接带网盘地址与提取码。

use super::super::{enc, get_text, Hit, Site};
use super::{share, squash};

pub struct Haitunsou;
pub static X: Haitunsou = Haitunsou;

const BASE: &str = "https://www.haitunsou.com";
const MARKERS: &[&str] = &["const list = JSON.parse('", "let listItems = JSON.parse('"];

impl Site for Haitunsou {
    fn id(&self) -> &'static str {
        "haitunsou"
    }
    fn name(&self) -> &'static str {
        "海豚搜"
    }
    fn home(&self) -> &'static str {
        BASE
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let q = squash(q);
        if q.is_empty() {
            return Ok(vec![]);
        }
        let page = format!("{BASE}/s/{}.html", enc(&q));
        let body = get_text(&page).map_err(|e| format!("海豚搜请求失败：{e}"))?;
        let Some(raw) = embedded(&body) else {
            return Err("海豚搜页面里没有找到结果数据（可能改版或出现验证页）".into());
        };
        let json = js_unescape(raw);
        let v: serde_json::Value = serde_json::from_str(&json).map_err(|_| "海豚搜结果数据解析失败".to_string())?;
        let mut out = vec![];
        for it in v.as_array().into_iter().flatten() {
            let mut raw_title = squash(it["title"].as_str().unwrap_or(""));
            if raw_title.is_empty() {
                raw_title = squash(it["name"].as_str().unwrap_or(""));
            }
            let (title, desc) = split_title(&raw_title);
            if title.is_empty() {
                continue;
            }
            let Some(link) = share(it["url"].as_str().unwrap_or(""), it["code"].as_str().unwrap_or("")) else {
                continue;
            };
            let mut note = squash(it["name"].as_str().unwrap_or(""));
            if note.is_empty() {
                note = desc;
            }
            let mut h = Hit::new(&title, &note, &page, "", &[]);
            h.date = it["times"].as_str().unwrap_or("").to_string();
            h.links = vec![link];
            out.push(h);
        }
        Ok(out)
    }
}

/// 找到内嵌的单引号字符串（不含引号）
fn embedded(body: &str) -> Option<&str> {
    let start = MARKERS.iter().find_map(|m| body.find(m).map(|i| i + m.len()))?;
    let bytes = body.as_bytes();
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'\'' => return body.get(start..i),
            _ => {}
        }
    }
    None
}

/// 按 JavaScript 单引号字符串规则反转义
fn js_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    let mut pending_high: Option<u16> = None;
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = it.next() else { break };
        match e {
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'v' => out.push('\u{b}'),
            '0' => out.push('\0'),
            '\n' => {}
            'x' | 'u' => {
                let n = if e == 'x' { 2 } else { 4 };
                let hex: String = (0..n).filter_map(|_| it.next()).collect();
                let Ok(unit) = u16::from_str_radix(&hex, 16) else { continue };
                if (0xD800..0xDC00).contains(&unit) {
                    pending_high = Some(unit);
                    continue;
                }
                if (0xDC00..0xE000).contains(&unit) {
                    if let Some(hi) = pending_high.take() {
                        out.push_str(&String::from_utf16_lossy(&[hi, unit]));
                    }
                    continue;
                }
                if let Some(ch) = char::from_u32(unit as u32) {
                    out.push(ch);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn split_title(v: &str) -> (String, String) {
    let mut v = v.trim();
    for p in ["资源标题：", "资源标题:"] {
        v = v.strip_prefix(p).unwrap_or(v).trim();
    }
    for m in ["资源描述：", "资源描述:"] {
        if let Some(i) = v.find(m) {
            return (v[..i].trim().to_string(), v[i + m.len()..].trim().to_string());
        }
    }
    (v.to_string(), String::new())
}

#[cfg(test)]
mod tests {
    #[test]
    fn parse_embedded() {
        let html = r#"<script>const list = JSON.parse('[{"title":"A中","url":"https:\/\/pan.quark.cn\/s\/abc123","code":null,"times":"2026-12-05"}]');</script>"#;
        let raw = super::embedded(html).unwrap();
        let v: serde_json::Value = serde_json::from_str(&super::js_unescape(raw)).unwrap();
        assert_eq!(v[0]["url"], "https://pan.quark.cn/s/abc123");
        assert_eq!(v[0]["title"], "A中");
        assert_eq!(super::split_title("资源标题：X 资源描述：Y"), ("X".into(), "Y".into()));
    }
}
