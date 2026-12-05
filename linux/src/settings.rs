//! 设置窗口（docs/design.md「设置窗口」）：680×540，左侧 StackSidebar 七页。改动即时保存（失焦或回车），出错就地红字。

use crate::util::{self, J};
use crate::{assets, kernel, window::Main};
use gtk::prelude::*;
use gtk::glib;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const PAGES: [(&str, &str); 7] = [("general", "通用"), ("network", "网络"), ("channels", "频道"), ("drives", "我的网盘"), ("mcp", "MCP"), ("update", "更新"), ("about", "关于")];

pub struct SettingsWindow {
    pub win: gtk::Window,
    pub stack: gtk::Stack,
    mcp: Rc<McpPage>,
    update: Rc<UpdatePage>,
}

impl SettingsWindow {
    pub fn on_mcp_status(&self, s: &Value) {
        self.mcp.apply(s);
    }

    pub fn on_update_status(&self, s: &Value) {
        self.update.apply(s);
    }
}

/// 打开（或提到前面）设置窗口，可指定页
pub fn open(m: &Rc<Main>, page: Option<&str>) {
    if m.settings_win.borrow().is_none() {
        let sw = build(m);
        *m.settings_win.borrow_mut() = Some(sw);
    }
    let b = m.settings_win.borrow();
    let sw = b.as_ref().unwrap();
    if let Some(p) = page {
        sw.stack.set_visible_child_name(p);
    }
    sw.win.present();
}

fn build(m: &Rc<Main>) -> SettingsWindow {
    let win = gtk::Window::new();
    win.set_title(Some("设置"));
    win.add_css_class("ltv-settings");
    win.set_default_size(680, 540);
    win.set_transient_for(Some(&m.win));
    win.set_destroy_with_parent(true);
    win.set_hide_on_close(true);
    let header = gtk::HeaderBar::new();
    win.set_titlebar(Some(&header));

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::None);
    stack.set_hexpand(true);
    let sidebar = gtk::StackSidebar::new();
    sidebar.set_stack(&stack);
    sidebar.set_size_request(150, -1);

    let wm = Rc::downgrade(m);
    let mcp = Rc::new(McpPage::default());
    let update = Rc::new(UpdatePage::default());
    for (name, title) in PAGES {
        let page = util::vbox(12);
        page.add_css_class("settings-page");
        page.append(&util::label(title, &["page-title"]));
        let err = util::label("", &["error"]);
        err.set_wrap(true);
        err.set_visible(false);
        let ctx = Ctx { m: wm.clone(), err: err.clone(), win: win.clone() };
        match name {
            "general" => general(&page, &ctx),
            "network" => network(&page, &ctx),
            "channels" => channels(&page, &ctx),
            "drives" => drives(&page, &ctx),
            "mcp" => mcp.build(&page, &ctx),
            "update" => update.build(&page, &ctx),
            _ => about(&page, &ctx),
        }
        page.append(&err);
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_child(Some(&page));
        stack.add_titled(&scroll, Some(name), title);
    }
    let body = util::hbox(0);
    body.append(&sidebar);
    body.append(&stack);
    win.set_child(Some(&body));
    SettingsWindow { win, stack, mcp, update }
}

#[derive(Clone)]
struct Ctx {
    m: Weak<Main>,
    err: gtk::Label,
    win: gtk::Window,
}

impl Ctx {
    fn error(&self, e: Option<&str>) {
        match e {
            Some(e) => {
                self.err.set_text(e);
                self.err.set_visible(true);
            }
            None => self.err.set_visible(false),
        }
    }

    /// 调内核；失败就地显示红字，成功清掉红字再回调
    fn call(&self, method: &str, p: Value, ok: impl FnOnce(Value) + 'static) {
        let c = self.clone();
        kernel::call(method, p, move |r| match r {
            Ok(v) => {
                c.error(None);
                ok(v);
            }
            Err(e) => c.error(Some(&e)),
        });
    }

    fn main(&self) -> Option<Rc<Main>> {
        self.m.upgrade()
    }
}

