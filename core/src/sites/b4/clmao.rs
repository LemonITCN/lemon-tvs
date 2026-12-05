//! 网站：磁力猫 https://clm64.top/
//! 参考 PanSou 插件 clmao（MIT）。
//! 搜索方式：GET `/search?word=<关键词的 Base64>&sort=time[&p=<页>]`，取 `#Search_list_wrapper li`。
//! 详情页地址 `/information/<32 位 Base32>` 的末段就是种子的 info hash（Base32 形式），
//! 直接解码成 40 位十六进制拼出磁力链接，不用再进详情页。并发取前 2 页。
//! 页面有时整体用 `atob("…")` 包一层（Base64 + URL 编码），先解开再解析。

use super::super::{get_text, Hit, Site};
use super::text_of;
use base64::Engine;
use regex::Regex;
use scraper::{Html, Selector};
use std::sync::{LazyLock, Mutex};

pub struct Clmao;
pub static X: Clmao = Clmao;

const BASE: &str = "https://clm64.top";

static PAYLOAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)atob\(["']([A-Za-z0-9+/=]+)["']\)"#).unwrap());
static DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"创建时间：\s*(\d{4}-\d{2}-\d{2})").unwrap());

impl Site for Clmao {
    fn id(&self) -> &'static str {
        "clmao"
    }
    fn name(&self) -> &'static str {
        "磁力猫"
    }
    fn home(&self) -> &'static str {
        "https://clm64.top/"
    }
    fn search(&self, q: &str) -> Result<Vec<Hit>, String> {
        let word = base64::engine::general_purpose::STANDARD.encode(q.as_bytes());
        let first = format!("{BASE}/search?word={}&sort=time", super::super::enc(&word));
        let urls = vec![first.clone(), format!("{first}&p=2")];
        let pages: Mutex<Vec<(usize, Result<String, String>)>> = Mutex::new(vec![]);
        let idx: Vec<usize> = (0..urls.len()).collect();
        crate::net::map_concurrent(&idx, 2, |&i| {
            let r = get_text(&urls[i]);
            pages.lock().unwrap().push((i, r));
        });
        let mut pages = pages.into_inner().unwrap_or_default();
        pages.sort_by_key(|(i, _)| *i);
        if pages.first().map(|(_, r)| r.is_err()).unwrap_or(true) {
            let e = pages.into_iter().find_map(|(_, r)| r.err()).unwrap_or_default();
            return Err(format!("磁力猫搜索失败：{e}"));
        }
        let mut out: Vec<Hit> = vec![];
        for (_, r) in pages {
            let Ok(html) = r else { continue };
            for h in parse(&decode_payload(&html)) {
                if !out.iter().any(|o| o.links[0].share_id == h.links[0].share_id) {
                    out.push(h);
                }
            }
        }
        Ok(out)
    }
}

/// 解开 `atob("…")` 包装；没有包装就原样返回
fn decode_payload(raw: &str) -> String {
    let Some(b64) = PAYLOAD.captures(raw).and_then(|c| c.get(1)) else { return raw.to_string() };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.as_str()) else { return raw.to_string() };
    let s = String::from_utf8_lossy(&bytes).into_owned();
    percent_encoding::percent_decode_str(&s).decode_utf8().map(|c| c.into_owned()).unwrap_or(s)
}

fn parse(html: &str) -> Vec<Hit> {
    let doc = Html::parse_document(html);
    let (Ok(li), Ok(title_sel), Ok(info_sel)) = (
        Selector::parse("#Search_list_wrapper li"),
        Selector::parse("a.SearchListTitle_result_title"),
        Selector::parse(".Search_list_info"),
    ) else {
        return vec![];
    };
    let mut out = vec![];
    for item in doc.select(&li) {
        let Some(a) = item.select(&title_sel).next() else { continue };
        let Some(href) = a.value().attr("href") else { continue };
        let token = href.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        let Some(hash) = base32_hex(token) else { continue };
        // 关键词被拆成一个个 <em>，文字直接拼接，不能加分隔
        let title = a.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            continue;
        }
        let info = item.select(&info_sel).next().map(|e| text_of(&e)).unwrap_or_default();
        let magnet = format!("magnet:?xt=urn:btih:{hash}");
        let page = super::super::abs(BASE, href);
        let mut h = Hit::new(&title, &format!("{title}\n{info}"), &page, &magnet, &[]);
        h.date = DATE.captures(&info).map(|c| c[1].to_string()).unwrap_or_default();
        if !h.links.is_empty() {
            out.push(h);
        }
    }
    out
}

/// 32 位 Base32（RFC 4648，小写）→ 40 位大写十六进制
fn base32_hex(s: &str) -> Option<String> {
    if s.len() != 32 {
        return None;
    }
    let mut bits: u64 = 0;
    let mut n = 0;
    let mut out = String::with_capacity(40);
    for c in s.bytes() {
        let v = match c {
            b'a'..=b'z' => c - b'a',
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        } as u64;
        bits = (bits << 5) | v;
        n += 5;
        while n >= 8 {
            n -= 8;
            out.push_str(&format!("{:02X}", (bits >> n) & 0xff));
        }
        bits &= (1 << n) - 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base32() {
        assert_eq!(super::base32_hex("ocnubdigtzju47wpfb3u2bbgyg3xcha7").as_deref(), Some("709B408D069E534E7ECF28774D0426C1B7711C1F"));
        assert!(super::base32_hex("short").is_none());
    }
}
