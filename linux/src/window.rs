//! 主窗口（docs/design.md「主窗口」）：顶栏（标志 + 搜索框 + 设置）、网盘筛选条、结果列表、详情面板、状态栏。
//!
//! 结果列表是 GtkListView + 工厂复用行：模型里每项只是一个 StringObject（资源 id），资源本身放在 RESOURCES 表里，
//! 几千条结果也只创建屏幕上看得见的那几十行控件。筛选只在界面里过滤（CustomFilter），不重新搜索。

use crate::util::{self, J};
use crate::{assets, detail, kernel, settings, theme};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

thread_local! {
    /// 当前搜索的资源：id → Resource
    pub static RESOURCES: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
}

pub fn resource(id: &str) -> Option<Value> {
    RESOURCES.with(|r| r.borrow().get(id).cloned())
}

#[derive(Default)]
pub struct SearchState {
    pub id: Option<String>,
    pub query: String,
    /// search.start 还没返回 id 时先到的事件
    awaiting: bool,
    orphans: Vec<Value>,
    pub searching: bool,
    channels_total: usize,
    tg_done: usize,
    errors: Vec<(String, String)>,
    filter: Option<String>,
    total_seen: bool,
}

pub struct Main {
    pub win: gtk::ApplicationWindow,
    pub entry: gtk::SearchEntry,
    store: gio::ListStore,
    /// 与 store 同序的 (updated_at, id)
    order: RefCell<Vec<(String, String)>>,
    filter: gtk::CustomFilter,
    sorted: gtk::SortListModel,
    sorter: gtk::CustomSorter,
    pub selection: gtk::SingleSelection,
    pub list: gtk::ListView,
    chips: gtk::Box,
    filterbar: gtk::Box,
    stack: gtk::Stack,
    empty_recent: gtk::FlowBox,
    noresult: gtk::Label,
    banner: gtk::Revealer,
    pub detail_scroller: gtk::ScrolledWindow,
    pub detail_box: gtk::Box,
    status_spinner: gtk::Spinner,
    status_label: gtk::Label,
    status_err: gtk::Button,
    status_err_box: gtk::Box,
    update_pill: gtk::Button,
    /// 本次运行已提示过（点过）的更新：「v:<版本>」或「fail:<版本>」
    update_seen: RefCell<String>,
    update_key: RefCell<String>,
    toast: gtk::Revealer,
    toast_label: gtk::Label,
    toast_gen: Cell<u64>,
    history_pop: gtk::Popover,
    history_box: gtk::Box,
    pub st: RefCell<SearchState>,
    pub settings_cache: RefCell<Value>,
    pub drives: RefCell<Value>,
    pub detail: detail::DetailState,
    pub settings_win: RefCell<Option<settings::SettingsWindow>>,
}