fn row(label: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box {
    let r = util::hbox(12);
    let l = util::label(label, &[]);
    l.set_hexpand(true);
    r.append(&l);
    r.append(w);
    r
}

/// 失焦或回车时调用 f
fn on_commit(e: &impl IsA<gtk::Widget>, f: impl Fn() + 'static) {
    let f = Rc::new(f);
    let fc = gtk::EventControllerFocus::new();
    let f1 = f.clone();
    fc.connect_leave(move |_| f1());
    e.add_controller(fc);
    if let Some(en) = e.dynamic_cast_ref::<gtk::Entry>() {
        en.connect_activate(move |_| f());
    } else if let Some(pe) = e.dynamic_cast_ref::<gtk::PasswordEntry>() {
        pe.connect_activate(move |_| f());
    }
}

// ---------- 1. 通用 ----------
fn general(page: &gtk::Box, c: &Ctx) {
    let limit = gtk::SpinButton::with_range(20.0, 2000.0, 10.0);
    limit.set_digits(0);
    let check = gtk::Switch::new();
    check.set_valign(gtk::Align::Center);
    page.append(&row("每次搜索最多显示", &limit));
    page.append(&row("打开资源时自动检测有效性", &check));
    let loading = Rc::new(Cell::new(true));
    {
        let (limit, check, loading) = (limit.clone(), check.clone(), loading.clone());
        c.call("settings.get", json!({}), move |v| {
            limit.set_value(v.n("result_limit") as f64);
            check.set_active(v.b("check_on_open"));
            loading.set(false);
        });
    }
    {
        let c2 = c.clone();
        let loading = loading.clone();
        let l2 = limit.clone();
        let save = move || {
            if loading.get() {
                return;
            }
            let c3 = c2.clone();
            c2.call("settings.set", json!({"result_limit": l2.value() as u64}), move |_| {
                if let Some(m) = c3.main() {
                    m.refresh_settings();
                }
            });
        };
        let save = Rc::new(save);
        let s1 = save.clone();
        limit.connect_value_changed(move |_| s1());
        on_commit(&limit, move || save());
    }
    {
        let c2 = c.clone();
        let loading = loading.clone();
        check.connect_active_notify(move |s| {
            if loading.get() {
                return;
            }
            let c3 = c2.clone();
            c2.call("settings.set", json!({"check_on_open": s.is_active()}), move |_| {
                if let Some(m) = c3.main() {
                    m.refresh_settings();
                }
            });
        });
    }
    page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let hist = gtk::Button::with_label("清除");
    {
        let c2 = c.clone();
        hist.connect_clicked(move |b| {
            let b = b.clone();
            let c3 = c2.clone();
            c2.call("history.clear", json!({}), move |_| {
                util::flash_button(&b, "已清除");
                if let Some(m) = c3.main() {
                    m.load_recent();
                }
            });
        });
    }
    page.append(&row("搜索历史", &hist));
    let stats = util::label("本地索引：…", &[]);
    stats.set_hexpand(true);
    let clear = gtk::Button::with_label("清空索引");
    let ir = util::hbox(12);
    ir.append(&stats);
    ir.append(&clear);
    page.append(&ir);
    let refresh: Rc<dyn Fn()> = {
        let c2 = c.clone();
        let stats = stats.clone();
        Rc::new(move || {
            let stats = stats.clone();
            c2.call("index.stats", json!({}), move |v| stats.set_text(&format!("本地索引：共 {} 条", v.n("total"))));
        })
    };
    refresh();
    {
        let c2 = c.clone();
        clear.connect_clicked(move |_| {
            let c3 = c2.clone();
            let refresh = refresh.clone();
            util::confirm(&c2.win, "清空本地索引？已搜到并保存的资源会全部删除。", "清空", move || {
                let refresh = refresh.clone();
                c3.call("index.clear", json!({}), move |_| refresh());
            });
        });
    }
}

// ---------- 2. 网络 ----------
fn network(page: &gtk::Box, c: &Ctx) {
    page.append(&util::label("代理", &["section-title"]));
    let sys = gtk::CheckButton::with_label("跟随系统");
    let none = gtk::CheckButton::with_label("不使用代理");
    let custom = gtk::CheckButton::with_label("自定义");
    none.set_group(Some(&sys));
    custom.set_group(Some(&sys));
    page.append(&sys);
    page.append(&none);
    page.append(&custom);
    let url = gtk::Entry::new();
    url.set_placeholder_text(Some("http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"));
    url.set_margin_start(26);
    url.set_visible(false);
    page.append(&url);
    let sys_l = util::label("系统代理：…", &["dim"]);
    let eff_l = util::label("当前生效：…", &["dim"]);
    page.append(&sys_l);
    page.append(&eff_l);
    let loading = Rc::new(Cell::new(true));
    let apply: Rc<dyn Fn(&Value)> = {
        let (sys, none, custom, url, sys_l, eff_l) = (sys.clone(), none.clone(), custom.clone(), url.clone(), sys_l.clone(), eff_l.clone());
        Rc::new(move |v: &Value| {
            match v.s("proxy_mode") {
                "none" => none.set_active(true),
                "custom" => custom.set_active(true),
                _ => sys.set_active(true),
            }
            url.set_visible(v.s("proxy_mode") == "custom");
            if !url.has_focus() {
                url.set_text(v.s("proxy_url"));
            }
            let sp = v["system_proxy"].as_str().filter(|s| !s.is_empty()).unwrap_or("无");
            sys_l.set_text(&format!("系统代理：{sp}"));
            let ep = v["effective_proxy"].as_str().filter(|s| !s.is_empty()).unwrap_or("直连");
            eff_l.set_text(&format!("当前生效：{ep}"));
        })
    };
    {
        let apply = apply.clone();
        let loading = loading.clone();
        c.call("settings.get", json!({}), move |v| {
            apply(&v);
            loading.set(false);
        });
    }
    let set_mode = {
        let c = c.clone();
        let apply = apply.clone();
        let loading = loading.clone();
        let url = url.clone();
        Rc::new(move |mode: &str| {
            if loading.get() {
                return;
            }
            url.set_visible(mode == "custom");
            let apply = apply.clone();
            let c3 = c.clone();
            let loading = loading.clone();
            let mut p = json!({"proxy_mode": mode});
            if mode == "custom" {
                p["proxy_url"] = json!(url.text().trim());
            }
            loading.set(true);
            let l2 = loading.clone();
            c.call("settings.set", p, move |v| {
                apply(&v);
                l2.set(false);
                if let Some(m) = c3.main() {
                    m.refresh_settings();
                }
            });
            // 失败时也要恢复
            let l3 = loading.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || l3.set(false));
        })
    };
    for (btn, mode) in [(sys.clone(), "system"), (none.clone(), "none"), (custom.clone(), "custom")] {
        let set_mode = set_mode.clone();
        btn.connect_toggled(move |b| {
            if b.is_active() {
                set_mode(mode);
            }
        });
    }
    {
        let set_mode = set_mode.clone();
        let custom = custom.clone();
        on_commit(&url, move || {
            if custom.is_active() {
                set_mode("custom");
            }
        });
    }
    page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let test = gtk::Button::with_label("测试连接");
    test.set_tooltip_text(Some("用第一个启用的频道试一次"));
    let sp = gtk::Spinner::new();
    let res = util::label("", &[]);
    res.set_wrap(true);
    res.set_hexpand(true);
    let tr = util::hbox(10);
    tr.append(&test);
    tr.append(&sp);
    tr.append(&res);
    page.append(&tr);
    let c2 = c.clone();
    test.connect_clicked(move |b| {
        b.set_sensitive(false);
        sp.start();
        res.set_text("");
        res.remove_css_class("error");
        res.remove_css_class("accent");
        let (b, sp, res) = (b.clone(), sp.clone(), res.clone());
        c2.call("channels.list", json!({}), move |v| {
            let first = v.as_array().and_then(|a| a.iter().find(|x| x.b("enabled")).map(|x| x.s("id").to_string()));
            let Some(id) = first else {
                b.set_sensitive(true);
                sp.stop();
                res.set_text("没有启用的频道");
                res.add_css_class("error");
                return;
            };
            let (b2, sp2, res2) = (b.clone(), sp.clone(), res.clone());
            let idc = id.clone();
            kernel::call("channels.test", json!({"id": id}), move |r| {
                b2.set_sensitive(true);
                sp2.stop();
                match r {
                    Ok(v) if v.b("ok") => {
                        res2.set_text(&format!("连接正常：@{idc} 返回 {} 条资源", v.n("resources")));
                        res2.add_css_class("accent");
                    }
                    Ok(v) => {
                        res2.set_text(&format!("@{idc}：{}", v.s("error")));
                        res2.add_css_class("error");
                    }
                    Err(e) => {
                        res2.set_text(&e);
                        res2.add_css_class("error");
                    }
                }
            });
        });
    });
}

