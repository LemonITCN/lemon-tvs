//! 详情面板（docs/design.md「详情面板」）：标题、网盘与状态、链接卡片、二维码、我的网盘转存、原文、来源。

use crate::util::{self, J};
use crate::{kernel, window::Main};
use gtk::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
pub struct DetailState {
    current: RefCell<Option<String>>,
    /// 每次换资源加一，用来丢弃迟到的异步结果
    gen: Cell<u64>,
    health_box: RefCell<Option<gtk::Box>>,
    check_btn: RefCell<Option<(gtk::Button, gtk::Spinner)>>,
    delivery_area: RefCell<Option<gtk::Box>>,
    delivery_id: RefCell<Option<String>>,
    polling: Cell<bool>,
}

impl DetailState {
    pub fn current(&self) -> Option<String> {
        self.current.borrow().clone()
    }

    pub fn set_checking(&self, id: &str, on: bool) {
        if self.current.borrow().as_deref() != Some(id) {
            return;
        }
        if let Some((b, sp)) = self.check_btn.borrow().as_ref() {
            b.set_sensitive(!on);
            sp.set_visible(on);
            if on {
                sp.start();
            } else {
                sp.stop();
            }
        }
    }
}

pub fn clear(m: &Rc<Main>) {
    let d = &m.detail;
    d.gen.set(d.gen.get() + 1);
    *d.current.borrow_mut() = None;
    *d.health_box.borrow_mut() = None;
    *d.check_btn.borrow_mut() = None;
    *d.delivery_area.borrow_mut() = None;
    *d.delivery_id.borrow_mut() = None;
    util::clear(&m.detail_box);
}

