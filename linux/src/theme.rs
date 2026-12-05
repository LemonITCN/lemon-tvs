//! 外观：docs/design.md 的颜色做成一张内置 GTK 样式表，浅色 / 深色跟随系统。
//!
//! GTK 4 本身不读桌面门户的配色偏好（libadwaita 才读），这里按顺序判断：
//! 自测强制 > 门户 org.freedesktop.appearance color-scheme（1 = 深色）> GtkSettings 的
//! gtk-application-prefer-dark-theme / 主题名带 dark。确定后把 gtk-application-prefer-dark-theme 设成同样的值，
//! 让 GTK 自带控件（输入框、按钮）也换成对应的深浅色；GTK 4.6 的 CSS 没有变量，深浅色一变就整张重新生成。

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Palette {
    pub bg: &'static str,
    pub card: &'static str,
    pub divider: &'static str,
    pub fg: &'static str,
    pub fg2: &'static str,
    pub primary: &'static str,
    pub on_primary: &'static str,
    pub accent: &'static str,
    pub hl_bg: &'static str,
    pub danger: &'static str,
    pub selected: &'static str,
}

pub const LIGHT: Palette = Palette {
    bg: "#F8FAF3",
    card: "#FFFFFF",
    divider: "#E6EAE0",
    fg: "#1F2A20",
    fg2: "#6B766C",
    primary: "#FFE73C",
    on_primary: "#23341E",
    accent: "#286C2D",
    hl_bg: "#FFF6B8",
    danger: "#D64545",
    selected: "#FFF8CC",
};

pub const DARK: Palette = Palette {
    bg: "#15181A",
    card: "#1E2225",
    divider: "#2C3134",
    fg: "#ECEFE8",
    fg2: "#9AA39B",
    primary: "#FFE73C",
    on_primary: "#23341E",
    accent: "#7BE36F",
    hl_bg: "#4A4520",
    danger: "#FF7B7B",
    selected: "#3A3820",
};

thread_local! {
    static FORCED: Cell<Option<bool>> = const { Cell::new(None) };
    static PORTAL: Cell<Option<bool>> = const { Cell::new(None) };
    static GTK_DARK: Cell<bool> = const { Cell::new(false) };
    static CURRENT: Cell<Option<bool>> = const { Cell::new(None) };
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static PROXY: RefCell<Option<gio::DBusProxy>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<Rc<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
}

pub fn is_dark() -> bool {
    CURRENT.with(|c| c.get()).unwrap_or(false)
}

pub fn palette() -> &'static Palette {
    if is_dark() {
        &DARK
    } else {
        &LIGHT
    }
}

/// 深浅色变化时回调（例如重新生成高亮标记）
pub fn on_change(f: impl Fn() + 'static) {
    LISTENERS.with(|l| l.borrow_mut().push(Rc::new(f)));
}

pub fn init(selftest: bool) {
    if let Some(d) = gdk::Display::default() {
        let p = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&d, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        PROVIDER.with(|x| *x.borrow_mut() = Some(p));
    }
    if let Some(s) = gtk::Settings::default() {
        let theme: Option<String> = s.property("gtk-theme-name");
        let prefer: bool = s.property("gtk-application-prefer-dark-theme");
        GTK_DARK.with(|g| g.set(prefer || theme.unwrap_or_default().to_lowercase().contains("dark")));
    }
    if selftest {
        force(false);
        return;
    }
    refresh();
    gio::DBusProxy::for_bus(
        gio::BusType::Session,
        gio::DBusProxyFlags::NONE,
        None,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
        None::<&gio::Cancellable>,
        |res| {
            let Ok(proxy) = res else { return };
            let args = ("org.freedesktop.appearance", "color-scheme").to_variant();
            proxy.call("Read", Some(&args), gio::DBusCallFlags::NONE, 2000, None::<&gio::Cancellable>, |r| {
                if let Ok(v) = r {
                    apply_portal(&v);
                }
            });
            proxy.connect_local("g-signal", false, |vals| {
                let name = vals.get(2).and_then(|v| v.get::<String>().ok()).unwrap_or_default();
                if name == "SettingChanged" {
                    if let Some(params) = vals.get(3).and_then(|v| v.get::<glib::Variant>().ok()) {
                        let ns = params.child_value(0).str().map(String::from).unwrap_or_default();
                        let key = params.child_value(1).str().map(String::from).unwrap_or_default();
                        if ns == "org.freedesktop.appearance" && key == "color-scheme" {
                            apply_portal(&params.child_value(2));
                        }
                    }
                }
                None
            });
            PROXY.with(|p| *p.borrow_mut() = Some(proxy));
        },
    );
}

/// 门户返回值可能多包几层 variant（v / (v)）
fn apply_portal(v: &glib::Variant) {
    let mut cur = v.clone();
    for _ in 0..4 {
        if let Some(inner) = cur.as_variant() {
            cur = inner;
        } else if cur.type_().as_str() == "(v)" && cur.n_children() == 1 {
            cur = cur.child_value(0);
        } else {
            break;
        }
    }
    if let Some(n) = cur.get::<u32>() {
        // 0 = 无偏好（沿用 GTK 设置），1 = 深色，2 = 浅色
        PORTAL.with(|p| p.set(if n == 0 { None } else { Some(n == 1) }));
        refresh();
    }
}

/// 自测用：直接指定深浅色
pub fn force(dark: bool) {
    FORCED.with(|f| f.set(Some(dark)));
    refresh();
}

