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

/// 关键词里的每个词都要出现在资源的标题里，或是说明里的 #标签里。
/// 只在简介正文里顺带提到的不算（别的片子的剧情简介、软件介绍里写了这个词，《》里也一样）；
/// 频道搜索会按单字拆分，结果要再核对一遍。
pub fn matches_query(title: &str, note: &str, q: &str) -> bool {
    let title = normalize(title);
    let mut named: Option<String> = None;
    q.split_whitespace().take(8).all(|t| {
        let t = normalize(t);
        title.contains(&t) || named.get_or_insert_with(|| named_parts(note)).contains(&t)
    })
}

static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#[^\s#]+").unwrap());

/// 说明里的 #标签
fn named_parts(note: &str) -> String {
    let note = normalize(note);
    NAMED.find_iter(&note).map(|m| m.as_str()).collect::<Vec<_>>().join("\n")
}

static LINK_START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https?://|magnet:\?|ed2k://").unwrap());
static TRAIL_PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s:：|]+$").unwrap());
static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{P}\p{S}\s]").unwrap());
/// 链接前面只是网盘名、「链接」之类的标签（含被换行截断的「夸」「度」）
static GENERIC_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:夸克|百度|迅雷|阿里|阿里云|天翼|移动|光鸭|UC|115|123|PikPak|夸|度|百|迅|雷)?(?:高码|原画|极速)?(?:网盘|云盘|盘)?(?:链接|地址|下载|备用|资源)?\d*|提取码\w*|密码\w*)$").unwrap()
});
/// 不是片名的说明行
static FIELD_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:#|简介|描述|介绍|剧情|大小|体积|标签|类型|主演|演员|导演|编剧|备注|提取码|密码|频道|群组|投稿|来源|更新|格式|画质|评分|豆瓣|地区|语言|上映|集数|关注|订阅)").unwrap()
});

/// 链接行的前缀：片名就返回，网盘标签之类返回 None
fn link_prefix(line: &str) -> Option<String> {
    let m = LINK_START.find(line)?;
    let prefix = clean_title(&line[..m.start()]);
    let prefix = TRAIL_PUNCT.replace(&prefix, "").trim().to_string();
    let label = PUNCT.replace_all(&prefix, "").to_string();
    if label.chars().count() < 2 || prefix == "网盘资源" || GENERIC_LABEL.is_match(&label) {
        return None;
    }
    Some(prefix)
}

/// 单独一行的网盘标签（「夸克：」「百」）
fn is_label_line(line: &str) -> bool {
    let label = PUNCT.replace_all(line.trim(), "").to_string();
    label.chars().count() < 2 || GENERIC_LABEL.is_match(&label)
}

/// 能当片名的独立一行（下面紧跟着链接行）
fn title_line(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.chars().count() > 80 || FIELD_LINE.is_match(t) || LINK_START.is_match(t) {
        return None;
    }
    let label = PUNCT.replace_all(t, "").to_string();
    if label.chars().count() < 2 || GENERIC_LABEL.is_match(&label) {
        return None;
    }
    Some(clean_title(t))
}

/// 一条消息里列了多部作品时拆成多条。两种写法：
/// - 每行「片名 链接」；
/// - 「片名」单独一行，下面跟着若干「夸克：链接」「百度：链接」行。
fn catalogue_entries(text: &str) -> Option<Vec<(String, String)>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut entries: Vec<(String, String)> = vec![];
    // 上一个链接行之后积累的非链接行
    let mut buf: Vec<&str> = vec![];
    let push = |entries: &mut Vec<(String, String)>, title: String, body: String| entries.push((title, body));
    for line in &lines {
        if extract_links(line, &[]).is_empty() {
            buf.push(line);
            continue;
        }
        if let Some(prefix) = link_prefix(line) {
            // 「片名 链接」：前面积累的行归上一条
            if let Some(last) = entries.last_mut() {
                for b in buf.drain(..) {
                    last.1.push('\n');
                    last.1.push_str(b);
                }
            }
            push(&mut entries, prefix, line.to_string());
            buf.clear();
            continue;
        }
        // 网盘标签行：紧挨着的上一行（跳过空行和「夸：」这类单独的标签行）是片名就开新条目，否则接在当前条目后面
        let prev = buf.iter().rposition(|b| !b.trim().is_empty() && !is_label_line(b));
        let started = prev.and_then(|i| title_line(buf[i]).map(|t| (i, t)));
        match started {
            Some((i, title)) => {
                if let Some(last) = entries.last_mut() {
                    for b in &buf[..i] {
                        last.1.push('\n');
                        last.1.push_str(b);
                    }
                }
                let mut body = buf[i..].join("\n");
                body.push('\n');
                body.push_str(line);
                push(&mut entries, title, body);
            }
            _ => match entries.last_mut() {
                Some(last) => {
                    for b in &buf {
                        last.1.push('\n');
                        last.1.push_str(b);
                    }
                    last.1.push('\n');
                    last.1.push_str(line);
                }
                None => {
                    let mut body = buf.join("\n");
                    body.push('\n');
                    body.push_str(line);
                    push(&mut entries, clean_title(&body), body);
                }
            },
        }
        buf.clear();
    }
    if let Some(last) = entries.last_mut() {
        for b in buf {
            last.1.push('\n');
            last.1.push_str(b);
        }
    }
    let distinct: std::collections::HashSet<&String> = entries.iter().map(|e| &e.0).collect();
    if distinct.len() < 2 {
        return None;
    }
    Some(entries.into_iter().map(|(t, b)| (t, b.trim().to_string())).collect())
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
                    size: String::new(),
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