pub fn show(m: &Rc<Main>, r: &Value) {
    let id = r.s("id").to_string();
    if m.detail.current().as_deref() == Some(id.as_str()) {
        return;
    }
    clear(m);
    *m.detail.current.borrow_mut() = Some(id.clone());
    let gen = m.detail.gen.get();
    let b = &m.detail_box;

    // 1. 标题
    let title = util::label(r.s("title"), &["detail-title"]);
    title.set_wrap(true);
    title.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    title.set_selectable(true);
    title.set_can_focus(false);
    b.append(&title);

    // 2. 网盘全称 · 状态 · 检测
    let line = util::hbox(8);
    let pl = gtk::Label::new(None);
    let mut pm = util::provider_markup(r.s("provider"), true);
    if !r.s("size").is_empty() {
        pm.push_str(&format!(" · {}", glib::markup_escape_text(r.s("size"))));
    }
    pl.set_markup(&pm);
    line.append(&pl);
    let hb = util::hbox(0);
    line.append(&hb);
    *m.detail.health_box.borrow_mut() = Some(hb.clone());
    fill_health(&hb, r);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    line.append(&spacer);
    let sp = gtk::Spinner::new();
    sp.set_visible(false);
    line.append(&sp);
    let check = gtk::Button::with_label("检测");
    check.add_css_class("flat");
    let provider = r.s("provider");
    check.set_tooltip_text(Some(if provider == "magnet" { "向公共 Tracker 查询做种人数" } else { "检测分享链接是否还有效" }));
    // ED2K 没法检测
    check.set_visible(provider != "ed2k");
    {
        let w = Rc::downgrade(m);
        let id = id.clone();
        check.connect_clicked(move |_| {
            if let Some(m) = w.upgrade() {
                m.check_resource(&id);
            }
        });
    }
    line.append(&check);
    *m.detail.check_btn.borrow_mut() = Some((check, sp));
    b.append(&line);

    // 3. 链接卡片
    b.append(&link_card(m, r.s("url"), r.s("password"), util::is_download(r), true));

    // 4. 二维码
    let qr = qr_widget();
    b.append(&qr.0);
    {
        let area = qr.1.clone();
        let rows = qr.2.clone();
        kernel::call("qr.encode", json!({"text": r.s("url")}), move |res| {
            if let Ok(v) = res {
                *rows.borrow_mut() = v["rows"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                area.queue_draw();
            }
        });
    }

    // 5. 我的网盘（仅当该网盘已启用并配置）
    let provider = r.s("provider").to_string();
    let drive = m.drives.borrow().as_array().and_then(|a| a.iter().find(|d| d.s("provider") == provider && d.b("active")).cloned());
    if let Some(drive) = drive {
        let card = util::vbox(8);
        card.add_css_class("card");
        card.append(&util::label("我的网盘", &["section-title"]));
        let area = util::vbox(8);
        card.append(&area);
        b.append(&card);
        *m.detail.delivery_area.borrow_mut() = Some(area.clone());
        let dname = drive.s("name").to_string();
        render_transfer_button(m, &area, &id, &dname);
        // 同一资源已有转存记录时直接显示
        let w = Rc::downgrade(m);
        let rid = id.clone();
        kernel::call("delivery.list", json!({"limit": 200}), move |res| {
            let Some(m) = w.upgrade() else { return };
            if m.detail.gen.get() != gen {
                return;
            }
            let found = res.ok().and_then(|v| v.as_array().and_then(|a| a.iter().find(|d| d.s("resource_id") == rid && !d.s("id").starts_with("direct-")).cloned()));
            if let Some(d) = found {
                show_delivery(&m, &d);
            }
        });
    }

    // 6. 原文（默认折叠 6 行）
    let note = r.s("note").trim().to_string();
    if !note.is_empty() {
        let card = util::vbox(6);
        card.append(&util::label("原文", &["section-title"]));
        let nl = util::label(&note, &[]);
        nl.set_wrap(true);
        nl.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        nl.set_selectable(true);
        nl.set_can_focus(false);
        nl.set_lines(6);
        nl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        card.append(&nl);
        if note.lines().count() > 6 || note.chars().count() > 160 {
            let more = gtk::Button::with_label("展开");
            more.add_css_class("flat");
            more.add_css_class("link-btn");
            more.set_halign(gtk::Align::Start);
            let expanded = Rc::new(Cell::new(false));
            more.connect_clicked(move |btn| {
                let e = !expanded.get();
                expanded.set(e);
                if e {
                    nl.set_lines(-1);
                    nl.set_ellipsize(gtk::pango::EllipsizeMode::None);
                    btn.set_label("收起");
                } else {
                    nl.set_lines(6);
                    nl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    btn.set_label("展开");
                }
            });
            card.append(&more);
        }
        b.append(&card);
    }

    // 7. 来源
    let src = r.s("source");
    let surl = r.s("source_url").to_string();
    let sl = util::hbox(6);
    sl.append(&util::label("来源", &["dim"]));
    if surl.is_empty() {
        sl.append(&util::label(&util::source_label(src), &[]));
    } else {
        let lb = gtk::Button::with_label(&util::source_label(src));
        lb.add_css_class("flat");
        lb.add_css_class("link-btn");
        lb.set_tooltip_text(Some(&surl));
        let w = Rc::downgrade(m);
        lb.connect_clicked(move |_| {
            if let Err(e) = util::open_uri(&surl) {
                if let Some(m) = w.upgrade() {
                    m.show_toast(&e);
                }
            }
        });
        sl.append(&lb);
    }
    let upd = util::label(&util::full_time(r.s("updated_at")), &["dim"]);
    upd.set_hexpand(true);
    upd.set_xalign(1.0);
    sl.append(&upd);
    b.append(&sl);

    m.detail_scroller.vadjustment().set_value(0.0);

    // 设置了打开即检测且未检测过（ED2K 不能检测）
    if m.settings_cache.borrow()["check_on_open"].as_bool().unwrap_or(true) && r.s("health_status") == "UNKNOWN" && r.s("provider") != "ed2k" {
        m.check_resource(&id);
    }
}

fn fill_health(hb: &gtk::Box, r: &Value) {
    util::clear(hb);
    if let Some(t) = util::health_tag(r) {
        hb.append(&t);
    }
}

/// 检测结果回来后刷新状态标签（磁力含做种人数）
pub fn update_health(m: &Rc<Main>, r: &Value) {
    if let Some(hb) = m.detail.health_box.borrow().as_ref() {
        fill_health(hb, r);
    }
}

/// 分享地址（下载类为下载地址）+ 提取码 + 复制 / 打开
fn link_card(m: &Rc<Main>, url: &str, password: &str, download: bool, titled: bool) -> gtk::Box {
    let card = util::vbox(8);
    card.add_css_class("card");
    if titled {
        card.append(&util::label(if download { "下载地址" } else { "分享地址" }, &["section-title"]));
    }
    let ul = util::label(url, &["mono"]);
    ul.set_wrap(true);
    ul.set_wrap_mode(gtk::pango::WrapMode::Char);
    ul.set_selectable(true);
    ul.set_can_focus(false);
    card.append(&ul);
    if !password.is_empty() {
        let pr = util::hbox(6);
        pr.append(&util::label("提取码", &["dim"]));
        let pv = util::label(password, &["mono"]);
        pv.set_selectable(true);
        pv.set_can_focus(false);
        pr.append(&pv);
        let cp = gtk::Button::from_icon_name("edit-copy-symbolic");
        cp.add_css_class("flat");
        cp.set_tooltip_text(Some("复制提取码"));
        let w = Rc::downgrade(m);
        let pw = password.to_string();
        cp.connect_clicked(move |b| {
            util::copy(b, &pw);
            if let Some(m) = w.upgrade() {
                m.show_toast("已复制");
            }
        });
        pr.append(&cp);
        card.append(&pr);
    }
    let btns = util::hbox(8);
    let copy = gtk::Button::with_label("复制链接");
    copy.add_css_class("primary");
    copy.set_hexpand(true);
    copy.set_tooltip_text(Some(if download { "复制下载地址" } else { "复制分享地址" }));
    let text = util::link_text(url, password);
    {
        let w = Rc::downgrade(m);
        copy.connect_clicked(move |b| {
            util::copy(b, &text);
            util::flash_button(b, "已复制");
            if let Some(m) = w.upgrade() {
                m.show_toast("已复制");
            }
        });
    }
    let open = gtk::Button::with_label(if download { "用下载工具打开" } else { "打开" });
    // magnet: / ed2k: 交给系统里登记的默认程序
    open.set_tooltip_text(Some(if download { "交给系统默认的下载工具（迅雷、qBittorrent 等）" } else { "在浏览器中打开" }));
    {
        let w = Rc::downgrade(m);
        let u = url.to_string();
        open.connect_clicked(move |_| {
            if let Err(e) = util::open_uri(&u) {
                if let Some(m) = w.upgrade() {
                    m.show_toast(&e);
                }
            }
        });
    }
    btns.append(&copy);
    btns.append(&open);
    card.append(&btns);
    card
}

/// 二维码：160×160，四周 4 格白边，深色模式也是白底黑码
fn qr_widget() -> (gtk::Box, gtk::DrawingArea, Rc<RefCell<Vec<String>>>) {
    let rows: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let area = gtk::DrawingArea::new();
    area.set_content_width(160);
    area.set_content_height(160);
    area.set_halign(gtk::Align::Center);
    let r2 = rows.clone();
    area.set_draw_func(move |_, cr, w, h| {
        let rows = r2.borrow();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, w as f64, h as f64);
        let _ = cr.fill();
        let n = rows.len();
        if n == 0 {
            return;
        }
        let total = (n + 8) as f64;
        let side = (w.min(h)) as f64;
        let cell = side / total;
        let off = cell * 4.0;
        // 关掉抗锯齿，模块之间不出现灰缝
        cr.set_antialias(gtk::cairo::Antialias::None);
        cr.set_source_rgb(0.0, 0.0, 0.0);
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.bytes().enumerate() {
                if c == b'1' {
                    cr.rectangle(off + x as f64 * cell, off + y as f64 * cell, cell, cell);
                }
            }
        }
        let _ = cr.fill();
    });
    let b = util::vbox(0);
    b.set_halign(gtk::Align::Center);
    b.append(&area);
    (b, area, rows)
}