fn refresh() {
    let dark = FORCED.with(|f| f.get()).or_else(|| PORTAL.with(|p| p.get())).unwrap_or_else(|| GTK_DARK.with(|g| g.get()));
    if CURRENT.with(|c| c.get()) == Some(dark) {
        return;
    }
    CURRENT.with(|c| c.set(Some(dark)));
    if let Some(s) = gtk::Settings::default() {
        s.set_property("gtk-application-prefer-dark-theme", dark);
    }
    PROVIDER.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            p.load_from_data(&css(if dark { &DARK } else { &LIGHT }));
        }
    });
    let ls: Vec<Rc<dyn Fn()>> = LISTENERS.with(|l| l.borrow().clone());
    for f in ls {
        f();
    }
}

fn css(p: &Palette) -> String {
    format!(
        r#"
window.ltv, window.ltv-settings {{ background-color: {bg}; color: {fg}; }}
window.ltv headerbar {{ background: {card}; box-shadow: none; border-bottom: 1px solid {divider}; min-height: 52px; padding: 6px 10px; }}
window.ltv-settings headerbar {{ background: {card}; box-shadow: none; border-bottom: 1px solid {divider}; }}
.brand {{ font-weight: 700; font-size: 15px; color: {fg}; }}
entry.search-main {{ min-height: 38px; border-radius: 8px; font-size: 14px; }}
window.ltv entry, window.ltv-settings entry, window.ltv-settings spinbutton {{ border-radius: 8px; }}
window.ltv button, window.ltv-settings button {{ border-radius: 8px; }}
.filterbar {{ background: {bg}; padding: 8px 12px; border-bottom: 1px solid {divider}; }}
.filterbar button.chip {{ border-radius: 14px; padding: 2px 12px; min-height: 26px; background: {card}; color: {fg}; border: 1px solid {divider}; box-shadow: none; }}
.filterbar button.chip:checked {{ background: {primary}; color: {on_primary}; border-color: {primary}; }}
listview.results {{ background: {bg}; }}
listview.results > row {{ padding: 0; border-bottom: 1px solid {divider}; background: {bg}; }}
listview.results > row:selected {{ background: {selected}; color: {fg}; }}
listview.results > row:hover:not(:selected) {{ background: alpha({fg}, 0.04); }}
.res-row {{ padding: 9px 16px; min-height: 46px; }}
.res-title {{ font-weight: 700; color: {fg}; }}
.dim, .res-meta {{ color: {fg2}; }}
.res-meta {{ font-size: 12px; }}
.tag {{ font-size: 11px; padding: 0 6px; border-radius: 4px; border: 1px solid; }}
.tag-valid {{ color: {accent}; border-color: {accent}; }}
.tag-invalid {{ color: {danger}; border-color: {danger}; }}
.accent {{ color: {accent}; }}
.error {{ color: {danger}; }}
.detail {{ background: {card}; border-left: 1px solid {divider}; }}
.detail-title {{ font-weight: 700; font-size: 16px; }}
.card {{ background: {card}; border: 1px solid {divider}; border-radius: 12px; padding: 12px; }}
.detail .card {{ background: {bg}; }}
.mono {{ font-family: monospace; font-size: 12px; }}
.section-title {{ font-weight: 700; color: {fg}; }}
button.primary {{ background: {primary}; color: {on_primary}; border: none; box-shadow: none; font-weight: 600; }}
button.primary:hover {{ background: shade({primary}, 0.95); }}
button.primary:disabled {{ opacity: 0.6; }}
button.link-btn {{ color: {accent}; padding: 0 2px; min-height: 0; }}
button.danger-link {{ color: {danger}; padding: 0 4px; min-height: 0; }}
.statusbar {{ min-height: 28px; padding: 0 12px; border-top: 1px solid {divider}; background: {card}; font-size: 12px; color: {fg2}; }}
button.update-pill {{ border-radius: 999px; padding: 0 10px; min-height: 20px; font-size: 12px; background: {hl_bg}; color: {accent}; border: 1px solid alpha({accent}, 0.35); box-shadow: none; }}
button.update-pill.warn {{ color: {danger}; border-color: alpha({danger}, 0.35); background: alpha({danger}, 0.08); }}
.update-fail {{ background: alpha({danger}, 0.08); border: 1px solid alpha({danger}, 0.3); border-radius: 8px; padding: 8px 10px; color: {danger}; }}
.banner {{ background: {hl_bg}; color: {fg}; padding: 8px 14px; border-bottom: 1px solid {divider}; }}
.empty-title {{ font-size: 16px; color: {fg}; }}
button.tag-btn {{ border-radius: 14px; padding: 2px 12px; min-height: 26px; background: {card}; border: 1px solid {divider}; box-shadow: none; }}
.toast {{ background: alpha({fg}, 0.88); color: {bg}; border-radius: 8px; padding: 6px 14px; margin-bottom: 40px; }}
.history-pop contents {{ padding: 4px; }}
.history-pop button.history-item {{ padding: 4px 8px; }}
window.ltv-settings switch:checked {{ background-color: {accent}; border-color: {accent}; }}
stacksidebar {{ background: {card}; border-right: 1px solid {divider}; }}
stacksidebar list {{ background: {card}; }}
stacksidebar row {{ padding: 8px 14px; }}
stacksidebar row:selected {{ background: {selected}; color: {fg}; }}
.settings-page {{ padding: 20px 24px; }}
.page-title {{ font-size: 18px; font-weight: 700; margin-bottom: 4px; }}
list.channels {{ background: {card}; border: 1px solid {divider}; border-radius: 8px; }}
list.channels row {{ padding: 6px 10px; border-bottom: 1px solid {divider}; }}
list.channels row:selected {{ background: {selected}; color: {fg}; }}
"#,
        bg = p.bg,
        card = p.card,
        divider = p.divider,
        fg = p.fg,
        fg2 = p.fg2,
        primary = p.primary,
        on_primary = p.on_primary,
        accent = p.accent,
        hl_bg = p.hl_bg,
        danger = p.danger,
        selected = p.selected,
    )
}
