//! 下载类来源：公开的种子 / 磁力搜索站，结果是磁力链接（界面上单独放在「下载」分区）。
//! 每个网站一个文件：`mod <id>;`，再把 `&<id>::X` 加进 SITES。
//! 这些站本身不判死活；做种人数由 checker 向公共 Tracker 查。

use super::{Hit, Site};
use crate::links::parse_share_link;

mod bitsearch;
mod bt4g;
mod btdig;
mod torrentkitty;

pub static SITES: &[&dyn Site] = &[&bt4g::X, &btdig::X, &bitsearch::X, &torrentkitty::X];

/// 去掉 HTML 标签、解开常见实体
fn plain(html: &str) -> String {
    static TAG: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"<[^>]*>").unwrap());
    unescape(&TAG.replace_all(html, "")).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unescape(s: &str) -> String {
    s.replace("&#x3D;", "=")
        .replace("&#61;", "=")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// 一条磁力结果
fn magnet_hit(title: &str, magnet: &str, page: &str, date: &str, size: &str) -> Option<Hit> {
    let link = parse_share_link(&unescape(magnet), "")?;
    let title = plain(title);
    if title.is_empty() {
        return None;
    }
    Some(Hit {
        title: title.chars().take(200).collect(),
        note: title.chars().take(2000).collect(),
        page: page.to_string(),
        date: date.to_string(),
        links: vec![link],
        size: normalize_size(size),
    })
}

/// 「1.75GB」「8.39 mb」→「1.75 GB」；认不出的返回空
pub fn normalize_size(s: &str) -> String {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)([\d.]+)\s*([KMGT]i?B|B)\b").unwrap());
    RE.captures(s)
        .map(|c| {
            let unit = c[2].to_uppercase().replace("IB", "B");
            format!("{} {unit}", &c[1])
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(normalize_size("1.75GB"), "1.75 GB");
        assert_eq!(normalize_size("8.39 mb"), "8.39 MB");
        assert_eq!(normalize_size("2 GiB"), "2 GB");
        assert_eq!(normalize_size("N/A"), "");
    }

    // 联网实测：cargo test -p lemon-tvs-core sites::dl -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        for s in SITES {
            match s.search("走马上任") {
                Ok(v) => {
                    println!("{} {} 条", s.name(), v.len());
                    for h in v.iter().take(3) {
                        println!("   {} | {} | {} | {}", h.title, h.size, h.date, &h.links[0].url[..h.links[0].url.len().min(70)]);
                    }
                    assert!(!v.is_empty(), "{} 没有结果", s.name());
                }
                Err(e) => panic!("{} 失败：{e}", s.name()),
            }
        }
    }
}
