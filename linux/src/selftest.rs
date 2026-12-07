//! 离屏自测：`LemonTVs --selftest <输出目录>`。
//!
//! 依次摆出主窗口空状态、搜索结果 + 详情、设置六页，用 `gtk::WidgetPaintable` + `GskRenderer::render_texture`
//! 把窗口渲染成 PNG（浅色 `<名>.png`、深色 `<名>.dark.png`），写 report.json 后退出。
//! 只在 Xvfb 这类虚拟显示上用；数据目录用 LEMON_TVS_DATA_DIR 指向测试目录，别碰真实数据。
//! 环境变量 LEMON_TVS_SELFTEST_QUERY 指定搜索词（默认「凡人修仙传」）。

use crate::window::Main;
use crate::{settings, theme};
use gtk::prelude::*;
use gtk::{glib, graphene};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// 等排版并画完：先等 ms 毫秒，再等控件画两帧（最多 1 秒）
async fn settle(w: &gtk::Widget, ms: u64) {
    if ms > 0 {
        glib::timeout_future(Duration::from_millis(ms)).await;
    }
    let (tx, rx) = async_channel::bounded::<()>(1);
    let n = Rc::new(Cell::new(0));
    let id = w.add_tick_callback(move |_, _| {
        n.set(n.get() + 1);
        if n.get() >= 2 {
            let _ = tx.try_send(());
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    if glib::future_with_timeout(Duration::from_millis(1000), rx.recv()).await.is_err() {
        id.remove();
    }
}

fn capture(w: &gtk::Widget, path: &Path) -> Result<(i32, i32), String> {
    let (width, height) = (w.width(), w.height());
    if width <= 0 || height <= 0 {
        return Err("窗口没有尺寸（未映射）".into());
    }
    let paintable = gtk::WidgetPaintable::new(Some(w));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, width as f64, height as f64);
    let node = snap.to_node().ok_or("渲染结果为空")?;
    let native = w.native().ok_or("没有 native")?;
    let renderer = native.renderer().ok_or("没有渲染器")?;
    let tex = renderer.render_texture(&node, Some(&graphene::Rect::new(0.0, 0.0, width as f32, height as f32)));
    tex.save_to_png(path).map_err(|e| e.to_string())?;
    Ok((width, height))
}

struct Report {
    out: PathBuf,
    pages: RefCell<Vec<Value>>,
}

impl Report {
    async fn shot(&self, name: &str, w: &impl IsA<gtk::Widget>) {
        let w = w.as_ref().clone();
        for dark in [false, true] {
            theme::force(dark);
            settle(&w, 300).await;
            let file = format!("{name}{}.png", if dark { ".dark" } else { "" });
            let r = capture(&w, &self.out.join(&file));
            let v = match r {
                Ok((pw, ph)) => json!({"name": name, "dark": dark, "file": file, "ok": true, "w": pw, "h": ph}),
                Err(e) => json!({"name": name, "dark": dark, "ok": false, "error": e}),
            };
            eprintln!("selftest: {name}{} {}", if dark { " (深色)" } else { "" }, if v["ok"].as_bool() == Some(true) { "ok" } else { "失败" });
            self.pages.borrow_mut().push(v);
        }
        theme::force(false);
    }
}

pub fn start(app: &gtk::Application, main: Rc<Main>, out: PathBuf) {
    let _ = std::fs::create_dir_all(&out);
    let hold = app.hold();
    main.win.present();
    glib::spawn_future_local(async move {
        let started = Instant::now();
        let rep = Report { out: out.clone(), pages: RefCell::new(vec![]) };
        let win: gtk::Widget = main.win.clone().upcast();

        // 1. 空状态（等最近搜索加载）
        settle(&win, 800).await;
        rep.shot("main-empty", &main.win).await;

        // 2. 搜索 + 详情
        let q = std::env::var("LEMON_TVS_SELFTEST_QUERY").unwrap_or_else(|_| "凡人修仙传".into());
        main.entry.set_text(&q);
        main.start_search(&q);
        let end = Instant::now() + Duration::from_secs(40);
        while Instant::now() < end && main.st.borrow().searching {
            glib::timeout_future(Duration::from_millis(200)).await;
        }
        let results = main.result_count();
        eprintln!("selftest: 搜索「{q}」得到 {results} 条");
        rep.shot("main-results", &main.win).await;
        main.select_row(0);
        settle(&win, 1500).await;
        rep.shot("main-detail", &main.win).await;

        // 2b「下载」分区：磁力 / ED2K，做种多的在前
        main.set_filter_key(Some(crate::util::DOWNLOAD_KEY));
        settle(&win, 300).await;
        let dl = main.shown_resources();
        rep.shot("main-downloads", &main.win).await;
        if !dl.is_empty() {
            main.select_row(0);
            settle(&win, 1500).await;
            rep.shot("main-download-detail", &main.win).await;
        }
        let seeders = |r: &Value| crate::util::seeders(r).unwrap_or(-1);
        let sorted = dl.windows(2).all(|w| seeders(&w[0]) >= seeders(&w[1]));
        let downloads = json!({
            "ok": !dl.is_empty() && dl.iter().all(crate::util::is_download) && sorted,
            "count": dl.len(),
            "top": dl.iter().take(5).map(|r| json!({"title": r["title"], "seeders": seeders(r), "size": r["size"]})).collect::<Vec<_>>(),
        });
        eprintln!("selftest: 下载分区 {} 条", dl.len());
        main.set_filter_key(None);

        // 3. 设置各页
        settings::open(&main, Some("general"));
        let sw = main.settings_win.borrow().as_ref().map(|s| (s.win.clone(), s.stack.clone()));
        if let Some((swin, stack)) = sw {
            settle(swin.upcast_ref(), 1200).await;
            for (name, _) in settings::PAGES {
                stack.set_visible_child_name(name);
                settle(swin.upcast_ref(), 500).await;
                rep.shot(&format!("settings-{name}"), &swin).await;
            }
            swin.close();
        }

        let pages = rep.pages.borrow().clone();
        let ok = pages.iter().all(|p| p["ok"].as_bool() == Some(true));
        let report = json!({
            "ok": ok,
            "version": lemon_tvs_core::VERSION,
            "gtk": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
            "query": q,
            "results": results,
            "downloads": downloads,
            "elapsed_ms": started.elapsed().as_millis() as u64,
            "pages": pages,
        });
        let _ = std::fs::write(out.join("report.json"), serde_json::to_string_pretty(&report).unwrap_or_default());
        drop(hold);
        std::process::exit(if ok { 0 } else { 1 });
    });
}