// ---------- 3. 频道 ----------
fn channels(page: &gtk::Box, c: &Ctx) {
    let list = gtk::ListBox::new();
    list.add_css_class("channels");
    list.set_selection_mode(gtk::SelectionMode::Single);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_min_content_height(220);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&list));
    let header = util::hbox(10);
    for (t, w, exp) in [("启用", 40, false), ("频道", 0, true), ("已索引", 70, false), ("上次结果", 150, false)] {
        let l = util::label(t, &["dim"]);
        l.set_size_request(w, -1);
        l.set_hexpand(exp);
        header.append(&l);
    }
    header.set_margin_start(10);
    header.set_margin_end(10);
    page.append(&header);
    page.append(&scroll);
    let ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let fill_fn: Rc<dyn Fn(&Value)> = {
        let list = list.clone();
        let ids = ids.clone();
        let c = c.clone();
        Rc::new(move |v: &Value| {
            while let Some(ch) = list.first_child() {
                list.remove(&ch);
            }
            ids.borrow_mut().clear();
            for ch in v.as_array().cloned().unwrap_or_default() {
                let id = ch.s("id").to_string();
                ids.borrow_mut().push(id.clone());
                let r = util::hbox(10);
                let en = gtk::CheckButton::new();
                en.set_active(ch.b("enabled"));
                en.set_size_request(40, -1);
                {
                    let c = c.clone();
                    let id = id.clone();
                    en.connect_toggled(move |b| {
                        c.call("channels.set_enabled", json!({"id": id, "enabled": b.is_active()}), |_| {});
                    });
                }
                r.append(&en);
                let name = if ch.s("name").is_empty() || ch.s("name") == id { format!("@{id}") } else { format!("{} (@{id})", ch.s("name")) };
                let nl = util::label(&name, &[]);
                nl.set_hexpand(true);
                nl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                r.append(&nl);
                let cnt = util::label(&ch.n("resource_count").to_string(), &[]);
                cnt.set_size_request(70, -1);
                r.append(&cnt);
                let last = match ch["last_error"].as_str().filter(|s| !s.is_empty()) {
                    Some(e) => {
                        let l = util::label(e, &["error"]);
                        l.set_tooltip_text(Some(e));
                        l
                    }
                    None => util::label(&ch["last_synced"].as_str().map(util::full_time).unwrap_or_else(|| "—".into()), &["dim"]),
                };
                last.set_size_request(150, -1);
                last.set_max_width_chars(18);
                last.set_ellipsize(gtk::pango::EllipsizeMode::End);
                r.append(&last);
                list.append(&r);
            }
            list.unselect_all();
        })
    };
    {
        let f = fill_fn.clone();
        c.call("channels.list", json!({}), move |v| f(&v));
    }
    // 添加
    let add_row = util::hbox(8);
    let input = gtk::Entry::new();
    input.set_placeholder_text(Some("频道名或 t.me 链接"));
    input.set_hexpand(true);
    let add = gtk::Button::with_label("添加");
    add_row.append(&input);
    add_row.append(&add);
    page.append(&add_row);
    {
        let c = c.clone();
        let f = fill_fn.clone();
        let input2 = input.clone();
        let do_add = Rc::new(move || {
            let t = input2.text().trim().to_string();
            if t.is_empty() {
                return;
            }
            let f = f.clone();
            let input3 = input2.clone();
            c.call("channels.add", json!({"id": t}), move |v| {
                input3.set_text("");
                f(&v);
            });
        });
        let d2 = do_add.clone();
        add.connect_clicked(move |_| d2());
        input.connect_activate(move |_| do_add());
    }
    // 删除 / 测试 / 恢复默认
    let ops = util::hbox(8);
    let del = gtk::Button::with_label("删除");
    let test = gtk::Button::with_label("测试");
    let res = util::label("", &[]);
    res.set_hexpand(true);
    res.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let reset = gtk::Button::with_label("恢复默认");
    del.set_sensitive(false);
    test.set_sensitive(false);
    ops.append(&del);
    ops.append(&test);
    ops.append(&res);
    ops.append(&reset);
    page.append(&ops);
    {
        let (del, test) = (del.clone(), test.clone());
        list.connect_row_selected(move |_, r| {
            del.set_sensitive(r.is_some());
            test.set_sensitive(r.is_some());
        });
    }
    let selected = {
        let list = list.clone();
        let ids = ids.clone();
        move || list.selected_row().and_then(|r| ids.borrow().get(r.index() as usize).cloned())
    };
    {
        let c = c.clone();
        let f = fill_fn.clone();
        let selected = selected.clone();
        del.connect_clicked(move |_| {
            if let Some(id) = selected() {
                let f = f.clone();
                c.call("channels.remove", json!({"id": id}), move |v| f(&v));
            }
        });
    }
    {
        let c = c.clone();
        let res = res.clone();
        let f = fill_fn.clone();
        test.connect_clicked(move |b| {
            let Some(id) = selected() else { return };
            b.set_sensitive(false);
            res.set_text("测试中…");
            res.remove_css_class("error");
            res.remove_css_class("accent");
            let (b, res, f, c2) = (b.clone(), res.clone(), f.clone(), c.clone());
            c.call("channels.test", json!({"id": id}), move |v| {
                b.set_sensitive(true);
                if v.b("ok") {
                    res.set_text(&format!("可用，返回 {} 条资源", v.n("resources")));
                    res.add_css_class("accent");
                } else {
                    res.set_text(v.s("error"));
                    res.set_tooltip_text(Some(v.s("error")));
                    res.add_css_class("error");
                }
                c2.call("channels.list", json!({}), move |v| f(&v));
            });
        });
    }
    {
        let c = c.clone();
        let f = fill_fn.clone();
        reset.connect_clicked(move |_| {
            let c2 = c.clone();
            let f = f.clone();
            util::confirm(&c.win, "恢复默认频道？自己添加的频道会被移除。", "恢复默认", move || {
                let f = f.clone();
                c2.call("channels.reset", json!({}), move |v| f(&v));
            });
        });
    }
}

