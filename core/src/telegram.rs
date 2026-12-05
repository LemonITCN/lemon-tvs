//! Telegram 公开频道搜索：直接读 https://t.me/s/<频道>?q=<关键词> 的公开预览页并解析。

use crate::db::{Candidate, Resource};
use crate::links::{clean_title, extract_links};
use crate::net::{self, Request};
use crate::util::{normalize, now_iso, parse_iso};
use regex::Regex;
use scraper::{ElementRef, Html, Node, Selector};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// 关键词里的每个词都要出现在资源自己的标题或说明里（频道搜索会按单字拆分，结果要再核对一遍）
pub fn matches_query(title: &str, note: &str, q: &str) -> bool {
    let text = normalize(&format!("{title}\n{note}"));
    q.split_whitespace().take(8).all(|t| text.contains(&normalize(t)))
}

static LINK_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https?://|magnet:\?|ed2k://").unwrap());
static TRAIL_PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s:：|]+$").unwrap());
static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{P}\p{S}\s]").unwrap());
static GENERIC_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:夸克|百度|迅雷|阿里|阿里云|天翼|移动|光鸭|UC|115|123|PikPak)?(?:网盘|云盘)?(?:链接|下载|备用|资源)?|提取码\w*|密码\w*)$").unwrap()
});

/// 一条消息里列了多部作品（每行「片名 链接」）时拆成多条
fn catalogue_entries(text: &str) -> Option<Vec<(String, String)>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let headers: Vec<String> = lines
        .iter()
        .map(|line| {
            if extract_links(line, &[]).is_empty() {
                return String::new();
            }
            let Some(m) = LINK_START.find(line) else { return String::new() };
            let prefix = clean_title(&line[..m.start()]);
            let prefix = TRAIL_PUNCT.replace(&prefix, "").trim().to_string();
            let label = PUNCT.replace_all(&prefix, "").to_string();
            if label.is_empty() || prefix == "网盘资源" || GENERIC_LABEL.is_match(&label) {
                return String::new();
            }
            prefix
        })
        .collect();
    let distinct: std::collections::HashSet<&String> = headers.iter().filter(|h| !h.is_empty()).collect();
    if distinct.len() < 2 {
        return None;
    }
    let mut entries: Vec<(String, String)> = vec![];
    for (i, line) in lines.iter().enumerate() {
        if !headers[i].is_empty() {
            entries.push((headers[i].clone(), line.to_string()));
        } else if let Some(last) = entries.last_mut() {
            last.1.push('\n');
            last.1.push_str(line);
        }
    }
    Some(entries)
}

/// 把消息正文转成两份文字：`note` 是看到的文字，`extraction` 额外把超链接地址补在链接文字后面
fn walk(el: ElementRef, note: &mut String, extraction: &mut String) {
    for child in el.children() {
        match child.value() {
            Node::Text(t) => {
                note.push_str(t);
                extraction.push_str(t);
            }
            Node::Element(e) => {
                let Some(child_el) = ElementRef::wrap(child) else { continue };
                match e.name() {
                    "br" => {
                        note.push('\n');
                        extraction.push('\n');
                    }
                    "a" => {
                        let before = note.len();
                        walk(child_el, note, extraction);
                        let href = e.attr("href").unwrap_or("");
                        if !href.is_empty() && !note[before..].contains(href) {
                            extraction.push(' ');
                            extraction.push_str(href);
                            extraction.push(' ');
                        }
                    }
                    "div" | "p" => {
                        walk(child_el, note, extraction);
                        note.push('\n');
                        extraction.push('\n');
                    }
                    _ => walk(child_el, note, extraction),
                }
            }
            _ => {}
        }
    }
}

static SEL_MSG: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".tgme_widget_message").unwrap());
static SEL_TEXT: LazyLock<Selector> = LazyLock::new(|| Selector::parse(".tgme_widget_message_text").unwrap());
static SEL_TIME: LazyLock<Selector> = LazyLock::new(|| Selector::parse("time").unwrap());
static SEL_LINKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".tgme_widget_message_text a, .tgme_widget_message_inline_keyboard a").unwrap());