fn render_transfer_button(m: &Rc<Main>, area: &gtk::Box, rid: &str, drive_name: &str) {
    util::clear(area);
    let btn = gtk::Button::with_label(&format!("转存到我的{drive_name}并分享"));
    btn.add_css_class("primary");
    let w = Rc::downgrade(m);
    let rid = rid.to_string();
    let gen = m.detail.gen.get();
    btn.connect_clicked(move |b| {
        let Some(m) = w.upgrade() else { return };
        b.set_sensitive(false);
        let w = Rc::downgrade(&m);
        let b2 = b.downgrade();
        kernel::call("link.get", json!({"id": rid}), move |res| {
            let Some(m) = w.upgrade() else { return };
            if m.detail.gen.get() != gen {
                return;
            }
            match res {
                Ok(d) => show_delivery(&m, &d),
                Err(e) => {
                    if let Some(b) = b2.upgrade() {
                        b.set_sensitive(true);
                    }
                    m.show_toast(&e);
                }
            }
        });
    });
    area.append(&btn);
}

fn show_delivery(m: &Rc<Main>, d: &Value) {
    let Some(area) = m.detail.delivery_area.borrow().clone() else { return };
    *m.detail.delivery_id.borrow_mut() = Some(d.s("id").to_string());
    util::clear(&area);
    match d.s("status") {
        "RUNNING" => {
            let row = util::hbox(8);
            let sp = gtk::Spinner::new();
            sp.start();
            row.append(&sp);
            row.append(&util::label("正在转存并创建分享…", &["dim"]));
            area.append(&row);
            start_polling(m);
        }
        "READY" => {
            m.detail.polling.set(false);
            area.append(&link_card(m, d.s("url"), d.s("password"), false, false));
        }
        _ => {
            m.detail.polling.set(false);
            let msg = if d.s("message").is_empty() { "转存失败" } else { d.s("message") };
            let l = util::label(msg, &["error"]);
            l.set_wrap(true);
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            area.append(&l);
        }
    }
}

