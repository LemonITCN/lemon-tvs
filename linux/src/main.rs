//! 柠檬影视库 Linux 图形界面（Rust + GTK 4，4.6 起）。界面规范见 docs/design.md，内核接口见 docs/api.md。
//!
//! 直接依赖内核 crate：所有内核调用放后台线程（kernel::call），结果经 async-channel 回到 GTK 主循环；
//! 内核事件（搜索批次、转存进度、MCP 状态）也经同一种通道转发到主线程再分发给各窗口。
//!
//! 参数：`--version` 打印版本；`--selftest <目录>` 离屏把各页面渲染成 PNG 后退出（只在 Xvfb 这类虚拟显示上用）。

mod assets;
mod detail;
mod kernel;
mod selftest;
mod settings;
mod theme;
mod util;
mod window;

use gtk::prelude::*;
use gtk::{gio, glib};
use std::path::PathBuf;

pub const APP_ID: &str = "cn.lemonit.LemonTVs";

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("LemonTVs {}", lemon_tvs_core::VERSION);
        return glib::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("用法：LemonTVs [--selftest <输出目录>] [--version]");
        return glib::ExitCode::SUCCESS;
    }
    let selftest: Option<PathBuf> = args.iter().position(|a| a == "--selftest").map(|i| PathBuf::from(args.get(i + 1).cloned().unwrap_or_else(|| "selftest".into())));

    if let Err(e) = kernel::init() {
        eprintln!("初始化失败：{e}");
        return glib::ExitCode::FAILURE;
    }

    let flags = if selftest.is_some() { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let app = gtk::Application::builder().application_id(APP_ID).flags(flags).build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name(APP_ID);
    });
    app.connect_activate(move |app| {
        // 已经开着就把窗口提到前面（单实例）
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        theme::init(selftest.is_some());
        kernel::start_events();
        let main = window::Main::new(app);
        if let Some(dir) = &selftest {
            selftest::start(app, main, dir.clone());
        } else {
            kernel::call("mcp.autostart", serde_json::json!({}), |_| {});
            let w = std::rc::Rc::downgrade(&main);
            kernel::call("update.autostart", serde_json::json!({}), move |r| {
                if let (Some(m), Ok(v)) = (w.upgrade(), r) {
                    m.on_update_status(&v);
                }
            });
            main.present();
        }
    });
    // GTK 自己不解析我们的参数
    app.run_with_args(&args[..1])
}