impl Main {
    pub fn new(app: &gtk::Application) -> Rc<Main> {
        let win = gtk::ApplicationWindow::new(app);
        win.set_title(Some("柠檬影视库"));
        win.add_css_class("ltv");
        win.set_default_size(1080, 720);
        win.set_size_request(760, 520);

        // ---------- 顶栏 ----------
        let header = gtk::HeaderBar::new();
        let brand = util::hbox(8);
        brand.append(&assets::image(assets::MARK_64, 28, "video-display-symbolic"));
        let name = gtk::Label::new(Some("柠檬影视库"));
        name.add_css_class("brand");
        brand.append(&name);
        header.pack_start(&brand);
        let entry = gtk::SearchEntry::new();
        entry.add_css_class("search-main");
        entry.set_property("placeholder-text", "搜索影视、剧集、动漫…");
        entry.set_width_request(560);
        entry.set_valign(gtk::Align::Center);
        header.set_title_widget(Some(&entry));
        let gear = gtk::Button::from_icon_name("emblem-system-symbolic");
        gear.set_tooltip_text(Some("设置（Ctrl+,）"));
        gear.set_action_name(Some("app.settings"));
        header.pack_end(&gear);
        win.set_titlebar(Some(&header));

        // ---------- 筛选条 ----------
        let filterbar = util::hbox(8);
        filterbar.add_css_class("filterbar");
        let chips = util::hbox(8);
        let chip_scroll = gtk::ScrolledWindow::new();
        chip_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        chip_scroll.set_child(Some(&chips));
        chip_scroll.set_hexpand(true);
        filterbar.append(&chip_scroll);
        filterbar.set_visible(false);

        // ---------- 结果列表 ----------
        let store = gio::ListStore::new::<gtk::StringObject>();
        let st_filter: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let f2 = st_filter.clone();
        let filter = gtk::CustomFilter::new(move |obj| {
            let Some(want) = f2.borrow().clone() else { return true };
            let id = obj.downcast_ref::<gtk::StringObject>().map(|s| s.string().to_string()).unwrap_or_default();
            RESOURCES.with(|r| {
                r.borrow().get(&id).map(|v| if want == util::DOWNLOAD_KEY { util::is_download(v) } else { v.s("provider") == want }).unwrap_or(false)
            })
        });
        let filtered = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));
        // 「下载」分区：做种多的在前，再按更新时间倒序；其它分区不挂排序器，保持 store 的时间倒序
        let sorter = gtk::CustomSorter::new(|a, b| {
            let get = |o: &glib::Object| o.downcast_ref::<gtk::StringObject>().and_then(|s| resource(&s.string()));
            let (Some(a), Some(b)) = (get(a), get(b)) else { return gtk::Ordering::Equal };
            let (sa, sb) = (util::seeders(&a).unwrap_or(-1), util::seeders(&b).unwrap_or(-1));
            sb.cmp(&sa).then_with(|| b.s("updated_at").cmp(a.s("updated_at"))).into()
        });
        let sorted = gtk::SortListModel::new(Some(filtered), None::<gtk::Sorter>);
        let selection = gtk::SingleSelection::new(Some(sorted.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory.clone()));
        list.add_css_class("results");
        list.set_single_click_activate(false);
        let list_scroll = gtk::ScrolledWindow::new();
        list_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        list_scroll.set_child(Some(&list));
        list_scroll.set_vexpand(true);

        // 全部频道失败时的提示条
        let banner = gtk::Revealer::new();
        let bb = util::hbox(12);
        bb.add_css_class("banner");
        let bl = util::label("连不上 Telegram，检查网络或在设置里配置代理", &[]);
        bl.set_hexpand(true);
        bb.append(&bl);
        let bbtn = gtk::Button::with_label("打开网络设置");
        bb.append(&bbtn);
        banner.set_child(Some(&bb));

        let list_page = util::vbox(0);
        list_page.append(&banner);
        list_page.append(&list_scroll);

        // 空状态
        let empty = util::vbox(14);
        empty.set_valign(gtk::Align::Center);
        empty.set_halign(gtk::Align::Center);
        empty.append(&assets::image(assets::MARK_128, 96, "video-display-symbolic"));
        let et = gtk::Label::new(Some("搜索网盘里的影视资源"));
        et.add_css_class("empty-title");
        empty.append(&et);
        let empty_recent = gtk::FlowBox::new();
        empty_recent.set_selection_mode(gtk::SelectionMode::None);
        empty_recent.set_max_children_per_line(6);
        empty_recent.set_column_spacing(8);
        empty_recent.set_row_spacing(8);
        empty_recent.set_halign(gtk::Align::Center);
        empty_recent.set_size_request(420, -1);
        empty.append(&empty_recent);

        let noresult = gtk::Label::new(None);
        noresult.add_css_class("empty-title");
        noresult.set_valign(gtk::Align::Center);

        let stack = gtk::Stack::new();
        stack.add_named(&empty, Some("empty"));
        stack.add_named(&noresult, Some("noresult"));
        stack.add_named(&list_page, Some("list"));
        stack.set_visible_child_name("empty");
        stack.set_hexpand(true);

        // 详情面板
        let detail_box = util::vbox(14);
        detail_box.set_margin_start(18);
        detail_box.set_margin_end(18);
        detail_box.set_margin_top(18);
        detail_box.set_margin_bottom(18);
        let detail_scroller = gtk::ScrolledWindow::new();
        detail_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        detail_scroller.set_child(Some(&detail_box));
        detail_scroller.set_size_request(360, -1);
        detail_scroller.set_hexpand(false);
        detail_scroller.add_css_class("detail");
        detail_scroller.set_visible(false);

        let body = util::hbox(0);
        body.append(&stack);
        body.append(&detail_scroller);
        body.set_vexpand(true);

        // 状态栏
        let statusbar = util::hbox(8);
        statusbar.add_css_class("statusbar");
        let status_spinner = gtk::Spinner::new();
        status_spinner.set_visible(false);
        let status_label = gtk::Label::new(Some(""));
        status_label.set_xalign(0.0);
        let status_err = gtk::Button::new();
        status_err.add_css_class("flat");
        status_err.add_css_class("danger-link");
        status_err.set_tooltip_text(Some("查看不可用的频道"));
        status_err.set_visible(false);
        let err_pop = gtk::Popover::new();
        err_pop.set_position(gtk::PositionType::Top);
        let status_err_box = util::vbox(6);
        status_err_box.set_margin_start(6);
        status_err_box.set_margin_end(6);
        status_err_box.set_margin_top(6);
        status_err_box.set_margin_bottom(6);
        let err_scroll = gtk::ScrolledWindow::new();
        err_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        err_scroll.set_max_content_height(320);
        err_scroll.set_propagate_natural_height(true);
        err_scroll.set_child(Some(&status_err_box));
        err_pop.set_child(Some(&err_scroll));
        err_pop.set_parent(&status_err);
        status_err.connect_clicked(move |_| err_pop.popup());
        statusbar.append(&status_spinner);
        statusbar.append(&status_label);
        statusbar.append(&status_err);
        let status_spacer = util::hbox(0);
        status_spacer.set_hexpand(true);
        statusbar.append(&status_spacer);
        let update_pill = gtk::Button::new();
        update_pill.add_css_class("update-pill");
        update_pill.set_valign(gtk::Align::Center);
        update_pill.set_focus_on_click(false);
        update_pill.set_visible(false);
        statusbar.append(&update_pill);

        let content = util::vbox(0);
        content.append(&filterbar);
        content.append(&body);
        content.append(&statusbar);

        // 底部短暂提示（已复制）
        let toast = gtk::Revealer::new();
        toast.set_transition_type(gtk::RevealerTransitionType::Crossfade);
        toast.set_halign(gtk::Align::Center);
        toast.set_valign(gtk::Align::End);
        toast.set_can_target(false);
        let toast_label = gtk::Label::new(None);
        toast_label.add_css_class("toast");
        toast.set_child(Some(&toast_label));
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&content));
        overlay.add_overlay(&toast);
        win.set_child(Some(&overlay));

        // 最近搜索下拉（不抢焦点，搜索框保持可输入）
        let history_pop = gtk::Popover::new();
        history_pop.add_css_class("history-pop");
        history_pop.set_autohide(false);
        history_pop.set_has_arrow(false);
        history_pop.set_position(gtk::PositionType::Bottom);
        history_pop.set_halign(gtk::Align::Start);
        let history_box = util::vbox(2);
        history_box.set_size_request(360, -1);
        history_pop.set_child(Some(&history_box));
        history_pop.set_parent(&entry);

        let m = Rc::new(Main {
            win,
            entry,
            store,
            order: RefCell::new(Vec::new()),
            filter,
            sorted,
            sorter,
            selection,
            list,
            chips,
            filterbar,
            stack,
            empty_recent,
            noresult,
            banner,
            detail_scroller,
            detail_box,
            status_spinner,
            status_label,
            status_err,
            status_err_box,
            update_pill,
            update_seen: RefCell::new(String::new()),
            update_key: RefCell::new(String::new()),
            toast,
            toast_label,
            toast_gen: Cell::new(0),
            history_pop,
            history_box,
            st: RefCell::new(SearchState::default()),
            settings_cache: RefCell::new(json!({})),
            drives: RefCell::new(json!([])),
            detail: detail::DetailState::default(),
            settings_win: RefCell::new(None),
        });
        // 筛选状态与闭包共用
        FILTER_CELL.with(|c| *c.borrow_mut() = Some(st_filter));

        {
            let w = Rc::downgrade(&m);
            m.update_pill.connect_clicked(move |b| {
                if let Some(m) = w.upgrade() {
                    *m.update_seen.borrow_mut() = m.update_key.borrow().clone();
                    b.set_visible(false);
                    settings::open(&m, Some("update"));
                }
            });
        }
        m.setup_factory(&factory);
        m.connect_signals(app, &bbtn);
        m.update_status();
        m.refresh_settings();
        m.refresh_drives();
        m.load_recent();
        {
            let w = Rc::downgrade(&m);
            kernel::listen(move |ev| {
                if let Some(m) = w.upgrade() {
                    m.on_event(ev);
                }
            });
        }
        {
            // 深浅色切换后重新生成高亮标记
            let w = Rc::downgrade(&m);
            theme::on_change(move || {
                if let Some(m) = w.upgrade() {
                    let n = m.store.n_items();
                    if n > 0 {
                        m.store.items_changed(0, n, n);
                    }
                }
            });
        }
        m
    }

    pub fn present(&self) {
        self.win.present();
        self.entry.grab_focus();
    }

    fn setup_factory(self: &Rc<Self>, factory: &gtk::SignalListItemFactory) {
        let weak = Rc::downgrade(self);
        factory.connect_setup(move |_, obj| {
            let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
            let row = util::vbox(4);
            row.add_css_class("res-row");
            let title = gtk::Label::new(None);
            title.set_xalign(0.0);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_single_line_mode(true);
            title.add_css_class("res-title");
            let meta_line = util::hbox(8);
            let meta = gtk::Label::new(None);
            meta.set_xalign(0.0);
            meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
            meta.add_css_class("res-meta");
            let tag = gtk::Label::new(None);
            tag.add_css_class("tag");
            tag.set_visible(false);
            meta_line.append(&meta);
            meta_line.append(&tag);
            row.append(&title);
            row.append(&meta_line);
            // 右键菜单
            let gesture = gtk::GestureClick::new();
            gesture.set_button(3);
            let wi = item.downgrade();
            let weak2 = weak.clone();
            let row_w = row.downgrade();
            gesture.connect_pressed(move |g, _, x, y| {
                let (Some(item), Some(m), Some(row)) = (wi.upgrade(), weak2.upgrade(), row_w.upgrade()) else { return };
                let Some(id) = item.item().and_then(|o| o.downcast::<gtk::StringObject>().ok()).map(|s| s.string().to_string()) else { return };
                m.selection.set_selected(item.position());
                m.row_menu(&row, &id, x, y);
                g.set_state(gtk::EventSequenceState::Claimed);
            });
            row.add_controller(gesture);
            item.set_child(Some(&row));
        });
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, obj| {
            let item = obj.downcast_ref::<gtk::ListItem>().unwrap();
            let (Some(m), Some(row)) = (weak.upgrade(), item.child()) else { return };
            let Some(id) = item.item().and_then(|o| o.downcast::<gtk::StringObject>().ok()).map(|s| s.string().to_string()) else { return };
            let Some(r) = resource(&id) else { return };
            let title = row.first_child().and_downcast::<gtk::Label>().unwrap();
            let line = title.next_sibling().and_downcast::<gtk::Box>().unwrap();
            let meta = line.first_child().and_downcast::<gtk::Label>().unwrap();
            let tag = meta.next_sibling().and_downcast::<gtk::Label>().unwrap();
            let p = theme::palette();
            let q = m.st.borrow().query.clone();
            title.set_markup(&util::highlight(r.s("title"), &q, p.accent, p.hl_bg));
            title.set_tooltip_text(Some(r.s("title")));
            let (pname, _, color) = util::provider(r.s("provider"));
            let mut parts = vec![pname, util::source_label(r.s("source"))];
            let day = util::short_date(r.s("updated_at"));
            if !day.is_empty() {
                parts.push(day);
            }
            if !r.s("size").is_empty() {
                parts.push(r.s("size").to_string());
            }
            meta.set_markup(&format!("<span foreground=\"{color}\">●</span> {}", glib::markup_escape_text(&parts.join(" · "))));
            tag.remove_css_class("tag-valid");
            tag.remove_css_class("tag-invalid");
            match util::health_tag_info(&r) {
                Some((text, class)) => {
                    tag.set_text(&text);
                    if !class.is_empty() {
                        tag.add_css_class(class);
                    }
                    tag.set_visible(true);
                }
                None => tag.set_visible(false),
            }
        });
    }

    fn row_menu(self: &Rc<Self>, row: &gtk::Box, id: &str, x: f64, y: f64) {
        let menu = gio::Menu::new();
        let provider = resource(id).map(|r| r.s("provider").to_string()).unwrap_or_default();
        let mut items = vec![("复制链接", "win.copy-link"), ("在浏览器打开", "win.open-link")];
        // ED2K 不能检测；磁力检测是查做种人数
        match provider.as_str() {
            "ed2k" => {}
            "magnet" => items.push(("查询做种人数", "win.check")),
            _ => items.push(("检测有效性", "win.check")),
        }
        items.push(("打开来源消息", "win.open-source"));
        for (label, action) in items {
            let it = gio::MenuItem::new(Some(label), None);
            it.set_action_and_target_value(Some(action), Some(&id.to_variant()));
            menu.append_item(&it);
        }
        let pop = gtk::PopoverMenu::from_model(Some(&menu));
        pop.set_has_arrow(false);
        pop.set_parent(row);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        // 关闭后稍后再解除父子关系（立即解除会让菜单动作来不及触发）
        pop.connect_closed(|p| {
            let p = p.clone();
            glib::idle_add_local_once(move || p.unparent());
        });
        pop.popup();
    }

    fn connect_signals(self: &Rc<Self>, app: &gtk::Application, banner_btn: &gtk::Button) {
        let w = Rc::downgrade(self);
        // 窗口动作：右键菜单与快捷键
        let add = |name: &str, f: Rc<dyn Fn(&Rc<Main>, &str)>| {
            let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
            let w = w.clone();
            a.connect_activate(move |_, p| {
                if let (Some(m), Some(id)) = (w.upgrade(), p.and_then(|v| v.str().map(String::from))) {
                    f(&m, &id);
                }
            });
            self.win.add_action(&a);
        };
        add("copy-link", Rc::new(|m, id| m.copy_resource(id)));
        add(
            "open-link",
            Rc::new(|m, id| {
                if let Some(r) = resource(id) {
                    if let Err(e) = util::open_uri(r.s("url")) {
                        m.show_toast(&e);
                    }
                }
            }),
        );
        add("check", Rc::new(|m, id| m.check_resource_notify(id, true)));
        add(
            "open-source",
            Rc::new(|m, id| {
                if let Some(r) = resource(id) {
                    let u = r.s("source_url");
                    if u.is_empty() {
                        m.show_toast("这条资源没有来源消息");
                    } else if let Err(e) = util::open_uri(u) {
                        m.show_toast(&e);
                    }
                }
            }),
        );
        let focus = gio::SimpleAction::new("focus-search", None);
        {
            let w = w.clone();
            focus.connect_activate(move |_, _| {
                if let Some(m) = w.upgrade() {
                    m.entry.grab_focus();
                }
            });
        }
        self.win.add_action(&focus);
        let set = gio::SimpleAction::new("settings", None);
        {
            let w = w.clone();
            set.connect_activate(move |_, _| {
                if let Some(m) = w.upgrade() {
                    settings::open(&m, None);
                }
            });
        }
        app.add_action(&set);
        app.set_accels_for_action("win.focus-search", &["<Control>f", "<Control>l"]);
        app.set_accels_for_action("app.settings", &["<Control>comma"]);

        // 关闭主窗口即退出
        {
            let app = app.clone();
            self.win.connect_close_request(move |_| {
                app.quit();
                glib::Propagation::Proceed
            });
        }

        // 搜索框
        {
            let w = w.clone();
            self.entry.connect_activate(move |e| {
                if let Some(m) = w.upgrade() {
                    let q = e.text().trim().to_string();
                    m.history_pop.popdown();
                    if !q.is_empty() {
                        m.start_search(&q);
                    }
                }
            });
        }
        {
            let w = w.clone();
            self.entry.connect_stop_search(move |e| {
                if let Some(m) = w.upgrade() {
                    if m.st.borrow().searching {
                        m.cancel_search();
                    } else {
                        e.set_text("");
                    }
                }
            });
        }
        {
            let w = w.clone();
            self.entry.connect_search_changed(move |e| {
                if let Some(m) = w.upgrade() {
                    if e.text().is_empty() && e.has_focus() {
                        m.show_history();
                    } else {
                        m.history_pop.popdown();
                    }
                }
            });
        }
        {
            let fc = gtk::EventControllerFocus::new();
            let w1 = w.clone();
            fc.connect_enter(move |_| {
                if let Some(m) = w1.upgrade() {
                    if m.entry.text().is_empty() {
                        m.show_history();
                    }
                }
            });
            let w2 = w.clone();
            fc.connect_leave(move |_| {
                let w2 = w2.clone();
                // 稍等再关，让下拉里的点击先生效
                glib::timeout_add_local_once(Duration::from_millis(180), move || {
                    if let Some(m) = w2.upgrade() {
                        if !m.entry.has_focus() {
                            m.history_pop.popdown();
                        }
                    }
                });
            });
            self.entry.add_controller(fc);
        }
        // 搜索框宽度：最大 640，窗口窄时收缩
        {
            let w = w.clone();
            self.win.connect_default_width_notify(move |win| {
                if let Some(m) = w.upgrade() {
                    let ww = win.default_width();
                    m.entry.set_width_request((ww - 460).clamp(240, 640));
                }
            });
        }

        // 列表：选中 → 详情；回车 / 双击 → 复制链接；Ctrl+C 复制
        {
            let w = w.clone();
            self.selection.connect_selected_notify(move |s| {
                if let Some(m) = w.upgrade() {
                    let id = s.selected_item().and_then(|o| o.downcast::<gtk::StringObject>().ok()).map(|x| x.string().to_string());
                    m.show_detail(id);
                }
            });
        }
        {
            let w = w.clone();
            self.list.connect_activate(move |_, pos| {
                if let Some(m) = w.upgrade() {
                    if let Some(id) = m.selection.item(pos).and_then(|o| o.downcast::<gtk::StringObject>().ok()) {
                        m.copy_resource(&id.string());
                    }
                }
            });
        }
        {
            let sc = gtk::ShortcutController::new();
            let w = w.clone();
            let action = gtk::CallbackAction::new(move |_, _| {
                if let Some(m) = w.upgrade() {
                    if let Some(id) = m.selected_id() {
                        m.copy_resource(&id);
                    }
                }
                glib::Propagation::Stop
            });
            sc.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string("<Control>c"), Some(action)));
            self.list.add_controller(sc);
        }
        {
            let w = w.clone();
            banner_btn.connect_clicked(move |_| {
                if let Some(m) = w.upgrade() {
                    settings::open(&m, Some("network"));
                }
            });
        }
    }

    pub fn selected_id(&self) -> Option<String> {
        self.selection.selected_item().and_then(|o| o.downcast::<gtk::StringObject>().ok()).map(|x| x.string().to_string())
    }

    pub fn refresh_settings(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        kernel::call("settings.get", json!({}), move |r| {
            if let (Some(m), Ok(v)) = (w.upgrade(), r) {
                *m.settings_cache.borrow_mut() = v;
            }
        });
    }

    pub fn refresh_drives(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        kernel::call("drives.list", json!({}), move |r| {
            if let (Some(m), Ok(v)) = (w.upgrade(), r) {
                *m.drives.borrow_mut() = v;
            }
        });
    }

    pub fn show_toast(&self, text: &str) {
        self.toast_label.set_text(text);
        self.toast.set_reveal_child(true);
        let current = self.toast_gen.get() + 1;
        self.toast_gen.set(current);
        TOAST_GEN.with(|t| t.set(current));
        let toast = self.toast.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            if TOAST_GEN.with(|t| t.get()) == current {
                if let Some(t) = toast.upgrade() {
                    t.set_reveal_child(false);
                }
            }
        });
    }

    pub fn copy_resource(&self, id: &str) {
        if let Some(r) = resource(id) {
            util::copy(&self.win, &util::link_text(r.s("url"), r.s("password")));
            self.show_toast("已复制");
        }
    }

    pub fn check_resource(self: &Rc<Self>, id: &str) {
        self.check_resource_notify(id, false);
    }

    /// 检测有效性（磁力为查做种人数）；notify 为真时结果用底部提示告知（右键菜单）
    pub fn check_resource_notify(self: &Rc<Self>, id: &str, notify: bool) {
        let w = Rc::downgrade(self);
        let idc = id.to_string();
        self.detail.set_checking(id, true);
        kernel::call("resource.check", json!({"id": id}), move |r| {
            let Some(m) = w.upgrade() else { return };
            m.detail.set_checking(&idc, false);
            match r {
                Ok(v) => {
                    let Some(nr) = m.update_health(&idc, &v) else { return };
                    if notify {
                        let st = nr.s("health_status");
                        let text = if nr.s("provider") == "magnet" {
                            if st == "UNKNOWN" { "查不到做种人数".to_string() } else { util::swarm_text(&nr).unwrap_or_default() }
                        } else {
                            match st {
                                "VALID" => "链接有效",
                                "INVALID" => "链接已失效",
                                _ => "无法判断",
                            }
                            .to_string()
                        };
                        if !text.is_empty() {
                            m.show_toast(&text);
                        }
                    }
                }
                Err(e) => m.show_toast(&e),
            }
        });
    }

    /// 把 resource.check 的结果（状态、磁力做种 / 下载中人数）写回列表那一项并刷新；返回更新后的资源
    pub fn update_health(self: &Rc<Self>, id: &str, res: &Value) -> Option<Value> {
        let nr = RESOURCES.with(|r| {
            let mut map = r.borrow_mut();
            let v = map.get_mut(id)?;
            v["health_status"] = json!(if res.s("health_status").is_empty() { "UNKNOWN" } else { res.s("health_status") });
            for k in ["seeders", "leechers"] {
                if let Some(n) = res[k].as_i64() {
                    v[k] = json!(n);
                }
            }
            Some(v.clone())
        })?;
        if let Some(pos) = self.order.borrow().iter().position(|(_, x)| x == id) {
            self.store.items_changed(pos as u32, 1, 1);
        }
        if self.st.borrow().filter.as_deref() == Some(util::DOWNLOAD_KEY) {
            self.sorter.changed(gtk::SorterChange::Different);
        }
        if self.detail.current() == Some(id.to_string()) {
            detail::update_health(self, &nr);
        }
        Some(nr)
    }

    // ---------- 最近搜索 ----------
    pub fn load_recent(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        kernel::call("history.list", json!({"limit": 10}), move |r| {
            let Some(m) = w.upgrade() else { return };
            while let Some(c) = m.empty_recent.first_child() {
                m.empty_recent.remove(&c);
            }
            for h in r.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default() {
                let kw = h.s("keyword").to_string();
                let b = gtk::Button::with_label(&kw);
                b.add_css_class("tag-btn");
                let w = Rc::downgrade(&m);
                b.connect_clicked(move |_| {
                    if let Some(m) = w.upgrade() {
                        m.entry.set_text(&kw);
                        m.start_search(&kw);
                    }
                });
                m.empty_recent.insert(&b, -1);
            }
        });
    }

    fn show_history(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        kernel::call("history.list", json!({"limit": 10}), move |r| {
            let Some(m) = w.upgrade() else { return };
            let items = r.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            util::clear(&m.history_box);
            if items.is_empty() || !m.entry.text().is_empty() || !m.entry.has_focus() {
                m.history_pop.popdown();
                return;
            }
            for h in items {
                let kw = h.s("keyword").to_string();
                let row = util::hbox(4);
                let b = gtk::Button::new();
                b.add_css_class("flat");
                b.add_css_class("history-item");
                b.set_focus_on_click(false);
                b.set_hexpand(true);
                let l = util::label(&kw, &[]);
                l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                b.set_child(Some(&l));
                let wm = Rc::downgrade(&m);
                let k1 = kw.clone();
                b.connect_clicked(move |_| {
                    if let Some(m) = wm.upgrade() {
                        m.history_pop.popdown();
                        m.entry.set_text(&k1);
                        m.start_search(&k1);
                    }
                });
                let del = gtk::Button::from_icon_name("window-close-symbolic");
                del.add_css_class("flat");
                del.set_focus_on_click(false);
                del.set_tooltip_text(Some("删除这条记录"));
                let wm = Rc::downgrade(&m);
                del.connect_clicked(move |_| {
                    let wm = wm.clone();
                    kernel::call("history.clear", json!({"keyword": kw}), move |_| {
                        if let Some(m) = wm.upgrade() {
                            m.show_history();
                            m.load_recent();
                        }
                    });
                });
                row.append(&b);
                row.append(&del);
                m.history_box.append(&row);
            }
            let clear = gtk::Button::with_label("清除历史");
            clear.add_css_class("flat");
            clear.set_focus_on_click(false);
            let wm = Rc::downgrade(&m);
            clear.connect_clicked(move |_| {
                let wm = wm.clone();
                kernel::call("history.clear", json!({}), move |_| {
                    if let Some(m) = wm.upgrade() {
                        m.history_pop.popdown();
                        m.load_recent();
                    }
                });
            });
            m.history_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            m.history_box.append(&clear);
            m.history_pop.popup();
        });
    }

    // ---------- 搜索 ----------
    pub fn start_search(self: &Rc<Self>, q: &str) {
        self.cancel_search_silent();
        RESOURCES.with(|r| r.borrow_mut().clear());
        self.order.borrow_mut().clear();
        self.store.remove_all();
        self.set_filter(None);
        {
            let mut st = self.st.borrow_mut();
            *st = SearchState { query: q.to_string(), awaiting: true, searching: true, ..Default::default() };
        }
        self.banner.set_reveal_child(false);
        self.stack.set_visible_child_name("list");
        self.show_detail(None);
        self.rebuild_chips();
        self.update_status();
        let w = Rc::downgrade(self);
        kernel::call("channels.list", json!({}), move |r| {
            if let (Some(m), Ok(v)) = (w.upgrade(), r) {
                let n = v.as_array().map(|a| a.iter().filter(|c| c.b("enabled")).count()).unwrap_or(0);
                m.st.borrow_mut().channels_total = n;
                m.update_status();
            }
        });
        let w = Rc::downgrade(self);
        let q2 = q.to_string();
        kernel::call("search.start", json!({"query": q}), move |r| {
            let Some(m) = w.upgrade() else { return };
            if m.st.borrow().query != q2 || !m.st.borrow().awaiting {
                // 已经开始了更新的搜索：取消这次
                if let Ok(v) = r {
                    kernel::call("search.cancel", json!({"search_id": v.s("search_id")}), |_| {});
                }
                return;
            }
            match r {
                Ok(v) => {
                    let orphans = {
                        let mut st = m.st.borrow_mut();
                        st.id = Some(v.s("search_id").to_string());
                        st.awaiting = false;
                        std::mem::take(&mut st.orphans)
                    };
                    for ev in orphans {
                        m.on_event(&ev);
                    }
                }
                Err(e) => {
                    m.st.borrow_mut().searching = false;
                    m.show_toast(&e);
                    m.update_status();
                }
            }
            m.load_recent();
        });
    }

    fn cancel_search_silent(&self) {
        let id = {
            let mut st = self.st.borrow_mut();
            st.searching = false;
            st.awaiting = false;
            st.id.take()
        };
        if let Some(id) = id {
            kernel::call("search.cancel", json!({"search_id": id}), |_| {});
        }
    }

    pub fn cancel_search(self: &Rc<Self>) {
        self.cancel_search_silent();
        self.update_status();
    }

    fn on_event(self: &Rc<Self>, ev: &Value) {
        match ev.s("type") {
            "search.batch" | "search.done" => {
                let sid = ev.s("search_id");
                {
                    let mut st = self.st.borrow_mut();
                    if st.awaiting && st.id.is_none() {
                        if st.orphans.len() < 500 {
                            st.orphans.push(ev.clone());
                        }
                        return;
                    }
                    if st.id.as_deref() != Some(sid) {
                        return;
                    }
                }
                if ev.s("type") == "search.batch" {
                    self.on_batch(ev);
                } else {
                    self.on_done();
                }
            }
            "delivery.update" => detail::on_delivery_event(self, &ev["delivery"]),
            "update.status" => self.on_update_status(&ev["status"]),
            "mcp.status" => {
                if let Some(s) = self.settings_win.borrow().as_ref() {
                    s.on_mcp_status(&ev["status"]);
                }
            }
            _ => {}
        }
    }

    /// 更新状态：状态栏右侧的小胶囊（同一版本本次运行只提示一次），并转给设置窗口的「更新」页
    pub fn on_update_status(&self, st: &Value) {
        if let Some(s) = self.settings_win.borrow().as_ref() {
            s.on_update_status(st);
        }
        let lr = &st["last_result"];
        let (key, text, warn) = if lr.is_object() && !lr.b("ok") {
            (format!("fail:{}", lr.s("to")), "更新没有完成".to_string(), true)
        } else if st.b("available") {
            (format!("v:{}", st.s("latest")), format!("新版本 {}", st.s("latest")), false)
        } else {
            (String::new(), String::new(), false)
        };
        *self.update_key.borrow_mut() = key.clone();
        let show = !key.is_empty() && *self.update_seen.borrow() != key;
        self.update_pill.set_visible(show);
        if show {
            self.update_pill.set_label(&text);
            self.update_pill.set_tooltip_text(Some(if warn { "查看上次更新失败的原因" } else { "查看更新" }));
            if warn {
                self.update_pill.add_css_class("warn");
            } else {
                self.update_pill.remove_css_class("warn");
            }
        }
    }

    fn on_batch(self: &Rc<Self>, ev: &Value) {
        let source = ev.s("source").to_string();
        {
            let mut st = self.st.borrow_mut();
            if source.starts_with("tg:") {
                st.tg_done += 1;
                if let Some(e) = ev["error"].as_str() {
                    st.errors.push((source.clone(), e.to_string()));
                }
            }
        }
        let items = ev["items"].as_array().cloned().unwrap_or_default();
        for it in items {
            self.upsert(it);
        }
        let any = !self.order.borrow().is_empty();
        if any {
            self.stack.set_visible_child_name("list");
            self.st.borrow_mut().total_seen = true;
        }
        self.rebuild_chips();
        self.update_status();
        self.check_all_failed();
    }

    /// 按 id 去重（后到的覆盖先到的），按 updated_at 倒序插入；不重建整个列表，选中行不会跳走
    fn upsert(&self, r: Value) {
        let id = r.s("id").to_string();
        if id.is_empty() {
            return;
        }
        let upd = r.s("updated_at").to_string();
        let mut order = self.order.borrow_mut();
        if let Some(pos) = order.iter().position(|(_, x)| *x == id) {
            let same = order[pos].0 == upd;
            RESOURCES.with(|m| m.borrow_mut().insert(id.clone(), r));
            if same {
                drop(order);
                self.store.items_changed(pos as u32, 1, 1);
                return;
            }
            order.remove(pos);
            self.store.remove(pos as u32);
        } else {
            RESOURCES.with(|m| m.borrow_mut().insert(id.clone(), r));
        }
        // 第一个 updated_at 比它小的位置
        let pos = order.partition_point(|(u, _)| u.as_str() >= upd.as_str());
        order.insert(pos, (upd, id.clone()));
        drop(order);
        self.store.insert(pos as u32, &gtk::StringObject::new(&id));
    }

    fn on_done(self: &Rc<Self>) {
        {
            let mut st = self.st.borrow_mut();
            st.searching = false;
            st.id = None;
        }
        if self.order.borrow().is_empty() {
            let q = self.st.borrow().query.clone();
            self.noresult.set_text(&format!("没有找到「{q}」"));
            self.stack.set_visible_child_name("noresult");
        }
        self.update_status();
        self.check_all_failed();
    }

    fn check_all_failed(&self) {
        let st = self.st.borrow();
        let all_failed = st.channels_total > 0 && st.errors.len() >= st.channels_total;
        drop(st);
        if all_failed {
            self.banner.set_reveal_child(true);
            if self.order.borrow().is_empty() {
                // 全部失败且没有本地结果：也显示列表页，让提示条可见
                self.stack.set_visible_child_name("list");
            }
        }
    }

    fn update_status(&self) {
        let st = self.st.borrow();
        let total = self.order.borrow().len();
        self.status_spinner.set_visible(st.searching);
        if st.searching {
            self.status_spinner.start();
        } else {
            self.status_spinner.stop();
        }
        let mut parts = vec![];
        if st.query.is_empty() {
            parts.push("就绪".to_string());
        } else {
            match st.filter.as_deref() {
                Some(f) => {
                    let name = if f == util::DOWNLOAD_KEY { "下载".to_string() } else { util::provider(f).0 };
                    parts.push(format!("共 {total} 条（{name} {} 条）", self.sorted.n_items()));
                }
                None => parts.push(format!("共 {total} 条")),
            }
            if st.channels_total > 0 {
                parts.push(format!("已返回 {}/{} 个频道", st.tg_done.min(st.channels_total), st.channels_total));
            } else if st.searching {
                parts.push("正在搜索…".into());
            }
        }
        self.status_label.set_text(&parts.join(" · "));
        let n = st.errors.len();
        self.status_err.set_visible(n > 0);
        if n > 0 {
            self.status_err.set_label(&format!("{n} 个频道不可用"));
            util::clear(&self.status_err_box);
            for (src, e) in &st.errors {
                let row = util::vbox(2);
                row.append(&util::label(&util::source_label(src), &["section-title"]));
                let l = util::label(e, &["error"]);
                l.set_wrap(true);
                l.set_max_width_chars(48);
                row.append(&l);
                self.status_err_box.append(&row);
            }
        }
    }

    // ---------- 筛选条 ----------
    fn set_filter(&self, p: Option<String>) {
        self.st.borrow_mut().filter = p.clone();
        let download = p.as_deref() == Some(util::DOWNLOAD_KEY);
        FILTER_CELL.with(|c| {
            if let Some(c) = c.borrow().as_ref() {
                *c.borrow_mut() = p;
            }
        });
        self.filter.changed(gtk::FilterChange::Different);
        self.sorted.set_sorter(if download { Some(&self.sorter) } else { None });
    }

    /// 自测用：切换分区（None 为全部）
    pub fn set_filter_key(self: &Rc<Self>, key: Option<&str>) {
        self.set_filter(key.map(String::from));
        self.rebuild_chips();
        self.update_status();
    }

    /// 自测用：当前列表里显示的资源（按显示顺序）
    pub fn shown_resources(&self) -> Vec<Value> {
        (0..self.sorted.n_items())
            .filter_map(|i| self.sorted.item(i).and_then(|o| o.downcast::<gtk::StringObject>().ok()).and_then(|s| resource(&s.string())))
            .collect()
    }

    fn rebuild_chips(self: &Rc<Self>) {
        util::clear(&self.chips);
        // 网盘按 provider 各一个，磁力 / ED2K 合成最后的「下载」
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut downloads = 0usize;
        RESOURCES.with(|r| {
            for v in r.borrow().values() {
                if util::is_download(v) {
                    downloads += 1;
                } else {
                    *counts.entry(v.s("provider").to_string()).or_default() += 1;
                }
            }
        });
        let total: usize = counts.values().sum::<usize>() + downloads;
        self.filterbar.set_visible(total > 0);
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let cur = self.st.borrow().filter.clone();
        let mk = |label_markup: String, value: Option<String>, tip: Option<&str>| {
            let b = gtk::ToggleButton::new();
            b.add_css_class("chip");
            let l = gtk::Label::new(None);
            l.set_markup(&label_markup);
            b.set_child(Some(&l));
            b.set_active(cur == value);
            b.set_tooltip_text(tip);
            let w = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(m) = w.upgrade() {
                    m.set_filter(value.clone());
                    m.rebuild_chips();
                    m.update_status();
                }
            });
            self.chips.append(&b);
        };
        mk(format!("全部 {total}"), None, None);
        for (p, n) in list {
            let (name, _, color) = util::provider(&p);
            mk(format!("<span foreground=\"{color}\">●</span> {} {n}", glib::markup_escape_text(&name)), Some(p), None);
        }
        if downloads > 0 {
            let (_, _, color) = util::provider("magnet");
            mk(
                format!("<span foreground=\"{color}\">●</span> 下载 {downloads}"),
                Some(util::DOWNLOAD_KEY.to_string()),
                Some("磁力 / ED2K 下载地址，用迅雷、qBittorrent 等下载工具打开"),
            );
        }
    }

    // ---------- 详情 ----------
    pub fn show_detail(self: &Rc<Self>, id: Option<String>) {
        match id.and_then(|i| resource(&i)) {
            Some(r) => {
                self.detail_scroller.set_visible(true);
                detail::show(self, &r);
            }
            None => {
                self.detail_scroller.set_visible(false);
                detail::clear(self);
            }
        }
    }

    /// 自测用：选中第 n 行
    pub fn select_row(&self, n: u32) {
        if self.selection.n_items() > n {
            self.selection.set_selected(n);
        }
    }

    pub fn result_count(&self) -> usize {
        self.order.borrow().len()
    }
}

thread_local! {
    static FILTER_CELL: RefCell<Option<Rc<RefCell<Option<String>>>>> = const { RefCell::new(None) };
    static TOAST_GEN: Cell<u64> = const { Cell::new(0) };
}