// ---------- 4. 我的网盘 ----------
fn field_label(key: &str) -> &'static str {
    match key {
        "cookie" => "Cookie",
        "client_id" => "Client ID",
        "device_id" => "Device ID",
        "refresh_token" => "Refresh Token",
        _ => "凭据",
    }
}

fn drives(page: &gtk::Box, c: &Ctx) {
    let tip = util::label("配置并启用后，「获取链接」会先转存到自己的网盘再分享。", &["dim"]);
    tip.set_wrap(true);
    page.append(&tip);
    let holder = util::vbox(12);
    page.append(&holder);
    let c2 = c.clone();
    c.call("drives.list", json!({}), move |v| {
        for d in v.as_array().cloned().unwrap_or_default() {
            holder.append(&drive_card(&c2, &d));
        }
    });
}

fn drive_card(c: &Ctx, d: &Value) -> gtk::Box {
    let provider = d.s("provider").to_string();
    let card = util::vbox(8);
    card.add_css_class("card");
    let head = util::hbox(8);
    let name = gtk::Label::new(None);
    name.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(d.s("name"))));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    head.append(&name);
    let state = util::label("", &["dim"]);
    head.append(&state);
    let en = gtk::Switch::new();
    en.set_active(d.b("enabled"));
    en.set_valign(gtk::Align::Center);
    en.set_tooltip_text(Some("启用"));
    head.append(&en);
    card.append(&head);
    let set_state = {
        let state = state.clone();
        move |d: &Value| {
            state.set_text(if d.b("active") {
                "已启用"
            } else if d.b("configured") {
                "已配置，未启用"
            } else {
                "未配置"
            });
        }
    };
    set_state(d);
    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);
    let mut entries: Vec<(String, gtk::PasswordEntry)> = vec![];
    let mut rown = 0;
    for f in d["fields"].as_array().cloned().unwrap_or_default() {
        let key = f.s("key").to_string();
        grid.attach(&util::label(field_label(&key), &[]), 0, rown, 1, 1);
        let e = gtk::PasswordEntry::new();
        e.set_show_peek_icon(true);
        e.set_hexpand(true);
        if f.b("set") {
            e.set_property("placeholder-text", "已保存，留空不修改");
        }
        grid.attach(&e, 1, rown, 1, 1);
        entries.push((key, e));
        rown += 1;
    }
    grid.attach(&util::label("目标目录", &[]), 0, rown, 1, 1);
    let folder = gtk::Entry::new();
    folder.set_hexpand(true);
    folder.set_text(d.s("folder"));
    folder.set_placeholder_text(Some(d.s("folder_hint")));
    grid.attach(&folder, 1, rown, 1, 1);
    card.append(&grid);
    let ops = util::hbox(8);
    let save = gtk::Button::with_label("保存");
    save.add_css_class("primary");
    let test = gtk::Button::with_label("测试");
    let res = util::label("", &[]);
    res.set_wrap(true);
    res.set_hexpand(true);
    ops.append(&save);
    ops.append(&test);
    ops.append(&res);
    card.append(&ops);

    let entries = Rc::new(entries);
    let after_change = {
        let c = c.clone();
        let provider = provider.clone();
        let set_state = Rc::new(set_state);
        let entries = entries.clone();
        move |v: &Value| {
            if let Some(d) = v.as_array().and_then(|a| a.iter().find(|x| x.s("provider") == provider)) {
                set_state(d);
                for f in d["fields"].as_array().cloned().unwrap_or_default() {
                    if let Some((_, e)) = entries.iter().find(|(k, _)| k == f.s("key")) {
                        e.set_property("placeholder-text", if f.b("set") { "已保存，留空不修改" } else { "" });
                    }
                }
            }
            if let Some(m) = c.main() {
                m.refresh_drives();
            }
        }
    };
    let after_change = Rc::new(after_change);
    {
        let c = c.clone();
        let provider = provider.clone();
        let ac = after_change.clone();
        en.connect_active_notify(move |s| {
            let ac = ac.clone();
            c.call("drives.set", json!({"provider": provider, "enabled": s.is_active()}), move |v| ac(&v));
        });
    }
    {
        let c = c.clone();
        let provider = provider.clone();
        let ac = after_change.clone();
        let entries = entries.clone();
        let folder = folder.clone();
        save.connect_clicked(move |b| {
            let mut p = json!({"provider": provider, "folder": folder.text().trim()});
            for (k, e) in entries.iter() {
                let t = e.text().trim().to_string();
                if !t.is_empty() {
                    p[k] = json!(t);
                }
            }
            let ac = ac.clone();
            let (b, entries) = (b.clone(), entries.clone());
            c.call("drives.set", p, move |v| {
                for (_, e) in entries.iter() {
                    e.set_text("");
                }
                util::flash_button(&b, "已保存");
                ac(&v);
            });
        });
    }
    {
        let provider = provider.clone();
        test.connect_clicked(move |b| {
            b.set_sensitive(false);
            res.set_text("测试中…");
            res.remove_css_class("error");
            res.remove_css_class("accent");
            let (b, res) = (b.clone(), res.clone());
            kernel::call("drives.test", json!({"provider": provider}), move |r| {
                b.set_sensitive(true);
                match r {
                    Ok(v) => {
                        let acc = v.s("account");
                        res.set_text(&if acc.is_empty() { "可用".to_string() } else { format!("可用：{acc}") });
                        res.add_css_class("accent");
                    }
                    Err(e) => {
                        res.set_text(&e);
                        res.add_css_class("error");
                    }
                }
            });
        });
    }
    card
}

