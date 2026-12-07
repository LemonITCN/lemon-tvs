//! 小工具：网盘信息、日期格式、关键词高亮、复制、打开链接。

use gtk::prelude::*;
use gtk::{gio, glib};
use serde_json::Value;

pub trait J {
    fn s(&self, k: &str) -> &str;
    fn b(&self, k: &str) -> bool;
    fn n(&self, k: &str) -> i64;
}

impl J for Value {
    fn s(&self, k: &str) -> &str {
        self[k].as_str().unwrap_or("")
    }
    fn b(&self, k: &str) -> bool {
        self[k].as_bool().unwrap_or(false)
    }
    fn n(&self, k: &str) -> i64 {
        self[k].as_i64().unwrap_or(0)
    }
}

/// (短名, 全称, 颜色)
pub fn provider(id: &str) -> (String, String, String) {
    match lemon_tvs_core::links::provider(id) {
        Some(p) => (p.name.to_string(), p.full_name.to_string(), p.color.to_string()),
        None => (id.to_string(), id.to_string(), "#888888".to_string()),
    }
}

/// 网盘彩色小圆点 + 名称（Pango 标记）
pub fn provider_markup(id: &str, full: bool) -> String {
    let (name, full_name, color) = provider(id);
    format!("<span foreground=\"{color}\">●</span> {}", glib::markup_escape_text(if full { &full_name } else { &name }))
}

/// `tg:xxx` → `@xxx`，`local` → 本地索引
pub fn source_label(source: &str) -> String {
    if let Some(c) = source.strip_prefix("tg:") {
        format!("@{c}")
    } else if let Some(c) = source.strip_prefix("site:") {
        c.to_string()
    } else if source == "local" {
        "本地索引".into()
    } else {
        source.to_string()
    }
}

/// 今年 `MM-dd`，往年 `yyyy-MM-dd`
pub fn short_date(iso: &str) -> String {
    let Ok(dt) = glib::DateTime::from_iso8601(iso, None) else {
        return iso.chars().take(10).collect();
    };
    let dt = dt.to_local().unwrap_or(dt);
    let now = glib::DateTime::now_local().ok();
    let fmt = if now.map(|n| n.year()) == Some(dt.year()) { "%m-%d" } else { "%Y-%m-%d" };
    dt.format(fmt).map(|s| s.to_string()).unwrap_or_default()
}

/// 完整时间 `yyyy-MM-dd HH:mm`
pub fn full_time(iso: &str) -> String {
    let Ok(dt) = glib::DateTime::from_iso8601(iso, None) else {
        return iso.to_string();
    };
    let dt = dt.to_local().unwrap_or(dt);
    dt.format("%Y-%m-%d %H:%M").map(|s| s.to_string()).unwrap_or_default()
}

/// 标题里的关键词高亮（不区分大小写）；返回 Pango 标记
pub fn highlight(text: &str, query: &str, fg: &str, bg: &str) -> String {
    let words: Vec<Vec<char>> = query.split_whitespace().map(|w| w.chars().flat_map(char::to_lowercase).collect()).filter(|w: &Vec<char>| !w.is_empty()).collect();
    let chars: Vec<char> = text.chars().collect();
    if words.is_empty() {
        return glib::markup_escape_text(text).to_string();
    }
    // 小写后逐字比较（个别字符小写后变多个字符时按首字符比较，足够用于高亮）
    let lower: Vec<char> = chars.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let mut mark = vec![false; chars.len()];
    for w in &words {
        if w.len() > lower.len() {
            continue;
        }
        let mut i = 0;
        while i + w.len() <= lower.len() {
            if lower[i..i + w.len()] == w[..] {
                for m in mark.iter_mut().skip(i).take(w.len()) {
                    *m = true;
                }
                i += w.len();
            } else {
                i += 1;
            }
        }
    }
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let on = mark[i];
        let mut j = i;
        while j < chars.len() && mark[j] == on {
            j += 1;
        }
        let seg: String = chars[i..j].iter().collect();
        let esc = glib::markup_escape_text(&seg);
        if on {
            out.push_str(&format!("<span foreground=\"{fg}\" background=\"{bg}\">{esc}</span>"));
        } else {
            out.push_str(&esc);
        }
        i = j;
    }
    out
}