pub fn parse_page(html: &str, channel: &str) -> Vec<Candidate> {
    let doc = Html::parse_document(html);
    let mut out = vec![];
    for msg in doc.select(&SEL_MSG) {
        let Some(body) = msg.select(&SEL_TEXT).next() else { continue };
        let (mut note, mut extraction) = (String::new(), String::new());
        walk(body, &mut note, &mut extraction);
        let note = note.trim().to_string();
        if note.is_empty() {
            continue;
        }
        let date = msg
            .select(&SEL_TIME)
            .next()
            .and_then(|t| t.value().attr("datetime"))
            .and_then(parse_iso)
            .unwrap_or_else(now_iso);
        let post = msg.value().attr("data-post").unwrap_or(channel).to_string();
        let hrefs: Vec<String> =
            msg.select(&SEL_LINKS).filter_map(|a| a.value().attr("href")).map(str::to_string).collect();
        let entries = catalogue_entries(&extraction);
        let groups = entries.clone().unwrap_or_else(|| vec![(clean_title(&note), note.clone())]);
        for (title, entry_note) in groups {
            let links = if entries.is_some() { extract_links(&entry_note, &[]) } else { extract_links(&extraction, &hrefs) };
            for l in links {
                out.push(Candidate {
                    title: title.clone(),
                    note: entry_note.chars().take(5000).collect(),
                    url: l.url,
                    password: l.password,
                    provider: l.provider,
                    share_id: l.share_id,
                    source: format!("tg:{channel}"),
                    source_url: format!("https://t.me/{post}"),
                    discovered_at: date.clone(),
                });
            }
        }
    }
    out
}

static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Vec<Resource>)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn clear_cache() {
    CACHE.lock().unwrap().clear();
}

/// 搜索一个频道；结果写进本地索引后，只返回真正匹配关键词的
pub fn search_channel(core: &crate::Core, channel: &str, q: &str) -> Result<Vec<Resource>, String> {
    let key = format!("{}:{}", channel.to_lowercase(), q.to_lowercase());
    if let Some((at, items)) = CACHE.lock().unwrap().get(&key) {
        if at.elapsed() < Duration::from_secs(15 * 60) {
            return Ok(items.clone());
        }
    }
    let mut url = format!("https://t.me/s/{}", percent_encoding::utf8_percent_encode(channel, percent_encoding::NON_ALPHANUMERIC));
    if !q.is_empty() {
        url.push_str("?q=");
        url.push_str(&percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC).to_string());
    }
    let result = net::send(Request::get(&url).timeout(14)).and_then(|r| {
        if !r.ok() {
            return Err(format!("Telegram HTTP {}", r.status));
        }
        let html = r.text();
        if !html.contains("tgme_channel_info") && !html.contains("tgme_widget_message") {
            return Err("频道不存在或不能公开预览".into());
        }
        Ok(html)
    });
    let html = match result {
        Ok(h) => h,
        Err(err) => {
            core.db.channel_error(channel, &err);
            return Err(err);
        }
    };
    // 同一个分享在多条消息里出现时（剧集更新），只保留最新一条
    let mut latest: HashMap<String, Candidate> = HashMap::new();
    for c in parse_page(&html, channel) {
        let k = format!("{}:{}", c.provider, c.share_id);
        match latest.get(&k) {
            Some(prev) if prev.discovered_at > c.discovered_at => {}
            _ => {
                latest.insert(k, c);
            }
        }
    }
    let candidates: Vec<Candidate> = latest.into_values().collect();
    let saved = core.db.save_candidates(&candidates);
    let items: Vec<Resource> = saved.into_iter().filter(|r| matches_query(&r.title, &r.note, q)).collect();
    core.db.channel_ok(channel);
    let mut cache = CACHE.lock().unwrap();
    if cache.len() > 300 {
        let oldest = cache.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone());
        if let Some(k) = oldest {
            cache.remove(&k);
        }
    }
    cache.insert(key, (Instant::now(), items.clone()));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html><body><div class="tgme_channel_info"></div>
    <div class="tgme_widget_message" data-post="chan/12">
      <div class="tgme_widget_message_text">名称：凡人修仙传<br>链接：<a href="https://pan.quark.cn/s/abc111">点我</a> 提取码：A1b2</div>
      <time datetime="2026-11-01T08:00:00+00:00"></time>
    </div>
    <div class="tgme_widget_message" data-post="chan/13">
      <div class="tgme_widget_message_text">斗破苍穹 https://pan.baidu.com/s/1xyz?pwd=1234<br>三体 https://pan.xunlei.com/s/VNabc</div>
      <time datetime="2026-11-02T08:00:00+00:00"></time>
    </div></body></html>"#;

    #[test]
    fn parses_messages_and_catalogues() {
        let c = parse_page(PAGE, "chan");
        assert_eq!(c.len(), 3);
        let q = c.iter().find(|x| x.provider == "quark").unwrap();
        assert_eq!(q.title, "凡人修仙传");
        assert_eq!(q.password, "A1b2");
        assert_eq!(q.source_url, "https://t.me/chan/12");
        assert_eq!(q.discovered_at, "2026-11-01T08:00:00.000Z");
        let b = c.iter().find(|x| x.provider == "baidu").unwrap();
        assert_eq!(b.title, "斗破苍穹");
        let x = c.iter().find(|x| x.provider == "xunlei").unwrap();
        assert_eq!(x.title, "三体");
    }

    #[test]
    fn query_matching() {
        assert!(matches_query("凡人修仙传 第100集", "", "凡人 修仙"));
        assert!(!matches_query("凡人修仙传", "", "斗破"));
        assert!(matches_query("ＡＢＣ", "", "abc"));
    }
}