// ---------- 5. MCP ----------
#[derive(Default)]
struct McpPage {
    stdio: RefCell<Option<gtk::Label>>,
    switch: RefCell<Option<gtk::Switch>>,
    port: RefCell<Option<gtk::SpinButton>>,
    url: RefCell<Option<gtk::Label>>,
    token: RefCell<Option<gtk::Label>>,
    status: RefCell<Option<Value>>,
    shown: Cell<bool>,
    applying: Cell<bool>,
}

impl McpPage {
    fn build(self: &Rc<Self>, page: &gtk::Box, c: &Ctx) {
        page.append(&util::label("本机程序（stdio）", &["section-title"]));
        let stdio = util::label("…", &["mono"]);
        stdio.set_selectable(true);
        stdio.set_can_focus(false);
        stdio.set_wrap(true);
        stdio.set_wrap_mode(gtk::pango::WrapMode::Char);
        page.append(&stdio);
        let copy1 = gtk::Button::with_label("复制配置");
        copy1.set_halign(gtk::Align::Start);
        copy1.set_tooltip_text(Some("复制给 AI 客户端用的 stdio 配置"));
        page.append(&copy1);
        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        page.append(&util::label("HTTP 服务", &["section-title"]));
        let sw = gtk::Switch::new();
        sw.set_valign(gtk::Align::Center);
        page.append(&row("开启 HTTP 服务", &sw));
        let port = gtk::SpinButton::with_range(1024.0, 65535.0, 1.0);
        port.set_digits(0);
        port.set_value(17321.0);
        port.set_tooltip_text(Some("修改后重新开启服务生效"));
        page.append(&row("端口", &port));
        let url = util::label("—", &["mono"]);
        url.set_selectable(true);
        url.set_can_focus(false);
        page.append(&row("地址", &url));
        let tr = util::hbox(6);
        let tl = util::label("令牌", &[]);
        tl.set_hexpand(true);
        tr.append(&tl);
        let token = util::label("—", &["mono"]);
        token.set_selectable(true);
        token.set_can_focus(false);
        tr.append(&token);
        let show = gtk::Button::from_icon_name("view-reveal-symbolic");
        show.add_css_class("flat");
        show.set_tooltip_text(Some("显示 / 隐藏令牌"));
        let copyt = gtk::Button::from_icon_name("edit-copy-symbolic");
        copyt.add_css_class("flat");
        copyt.set_tooltip_text(Some("复制令牌"));
        let reset = gtk::Button::from_icon_name("view-refresh-symbolic");
        reset.add_css_class("flat");
        reset.set_tooltip_text(Some("重置令牌（旧令牌立即失效）"));
        tr.append(&show);
        tr.append(&copyt);
        tr.append(&reset);
        page.append(&tr);
        let copy2 = gtk::Button::with_label("复制配置");
        copy2.set_halign(gtk::Align::Start);
        copy2.set_tooltip_text(Some("复制给 AI 客户端用的 HTTP 配置"));
        page.append(&copy2);

        *self.stdio.borrow_mut() = Some(stdio);
        *self.switch.borrow_mut() = Some(sw.clone());
        *self.port.borrow_mut() = Some(port.clone());
        *self.url.borrow_mut() = Some(url);
        *self.token.borrow_mut() = Some(token);

        let me = Rc::downgrade(self);
        {
            let me = me.clone();
            c.call("mcp.status", json!({}), move |v| {
                if let Some(p) = me.upgrade() {
                    p.apply(&v);
                }
            });
        }
        {
            let me = me.clone();
            copy1.connect_clicked(move |b| {
                let Some(p) = me.upgrade() else { return };
                let cmd = p.status.borrow().as_ref().map(|s| s.s("stdio_command").to_string()).unwrap_or_default();
                let cfg = json!({"mcpServers": {"lemon-tvs": {"command": cmd, "args": ["mcp"]}}});
                util::copy(b, &serde_json::to_string_pretty(&cfg).unwrap_or_default());
                util::flash_button(b, "已复制");
            });
        }
        {
            let me = me.clone();
            copy2.connect_clicked(move |b| {
                let Some(p) = me.upgrade() else { return };
                let s = p.status.borrow().clone().unwrap_or(Value::Null);
                let cfg = json!({"mcpServers": {"lemon-tvs": {"type": "http", "url": s.s("url"), "headers": {"Authorization": format!("Bearer {}", s.s("token"))}}}});
                util::copy(b, &serde_json::to_string_pretty(&cfg).unwrap_or_default());
                util::flash_button(b, "已复制");
            });
        }
        {
            let me = me.clone();
            show.connect_clicked(move |_| {
                if let Some(p) = me.upgrade() {
                    p.shown.set(!p.shown.get());
                    let s = p.status.borrow().clone();
                    if let Some(s) = s {
                        p.apply(&s);
                    }
                }
            });
        }
        {
            let me = me.clone();
            copyt.connect_clicked(move |b| {
                if let Some(p) = me.upgrade() {
                    let t = p.status.borrow().as_ref().map(|s| s.s("token").to_string()).unwrap_or_default();
                    util::copy(b, &t);
                }
            });
        }
        {
            let me = me.clone();
            let c2 = c.clone();
            reset.connect_clicked(move |_| {
                let me = me.clone();
                let c3 = c2.clone();
                util::confirm(&c2.win, "重置 MCP 令牌？已配置的 AI 客户端需要换成新令牌。", "重置", move || {
                    let me = me.clone();
                    c3.call("mcp.reset_token", json!({}), move |v| {
                        if let Some(p) = me.upgrade() {
                            p.apply(&v);
                        }
                    });
                });
            });
        }
        {
            let me = me.clone();
            let c2 = c.clone();
            sw.connect_active_notify(move |s| {
                let Some(p) = me.upgrade() else { return };
                if p.applying.get() {
                    return;
                }
                let (method, params) = if s.is_active() { ("mcp.start", json!({"port": p.port.borrow().as_ref().map(|x| x.value() as u64).unwrap_or(17321)})) } else { ("mcp.stop", json!({})) };
                let me2 = me.clone();
                let c3 = c2.clone();
                kernel::call(method, params, move |r| {
                    let Some(p) = me2.upgrade() else { return };
                    match r {
                        Ok(v) => {
                            c3.error(None);
                            p.apply(&v);
                        }
                        Err(e) => {
                            c3.error(Some(&e));
                            let s = p.status.borrow().clone();
                            if let Some(s) = s {
                                p.apply(&s);
                            }
                        }
                    }
                });
            });
        }
    }