/// 复制用的文字：只要完整地址（支持的网盘内核已把提取码写进地址），粘到浏览器直接能打开
pub fn link_text(url: &str, _password: &str) -> String {
    url.to_string()
}

pub fn copy(w: &impl IsA<gtk::Widget>, text: &str) {
    w.as_ref().clipboard().set_text(text);
}

/// 系统默认程序打开链接（GTK 4.6 没有 UriLauncher）
pub fn open_uri(uri: &str) -> Result<(), String> {
    gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).map_err(|e| format!("打不开：{e}"))
}

pub fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

/// 「下载」分区的筛选键（不是网盘 id）
pub const DOWNLOAD_KEY: &str = "@download";

/// 磁力 / ED2K：放在「下载」分区
pub fn is_download_provider(provider: &str) -> bool {
    matches!(provider, "magnet" | "ed2k")
}

pub fn is_download(r: &Value) -> bool {
    is_download_provider(r.s("provider"))
}

/// 磁力做种人数（没查到为 None）
pub fn seeders(r: &Value) -> Option<i64> {
    r["seeders"].as_i64()
}

/// 状态标签文字用：磁力显示做种人数
pub fn swarm_text(r: &Value) -> Option<String> {
    if r.s("provider") != "magnet" {
        return None;
    }
    if r.s("health_status") == "INVALID" {
        return Some("无人做种".into());
    }
    seeders(r).map(|s| format!("做种 {s}"))
}

/// 状态标签的文字与颜色类：有效=绿、失效=红，磁力换成做种人数；不显示返回 None
pub fn health_tag_info(r: &Value) -> Option<(String, &'static str)> {
    let class = match r.s("health_status") {
        "VALID" => "tag-valid",
        "INVALID" => "tag-invalid",
        _ => "",
    };
    if let Some(t) = swarm_text(r) {
        return Some((t, class));
    }
    match class {
        "tag-valid" => Some(("有效".into(), class)),
        "tag-invalid" => Some(("失效".into(), class)),
        _ => None,
    }
}

/// 状态标签控件；不显示返回 None
pub fn health_tag(r: &Value) -> Option<gtk::Label> {
    let (text, class) = health_tag_info(r)?;
    let l = gtk::Label::new(Some(&text));
    l.add_css_class("tag");
    if !class.is_empty() {
        l.add_css_class(class);
    }
    l.set_valign(gtk::Align::Center);
    Some(l)
}

pub fn hbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

pub fn vbox(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}

/// 按钮上短暂显示「已复制」（1.5 秒）
pub fn flash_button(b: &gtk::Button, text: &str) {
    let old = b.label().map(|s| s.to_string());
    let Some(old) = old else { return };
    if old == text {
        return;
    }
    b.set_label(text);
    let b = b.downgrade();
    glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
        if let Some(b) = b.upgrade() {
            b.set_label(&old);
        }
    });
}

/// 确认框（模态）；确定后调用 ok
pub fn confirm(parent: &impl IsA<gtk::Window>, text: &str, ok_label: &str, ok: impl Fn() + 'static) {
    let d = gtk::MessageDialog::new(Some(parent), gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT, gtk::MessageType::Question, gtk::ButtonsType::None, text);
    d.add_button("取消", gtk::ResponseType::Cancel);
    d.add_button(ok_label, gtk::ResponseType::Accept);
    d.set_default_response(gtk::ResponseType::Cancel);
    d.connect_response(move |d, r| {
        if r == gtk::ResponseType::Accept {
            ok();
        }
        d.close();
    });
    d.present();
}