/// 转存中：等 delivery.update 事件，同时每 3 秒 delivery.get 兜底
fn start_polling(m: &Rc<Main>) {
    if m.detail.polling.get() {
        return;
    }
    m.detail.polling.set(true);
    let w = Rc::downgrade(m);
    let gen = m.detail.gen.get();
    glib::timeout_add_local(Duration::from_secs(3), move || {
        let Some(m) = w.upgrade() else { return glib::ControlFlow::Break };
        let Some(did) = m.detail.delivery_id.borrow().clone() else {
            m.detail.polling.set(false);
            return glib::ControlFlow::Break;
        };
        if m.detail.gen.get() != gen || !m.detail.polling.get() {
            m.detail.polling.set(false);
            return glib::ControlFlow::Break;
        }
        let w2 = Rc::downgrade(&m);
        kernel::call("delivery.get", json!({"id": did}), move |res| {
            if let (Some(m), Ok(d)) = (w2.upgrade(), res) {
                if m.detail.gen.get() == gen && d.s("status") != "RUNNING" {
                    m.detail.polling.set(false);
                    show_delivery(&m, &d);
                }
            }
        });
        glib::ControlFlow::Continue
    });
}

pub fn on_delivery_event(m: &Rc<Main>, d: &Value) {
    let cur = m.detail.delivery_id.borrow().clone();
    if cur.as_deref() == Some(d.s("id")) {
        if d.s("status") != "RUNNING" {
            m.detail.polling.set(false);
        }
        show_delivery(m, d);
    }
}