    fn apply(&self, s: &Value) {
        self.applying.set(true);
        *self.status.borrow_mut() = Some(s.clone());
        if let Some(l) = self.stdio.borrow().as_ref() {
            l.set_text(s.s("stdio_command"));
        }
        if let Some(sw) = self.switch.borrow().as_ref() {
            sw.set_active(s.b("running"));
        }
        if let Some(p) = self.port.borrow().as_ref() {
            if s.n("port") > 0 {
                p.set_value(s.n("port") as f64);
            }
        }
        if let Some(u) = self.url.borrow().as_ref() {
            u.set_text(if s.b("running") && !s.s("url").is_empty() { s.s("url") } else { "未开启" });
        }
        if let Some(t) = self.token.borrow().as_ref() {
            let tok = s.s("token");
            if tok.is_empty() {
                t.set_text("—");
            } else if self.shown.get() {
                t.set_text(tok);
            } else {
                t.set_text(&"•".repeat(tok.chars().count().min(24)));
            }
        }
        self.applying.set(false);
    }
}

// ---------- 6. 更新 ----------
#[derive(Default)]
struct UpdatePage {
    w: RefCell<Option<UpdateWidgets>>,
    /// update.install 返回 manual 时的安装命令（同一版本一直显示）
    manual: RefCell<Option<(String, String)>>,
    applying: Cell<bool>,
}

struct UpdateWidgets {
    status: gtk::Label,
    spinner: gtk::Spinner,
    check: gtk::Button,
    fail: gtk::Box,
    fail_label: gtk::Label,
    card: gtk::Box,
    version: gtk::Label,
    date: gtk::Label,
    notes: gtk::Label,
    notes_scroll: gtk::ScrolledWindow,
    dl_box: gtk::Box,
    dl_btn: gtk::Button,
    dl_err: gtk::Label,
    prog_box: gtk::Box,
    prog: gtk::ProgressBar,
    prog_label: gtk::Label,
    install: gtk::Button,
    manual_box: gtk::Box,
    manual_cmd: gtk::Label,
    reason_box: gtk::Box,
    reason: gtk::Label,
    link: gtk::LinkButton,
    auto: gtk::Switch,
}

pub fn fmt_size(n: i64) -> String {
    let n = n.max(0) as f64;
    if n >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", n / 1024.0 / 1024.0 / 1024.0)
    } else if n >= 1024.0 * 1024.0 {
        format!("{:.1} MB", n / 1024.0 / 1024.0)
    } else if n >= 1024.0 {
        format!("{:.0} KB", n / 1024.0)
    } else {
        format!("{n:.0} B")
    }
}