#[cfg(test)]
mod catalogue_tests {
    use super::*;

    #[test]
    fn title_line_then_provider_lines() {
        let text = "国剧\n嫁金钗 (2026)[古装] 4K 更新10集\n夸克：https://pan.quark.cn/s/aaa111\n百度: https://pan.baidu.com/s/1aaa?pwd=wogg\n醉梦 (2026) 4K 更新10集\n夸克：https://pan.quark.cn/s/bbb222\n\n走马上任 4K 全40集\n夸克：https://pan.quark.cn/s/ccc333\n百度: https://pan.baidu.com/s/1ccc?pwd=wogg";
        let e = catalogue_entries(text).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].0, "嫁金钗 (2026)[古装] 4K 更新10集");
        assert!(e[0].1.contains("1aaa") && !e[0].1.contains("bbb222"));
        assert_eq!(e[2].0, "走马上任 4K 全40集");
        assert!(e[2].1.contains("1ccc") && !e[2].1.contains("aaa111"));
    }

    #[test]
    fn bare_links_under_title() {
        let text = "十万狂花入梦来 2026 4K 更新7集\n链接：https://pan.quark.cn/s/aaa111\nhttps://pan.baidu.com/s/1aaa?pwd=WOGG\n走马上任（2026）4K 更新34集\n链接：https://pan.quark.cn/s/bbb222\n https://pan.baidu.com/s/1bbb?pwd=wogg";
        let e = catalogue_entries(text).unwrap();
        assert_eq!(e.len(), 2);
        assert!(e[1].0.starts_with("走马上任") && e[1].1.contains("1bbb") && !e[1].1.contains("1aaa"));
    }

    #[test]
    fn broken_provider_label() {
        let text = "国剧「多喜一家人 更新08/40集」4K\n夸克：https://pan.quark.cn/s/aaa111\n百\n度：https://pan.baidu.com/s/1aaa?pwd=8888\n\n国剧「走马上任 完结40集」4K\n夸：\nhttps://pan.quark.cn/s/bbb222";
        let e = catalogue_entries(text).unwrap();
        assert_eq!(e.len(), 2);
        assert!(e[0].1.contains("1aaa"));
        assert!(e[1].0.contains("走马上任") && e[1].1.contains("bbb222"));
    }

    #[test]
    fn single_work_post_is_not_split() {
        let text = "电影：《分手清单》2025\n马天泽和夏沫是一对情侣。\n#分手清单 #剧情\n夸克：https://pan.quark.cn/s/aaa111\n百度:https://pan.baidu.com/s/1aaa?pwd=54ag\n迅雷：https://pan.xunlei.com/s/VOabc?pwd=kdcq";
        assert!(catalogue_entries(text).is_none());
    }

    #[test]
    fn synopsis_mention_does_not_match() {
        let note = "让子弹飞\n民国年间，张麻子走马上任鹅城县长……\n#让子弹飞 #剧情";
        assert!(!matches_query("【豆8.9分】让子弹飞-2010年剧情片", note, "走马上任"));
        assert!(matches_query("费德里科·费里尼合集", "#八部半 #阿玛柯德", "八部半"));
        assert!(!matches_query("【安卓软件】某播放器", "热门国漫《凡人修仙传》实时更新", "凡人修仙传"));
    }
}