impl UpdatePage {
    fn build(self: &Rc<Self>, page: &gtk::Box, c: &Ctx) {
        // 当前版本 + 状态 + 说明 + 检查更新
        let head = util::hbox(8);
        let cur = util::label(&format!("当前版本 {}", lemon_tvs_core::VERSION), &["section-title"]);
        head.append(&cur);
        let info = gtk::MenuButton::new();
        info.set_icon_name("dialog-information-symbolic");
        info.add_css_class("flat");
        info.set_valign(gtk::Align::Center);
        let tip = "安装包经官方 Ed25519 签名清单与 SHA-256 校验后才会安装；任何一步失败都保留原程序。";
        info.set_tooltip_text(Some(tip));
        let pop = gtk::Popover::new();
        let pl = util::label(tip, &[]);
        pl.set_wrap(true);
        pl.set_max_width_chars(36);
        pl.set_margin_start(8);
        pl.set_margin_end(8);
        pl.set_margin_top(6);
        pl.set_margin_bottom(6);
        pop.set_child(Some(&pl));
        info.set_popover(Some(&pop));
        head.append(&info);
        let spacer = util::hbox(0);
        spacer.set_hexpand(true);
        head.append(&spacer);
        let spinner = gtk::Spinner::new();
        spinner.set_visible(false);
        head.append(&spinner);
        let check = gtk::Button::with_label("检查更新");
        head.append(&check);
        page.append(&head);
        let status = util::label("", &["dim"]);
        status.set_wrap(true);
        page.append(&status);

        // 上次更新失败
        let fail = util::hbox(8);
        fail.add_css_class("update-fail");
        let fi = gtk::Image::from_icon_name("dialog-warning-symbolic");
        fi.set_valign(gtk::Align::Start);
        fail.append(&fi);
        let fail_label = util::label("", &[]);
        fail_label.set_wrap(true);
        fail_label.set_hexpand(true);
        fail_label.set_selectable(true);
        fail_label.set_can_focus(false);
        fail.append(&fail_label);
        let fclose = gtk::Button::from_icon_name("window-close-symbolic");
        fclose.add_css_class("flat");
        fclose.set_valign(gtk::Align::Start);
        fclose.set_tooltip_text(Some("关闭"));
        fail.append(&fclose);
        fail.set_visible(false);
        page.append(&fail);

        // 新版本卡片
        let card = util::vbox(8);
        card.add_css_class("card");
        let vrow = util::hbox(8);
        let version = util::label("", &["section-title"]);
        vrow.append(&version);
        let date = util::label("", &["dim"]);
        vrow.append(&date);
        card.append(&vrow);
        let notes = util::label("", &[]);
        notes.set_wrap(true);
        notes.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        notes.set_selectable(true);
        notes.set_can_focus(false);
        notes.set_valign(gtk::Align::Start);
        let notes_scroll = gtk::ScrolledWindow::new();
        notes_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        notes_scroll.set_max_content_height(160);
        notes_scroll.set_propagate_natural_height(true);
        notes_scroll.set_child(Some(&notes));
        card.append(&notes_scroll);

        let dl_box = util::hbox(8);
        let dl_btn = gtk::Button::with_label("下载更新");
        dl_btn.add_css_class("primary");
        dl_box.append(&dl_btn);
        let dl_err = util::label("", &["error"]);
        dl_err.set_wrap(true);
        dl_err.set_hexpand(true);
        dl_box.append(&dl_err);
        card.append(&dl_box);

        let prog_box = util::hbox(8);
        let prog = gtk::ProgressBar::new();
        prog.set_hexpand(true);
        prog.set_valign(gtk::Align::Center);
        prog_box.append(&prog);
        let prog_label = util::label("", &["dim"]);
        prog_box.append(&prog_label);
        let cancel = gtk::Button::with_label("取消");
        prog_box.append(&cancel);
        card.append(&prog_box);

        let install = gtk::Button::with_label("重启并安装");
        install.add_css_class("primary");
        install.set_halign(gtk::Align::Start);
        card.append(&install);

        let manual_box = util::hbox(8);
        let manual_cmd = util::label("", &["mono"]);
        manual_cmd.set_selectable(true);
        manual_cmd.set_can_focus(false);
        manual_cmd.set_wrap(true);
        manual_cmd.set_wrap_mode(gtk::pango::WrapMode::Char);
        manual_cmd.set_hexpand(true);
        manual_box.append(&manual_cmd);
        let mcopy = gtk::Button::from_icon_name("edit-copy-symbolic");
        mcopy.add_css_class("flat");
        mcopy.set_valign(gtk::Align::Start);
        mcopy.set_tooltip_text(Some("复制命令"));
        manual_box.append(&mcopy);
        card.append(&manual_box);

        let reason_box = util::hbox(8);
        let reason = util::label("", &["dim"]);
        reason.set_wrap(true);
        reason.set_hexpand(true);
        reason_box.append(&reason);
        let link = gtk::LinkButton::with_label("https://github.com/LemonITCN/lemon-tvs/releases", "打开下载页");
        link.set_valign(gtk::Align::Center);
        reason_box.append(&link);
        card.append(&reason_box);
        card.set_visible(false);
        page.append(&card);

        page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let auto = gtk::Switch::new();
        auto.set_valign(gtk::Align::Center);
        page.append(&row("自动检查更新", &auto));

        *self.w.borrow_mut() = Some(UpdateWidgets {
            status,
            spinner,
            check: check.clone(),
            fail,
            fail_label,
            card,
            version,
            date,
            notes,
            notes_scroll,
            dl_box,
            dl_btn: dl_btn.clone(),
            dl_err,
            prog_box,
            prog,
            prog_label,
            install: install.clone(),
            manual_box,
            manual_cmd: manual_cmd.clone(),
            reason_box,
            reason,
            link,
            auto: auto.clone(),
        });

        let me = Rc::downgrade(self);
        let simple = |method: &'static str, btn: &gtk::Button| {
            let me = me.clone();
            let c2 = c.clone();
            btn.connect_clicked(move |b| {
                b.set_sensitive(false);
                let me = me.clone();
                let b2 = b.clone();
                c2.call(method, json!({}), move |v| {
                    b2.set_sensitive(true);
                    if let Some(p) = me.upgrade() {
                        p.apply(&v);
                    }
                });
            });
        };
        simple("update.check", &check);
        simple("update.download", &dl_btn);
        simple("update.cancel", &cancel);
        simple("update.dismiss", &fclose);
        {
            let l = manual_cmd.clone();
            mcopy.connect_clicked(move |b| {
                util::copy(b, &l.text());
                b.set_tooltip_text(Some("已复制"));
            });
        }
        {
            let me = me.clone();
            let c2 = c.clone();
            install.connect_clicked(move |b| {
                b.set_sensitive(false);
                let me = me.clone();
                let c3 = c2.clone();
                let b2 = b.clone();
                kernel::call("update.install", json!({}), move |r| {
                    b2.set_sensitive(true);
                    match r {
                        Ok(v) if v.s("action") == "quit" => {
                            // 替换程序等本进程退出后安装并重新打开：立即退出
                            if let Some(app) = c3.main().and_then(|m| m.win.application()) {
                                app.quit();
                            }
                            std::process::exit(0);
                        }
                        Ok(v) => {
                            c3.error(None);
                            if let Some(p) = me.upgrade() {
                                *p.manual.borrow_mut() = Some((v.s("version").to_string(), v.s("command").to_string()));
                                p.refresh(&c3);
                            }
                        }
                        Err(e) => c3.error(Some(&e)),
                    }
                });
            });
        }
        {
            let me = me.clone();
            let c2 = c.clone();
            auto.connect_active_notify(move |s| {
                let Some(p) = me.upgrade() else { return };
                if p.applying.get() {
                    return;
                }
                let me = me.clone();
                let c3 = c2.clone();
                c2.call("settings.set", json!({"update_auto_check": s.is_active()}), move |_| {
                    if let Some(m) = c3.main() {
                        m.refresh_settings();
                    }
                    if let Some(p) = me.upgrade() {
                        p.refresh(&c3);
                    }
                });
            });
        }
        self.refresh(c);
    }

    fn refresh(self: &Rc<Self>, c: &Ctx) {
        let me = Rc::downgrade(self);
        c.call("update.status", json!({}), move |v| {
            if let Some(p) = me.upgrade() {
                p.apply(&v);
            }
        });
    }

    fn apply(&self, s: &Value) {
        let b = self.w.borrow();
        let Some(w) = b.as_ref() else { return };
        self.applying.set(true);
        let checking = s.b("checking");
        w.spinner.set_visible(checking);
        if checking {
            w.spinner.start();
        } else {
            w.spinner.stop();
        }
        w.check.set_sensitive(!checking);
        let latest = s.s("latest");
        let available = s.b("available");
        let status = if checking {
            "检查中…".to_string()
        } else if !s.s("error").is_empty() {
            format!("检查失败：{}", s.s("error"))
        } else if available {
            format!("发现新版本 {latest}")
        } else if !latest.is_empty() {
            "已是最新版本".to_string()
        } else if s["checked_at"].is_null() {
            "还没有检查过更新".to_string()
        } else {
            "已是最新版本".to_string()
        };
        w.status.set_text(&status);
        if !checking && !s.s("error").is_empty() {
            w.status.remove_css_class("dim");
            w.status.add_css_class("error");
        } else {
            w.status.remove_css_class("error");
            w.status.add_css_class("dim");
        }

        let lr = &s["last_result"];
        let failed = lr.is_object() && !lr.b("ok");
        w.fail.set_visible(failed);
        if failed {
            w.fail_label.set_text(&format!("上次更新到 {} 没有完成：{}", lr.s("to"), lr.s("message")));
        }

        w.card.set_visible(available);
        w.version.set_text(&format!("版本 {latest}"));
        let pd = s.s("published_at");
        w.date.set_text(&if pd.is_empty() { String::new() } else { util::full_time(pd) });
        let notes = s.s("notes").trim().to_string();
        w.notes.set_text(&notes);
        w.notes_scroll.set_visible(!notes.is_empty());
        let url = s.s("release_url");
        if !url.is_empty() {
            w.link.set_uri(url);
        }

        let can = s.b("can_install");
        let dl = &s["download"];
        let state = dl.s("state");
        let manual = s.s("action") == "manual";
        let manual_cmd = self.manual.borrow().as_ref().filter(|(v, _)| v == latest).map(|(_, c)| c.clone());
        w.reason_box.set_visible(available && !can);
        w.reason.set_text(s.s("reason"));
        w.dl_box.set_visible(can && (state == "idle" || state == "failed" || state.is_empty()));
        let size = s.n("size");
        w.dl_btn.set_label(&if size > 0 { format!("下载更新（{}）", fmt_size(size)) } else { "下载更新".to_string() });
        w.dl_err.set_text(if state == "failed" { dl.s("error") } else { "" });
        w.dl_err.set_visible(state == "failed");
        w.prog_box.set_visible(can && state == "downloading");
        let (done, total) = (dl.n("done"), dl.n("total"));
        if total > 0 {
            w.prog.set_fraction((done as f64 / total as f64).clamp(0.0, 1.0));
            w.prog_label.set_text(&format!("{} / {}", fmt_size(done), fmt_size(total)));
        } else {
            w.prog.pulse();
            w.prog_label.set_text(&fmt_size(done));
        }
        let ready = can && state == "ready";
        w.install.set_visible(ready && manual_cmd.is_none());
        w.install.set_label(if manual { "安装" } else { "重启并安装" });
        w.manual_box.set_visible(ready && manual_cmd.is_some());
        w.manual_cmd.set_text(manual_cmd.as_deref().unwrap_or(""));
        w.auto.set_active(s["auto_check"].as_bool().unwrap_or(true));
        self.applying.set(false);
    }
}

// ---------- 7. 关于 ----------
fn about(page: &gtk::Box, c: &Ctx) {
    let head = util::hbox(16);
    head.append(&assets::image(assets::APP_128, 72, "video-display-symbolic"));
    let nb = util::vbox(4);
    nb.set_valign(gtk::Align::Center);
    let name = gtk::Label::new(None);
    name.set_markup("<span size=\"x-large\" weight=\"bold\">柠檬影视库</span>");
    name.set_xalign(0.0);
    nb.append(&name);
    nb.append(&util::label(&format!("LemonTVs {}", lemon_tvs_core::VERSION), &["dim"]));
    head.append(&nb);
    page.append(&head);
    page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let info = kernel::call_now("app.info", json!({})).unwrap_or(Value::Null);
    let dir = info.s("data_dir").to_string();
    page.append(&util::label("数据目录", &["section-title"]));
    let dl = util::label(&dir, &["mono"]);
    dl.set_selectable(true);
    dl.set_can_focus(false);
    dl.set_wrap(true);
    dl.set_wrap_mode(gtk::pango::WrapMode::Char);
    page.append(&dl);
    let open = gtk::Button::with_label("在文件管理器中显示");
    open.set_halign(gtk::Align::Start);
    {
        let c = c.clone();
        open.connect_clicked(move |_| {
            let uri = gtk::gio::File::for_path(&dir).uri();
            if let Err(e) = util::open_uri(&uri) {
                c.error(Some(&e));
            }
        });
    }
    page.append(&open);
    page.append(&util::label("项目地址", &["section-title"]));
    let link = gtk::LinkButton::with_label("https://github.com/LemonITCN/lemon-tvs", "https://github.com/LemonITCN/lemon-tvs");
    link.set_halign(gtk::Align::Start);
    page.append(&link);
    let disc = util::label("资源均来自公开网络分享，本程序只做检索，不存储任何文件。", &["dim"]);
    disc.set_wrap(true);
    disc.set_margin_top(12);
    page.append(&disc);
}
