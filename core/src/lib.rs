//! 柠檬影视库内核。三端界面（经 lemon-tvs-ffi 的 C 接口）、命令行与 MCP 都只调用 [`Core::call`]：
//! 方法名 + JSON 参数 → JSON 结果。方法清单见 docs/api.md。

pub mod checker;
pub mod db;
pub mod delivery;
pub mod links;
pub mod mcp;
pub mod net;
pub mod sites;
pub mod swarm;
pub mod telegram;
pub mod update;
pub mod util;

use db::{Db, Resource};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const VERSION: &str = match option_env!("LEMON_TVS_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

pub type EventSink = Box<dyn Fn(&Value) + Send + Sync>;

pub struct Core {
    pub db: Db,
    pub data_dir: PathBuf,
    sink: Mutex<Option<EventSink>>,
    searches: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub mcp_http: Mutex<Option<mcp::HttpServer>>,
    pub update: Arc<update::Service>,
    update_auto: AtomicBool,
}

static CORE: OnceLock<Core> = OnceLock::new();

/// 各系统的默认数据目录
pub fn default_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("LEMON_TVS_DATA_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/LemonTVs")
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(home).join("LemonTVs")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("lemon-tvs")
    }
}

/// 初始化（进程内只做一次；再次调用返回已有实例）
pub fn init(data_dir: Option<&Path>) -> Result<&'static Core, String> {
    if let Some(c) = CORE.get() {
        return Ok(c);
    }
    let dir = data_dir.map(Path::to_path_buf).unwrap_or_else(default_data_dir);
    let db = Db::open(&dir)?;
    db.mark_interrupted_deliveries();
    let core = Core {
        db,
        data_dir: dir.clone(),
        sink: Mutex::new(None),
        searches: Mutex::new(HashMap::new()),
        mcp_http: Mutex::new(None),
        update: Arc::new(update::Service::new({
            let mut o = update::Options::new(&dir, VERSION);
            o.emit = Some(Arc::new(|status: Value| {
                if let Some(c) = get() {
                    c.emit(json!({"type": "update.status", "status": c.update_info_with(status)}));
                }
            }));
            o
        })),
        update_auto: AtomicBool::new(false),
    };
    let _ = CORE.set(core);
    let c = CORE.get().unwrap();
    c.apply_proxy();
    Ok(c)
}

pub fn get() -> Option<&'static Core> {
    CORE.get()
}

fn s<'a>(p: &'a Value, k: &str) -> &'a str {
    p[k].as_str().unwrap_or("")
}

fn need_str<'a>(p: &'a Value, k: &str) -> Result<&'a str, String> {
    p[k].as_str().map(str::trim).filter(|v| !v.is_empty()).ok_or_else(|| format!("缺少参数 {k}"))
}

impl Core {
    pub fn set_event_sink(&self, sink: Option<EventSink>) {
        *self.sink.lock().unwrap() = sink;
    }

    pub fn emit(&self, ev: Value) {
        if let Some(f) = self.sink.lock().unwrap().as_ref() {
            f(&ev);
        }
    }

    // ---------- 设置 ----------
    pub fn settings(&self) -> Value {
        let v = self.db.get_setting("app").unwrap_or(Value::Null);
        json!({
            "proxy_mode": v["proxy_mode"].as_str().unwrap_or("system"),
            "proxy_url": v["proxy_url"].as_str().unwrap_or(""),
            "result_limit": v["result_limit"].as_u64().unwrap_or(300),
            "check_on_open": v["check_on_open"].as_bool().unwrap_or(true),
            "filter_invalid": v["filter_invalid"].as_bool().unwrap_or(true),
            "strict_filter": v["strict_filter"].as_bool().unwrap_or(true),
            "update_auto_check": v["update_auto_check"].as_bool().unwrap_or(true),
            "system_proxy": net::system_proxy(),
            "effective_proxy": net::effective_proxy(),
        })
    }

    fn update_settings(&self, p: &Value) -> Result<Value, String> {
        let mut v = self.db.get_setting("app").unwrap_or(json!({}));
        if !v.is_object() {
            v = json!({});
        }
        if let Some(m) = p["proxy_mode"].as_str() {
            if !matches!(m, "system" | "none" | "custom") {
                return Err("proxy_mode 只能是 system / none / custom".into());
            }
            v["proxy_mode"] = json!(m);
        }
        if let Some(u) = p["proxy_url"].as_str() {
            let u = u.trim();
            if !u.is_empty() {
                let full = if u.contains("://") { u.to_string() } else { format!("http://{u}") };
                let ok = url::Url::parse(&full).ok().is_some_and(|x| matches!(x.scheme(), "http" | "https" | "socks4" | "socks5" | "socks5h") && x.host_str().is_some());
                if !ok {
                    return Err("代理地址格式不对，例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080".into());
                }
            }
            v["proxy_url"] = json!(u);
        }
        if let Some(n) = p["result_limit"].as_u64() {
            v["result_limit"] = json!(n.clamp(20, 2000));
        }
        if let Some(b) = p["check_on_open"].as_bool() {
            v["check_on_open"] = json!(b);
        }
        if let Some(b) = p["filter_invalid"].as_bool() {
            v["filter_invalid"] = json!(b);
        }
        if let Some(b) = p["strict_filter"].as_bool() {
            v["strict_filter"] = json!(b);
        }
        if let Some(b) = p["update_auto_check"].as_bool() {
            v["update_auto_check"] = json!(b);
        }
        self.db.set_setting("app", &v)?;
        self.apply_proxy();
        telegram::clear_cache();
        Ok(self.settings())
    }

    fn apply_proxy(&self) {
        let v = self.db.get_setting("app").unwrap_or(Value::Null);
        let mode = match v["proxy_mode"].as_str().unwrap_or("system") {
            "none" => net::ProxyMode::None,
            "custom" => net::ProxyMode::Custom(v["proxy_url"].as_str().unwrap_or("").to_string()),
            _ => net::ProxyMode::System,
        };
        net::set_proxy_mode(mode);
    }

    fn result_limit(&self) -> usize {
        self.settings()["result_limit"].as_u64().unwrap_or(300) as usize
    }

    // ---------- 搜索 ----------
    /// 搜索：先回本地索引，再并发查各公开频道；每批结果通过 `on_batch(source, items, error)` 交出
    pub fn search_each(&self, q: &str, providers: &[String], cancel: &AtomicBool, on_batch: &(dyn Fn(&str, Vec<Resource>, Option<String>) + Sync)) {
        let q = q.trim();
        let keep = |r: &Resource| providers.is_empty() || providers.iter().any(|p| p == &r.provider);
        let limit = self.result_limit();
        let st = self.settings();
        let filter = st["filter_invalid"].as_bool().unwrap_or(true);
        let strict = st["strict_filter"].as_bool().unwrap_or(true);
        // 过滤失效链接：先检测（有缓存），只返回可用的；strict 时检测不出结果的也不返回
        // 从开始搜索算起 12 秒内测完的先交；没测完的继续测，测好的再补一批
        let deadline = Instant::now() + Duration::from_secs(12);
        let clean = |items: Vec<Resource>| -> (Vec<Resource>, Vec<Resource>) {
            if filter {
                checker::validate(self, items, strict, Some(deadline))
            } else {
                (items, vec![])
            }
        };
        let later = |source: &str, pending: Vec<Resource>| {
            if pending.is_empty() || cancel.load(Ordering::Relaxed) {
                return;
            }
            // 补测也有上限：开始搜索 45 秒后不再开始新的检测
            let (ok, _) = checker::validate(self, pending, strict, Some(deadline + Duration::from_secs(33)));
            if !ok.is_empty() && !cancel.load(Ordering::Relaxed) {
                on_batch(source, ok, None);
            }
        };
        if !q.is_empty() {
            self.db.record_search(q);
        }
        // 数据库按字面粗筛，再用和频道相同的规则核对（只在简介里提到的不算）
        let mut local: Vec<Resource> = self
            .db
            .search_local(q, limit.saturating_mul(4))
            .into_iter()
            .filter(|r| keep(r) && (q.is_empty() || telegram::matches_query(&r.title, &r.note, q)))
            .collect();
        local.truncate(limit);
        let (ok, pending) = clean(local);
        on_batch("local", ok, None);
        later("local", pending);
        // 频道与网站一起并发
        enum Job {
            Tg(String),
            Site(&'static dyn sites::Site),
        }
        let disabled = self.disabled_sites();
        let mut jobs: Vec<Job> = self.db.channels(true).into_iter().map(|c| Job::Tg(c.id)).collect();
        if !q.is_empty() {
            jobs.extend(sites::ALL.iter().copied().filter(|s| !disabled.iter().any(|d| d == s.id())).map(Job::Site));
        }
        net::map_concurrent(&jobs, 16, |job| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let t0 = Instant::now();
            let (source, result) = match job {
                Job::Tg(id) => (format!("tg:{id}"), telegram::search_channel(self, id, q)),
                Job::Site(site) => (
                    format!("site:{}", site.id()),
                    sites::search_site(*site, q).map(|cands| {
                        self.db.save_candidates(&cands).into_iter().filter(|r| telegram::matches_query(&r.title, &r.note, q)).collect()
                    }),
                ),
            };
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            match result {
                Ok(items) => {
                    let items: Vec<Resource> = items.into_iter().filter(|r| keep(r)).collect();
                    let fetched = t0.elapsed();
                    let n = items.len();
                    let (items, pending) = clean(items);
                    if std::env::var_os("LEMON_TVS_TRACE").is_some() {
                        eprintln!(
                            "[trace] {source} 抓取 {:.1}s 检测 {:.1}s {n}→{}（待测 {}）",
                            fetched.as_secs_f32(),
                            (t0.elapsed() - fetched).as_secs_f32(),
                            items.len(),
                            pending.len()
                        );
                    }
                    if !cancel.load(Ordering::Relaxed) {
                        on_batch(&source, items, None)
                    }
                    later(&source, pending);
                }
                Err(e) => on_batch(&source, vec![], Some(e)),
            }
        });
    }

    fn disabled_sites(&self) -> Vec<String> {
        self.db.get_setting("sites_disabled").and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }

    fn sites_list(&self) -> Value {
        let disabled = self.disabled_sites();
        json!(sites::ALL
            .iter()
            .map(|s| json!({"id": s.id(), "name": s.name(), "home": s.home(), "enabled": !disabled.iter().any(|d| d == s.id())}))
            .collect::<Vec<_>>())
    }

    /// 阻塞式搜索：合并去重，按更新时间倒序
    pub fn search(&self, q: &str, providers: &[String], limit: Option<usize>) -> Value {
        let all: Mutex<Vec<Resource>> = Mutex::new(vec![]);
        let sources: Mutex<Vec<Value>> = Mutex::new(vec![]);
        let cancel = Arc::new(AtomicBool::new(false));
        // 一次拿全部结果的搜索（MCP / 命令行）最多等 45 秒，之后还没测完的不要
        let timer = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(45));
            timer.store(true, Ordering::Relaxed);
        });
        self.search_each(q, providers, &cancel, &|source, items, err| {
            sources.lock().unwrap().push(json!({"source": source, "count": items.len(), "error": err}));
            all.lock().unwrap().extend(items);
        });
        let mut seen = std::collections::HashSet::new();
        let mut items: Vec<Resource> = all.into_inner().unwrap().into_iter().filter(|r| seen.insert(r.id.clone())).collect();
        // 确认有效的在前，其次做种人数（磁力），再按更新时间
        items.sort_by(|a, b| {
            (b.health_status == "VALID")
                .cmp(&(a.health_status == "VALID"))
                .then(b.seeders.unwrap_or(-1).cmp(&a.seeders.unwrap_or(-1)))
                .then(b.updated_at.cmp(&a.updated_at))
        });
        let total = items.len();
        items.truncate(limit.unwrap_or_else(|| self.result_limit()));
        json!({"query": q, "total": total, "items": items, "sources": sources.into_inner().unwrap()})
    }

    fn search_start(&'static self, p: &Value) -> Result<Value, String> {
        let q = s(p, "query").to_string();
        let providers = providers_param(p);
        let id = util::random_hex(8);
        let flag = Arc::new(AtomicBool::new(false));
        self.searches.lock().unwrap().insert(id.clone(), flag.clone());
        let sid = id.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let count = Mutex::new(0usize);
            self.search_each(&q, &providers, &flag, &|source, items, error| {
                *count.lock().unwrap() += items.len();
                self.emit(json!({"type": "search.batch", "search_id": sid, "source": source, "items": items, "error": error}));
            });
            self.searches.lock().unwrap().remove(&sid);
            if !flag.load(Ordering::Relaxed) {
                self.emit(json!({"type": "search.done", "search_id": sid, "count": *count.lock().unwrap(), "elapsed_ms": started.elapsed().as_millis() as u64}));
            }
        });
        Ok(json!({"search_id": id}))
    }

    /// 等待转存结束（MCP / 命令行用）
    pub fn wait_delivery(&self, id: &str, timeout: Duration) -> Option<db::Delivery> {
        let end = Instant::now() + timeout;
        loop {
            let d = self.db.delivery(id)?;
            if d.status != "RUNNING" || Instant::now() > end {
                return Some(d);
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    }

    /// 统一入口
    pub fn call(&'static self, method: &str, p: &Value) -> Result<Value, String> {
        match method {
            "app.info" => Ok(json!({
                "name": "柠檬影视库",
                "name_en": "LemonTVs",
                "version": VERSION,
                "data_dir": self.data_dir.to_string_lossy(),
                "providers": links::PROVIDERS.iter().map(|x| json!({"id": x.id, "name": x.name, "full_name": x.full_name, "color": x.color, "kind": if checker::is_download(x.id) { "download" } else { "pan" }})).collect::<Vec<_>>(),
                "mcp_http": self.mcp_status(),
            })),
            "search" => {
                let limit = p["limit"].as_u64().map(|n| n as usize);
                Ok(self.search(s(p, "query"), &providers_param(p), limit))
            }
            "search.start" => self.search_start(p),
            "search.cancel" => {
                if let Some(f) = self.searches.lock().unwrap().remove(s(p, "search_id")) {
                    f.store(true, Ordering::Relaxed);
                }
                Ok(json!({"ok": true}))
            }
            "resource.get" => {
                let r = self.db.resource(need_str(p, "id")?).ok_or("资源不存在")?;
                Ok(json!(r))
            }
            "resource.check" => {
                let id = need_str(p, "id")?;
                let st = checker::check(self, id)?;
                let r = self.db.resource(id);
                Ok(json!({"id": id, "health_status": st, "seeders": r.as_ref().and_then(|r| r.seeders), "leechers": r.as_ref().and_then(|r| r.leechers)}))
            }
            "link.get" => {
                let id = need_str(p, "id")?;
                let d = delivery::get_link(self, id)?;
                if p["wait"].as_bool().unwrap_or(false) && d.status == "RUNNING" {
                    let secs = p["timeout"].as_u64().unwrap_or(100).clamp(5, 300);
                    return Ok(json!(self.wait_delivery(&d.id, Duration::from_secs(secs)).unwrap_or(d)));
                }
                Ok(json!(d))
            }
            "delivery.get" => {
                let d = self.db.delivery(need_str(p, "id")?).ok_or("转存记录不存在")?;
                Ok(json!(d))
            }
            "delivery.list" => Ok(json!(self.db.deliveries(p["limit"].as_u64().unwrap_or(50) as usize))),
            "link.parse" => {
                let text = need_str(p, "text")?;
                let links: Vec<Value> = links::extract_links(text, &[])
                    .into_iter()
                    .map(|l| {
                        let name = links::provider(&l.provider).map(|x| x.full_name).unwrap_or("");
                        json!({"provider": l.provider, "provider_name": name, "url": l.url, "password": l.password, "share_id": l.share_id})
                    })
                    .collect();
                Ok(json!({"links": links}))
            }
            "qr.encode" => {
                let text = need_str(p, "text")?;
                let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).map_err(|e| e.to_string())?;
                let w = code.width();
                let colors = code.to_colors();
                let rows: Vec<String> = colors
                    .chunks(w)
                    .map(|row| row.iter().map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' }).collect())
                    .collect();
                Ok(json!({"size": w, "rows": rows}))
            }
            "channels.list" => Ok(json!(self.db.channels(false))),
            "channels.add" => {
                let id = normalize_channel(need_str(p, "id")?)?;
                let name = p["name"].as_str().map(str::trim).filter(|x| !x.is_empty()).unwrap_or(&id).to_string();
                self.db.add_channel(&id, &name)?;
                telegram::clear_cache();
                Ok(json!(self.db.channels(false)))
            }
            "channels.remove" => {
                let id = normalize_channel(need_str(p, "id")?)?;
                if !self.db.remove_channel(&id)? {
                    return Err(format!("没有这个频道：{id}"));
                }
                telegram::clear_cache();
                Ok(json!(self.db.channels(false)))
            }
            "channels.set_enabled" => {
                let id = normalize_channel(need_str(p, "id")?)?;
                let en = p["enabled"].as_bool().ok_or("缺少参数 enabled")?;
                if !self.db.set_channel_enabled(&id, en)? {
                    return Err(format!("没有这个频道：{id}"));
                }
                Ok(json!(self.db.channels(false)))
            }
            "channels.test" => {
                let id = normalize_channel(need_str(p, "id")?)?;
                match telegram::search_channel(self, &id, "") {
                    Ok(items) => Ok(json!({"ok": true, "resources": items.len()})),
                    Err(e) => Ok(json!({"ok": false, "error": e})),
                }
            }
            "channels.reset" => {
                for c in self.db.channels(false) {
                    let _ = self.db.remove_channel(&c.id);
                }
                for id in db::DEFAULT_CHANNELS {
                    self.db.add_channel(id, id)?;
                }
                telegram::clear_cache();
                Ok(json!(self.db.channels(false)))
            }
            "sites.list" => Ok(self.sites_list()),
            "sites.set_enabled" => {
                let id = need_str(p, "id")?;
                if sites::find(id).is_none() {
                    return Err(format!("没有这个网站来源：{id}"));
                }
                let en = p["enabled"].as_bool().ok_or("缺少参数 enabled")?;
                let mut d = self.disabled_sites();
                d.retain(|x| x != id);
                if !en {
                    d.push(id.to_string());
                }
                self.db.set_setting("sites_disabled", &json!(d))?;
                sites::clear_cache();
                Ok(self.sites_list())
            }
            "settings.get" => Ok(self.settings()),
            "settings.set" => self.update_settings(p),
            "drives.list" => Ok(delivery::drives(self)),
            "drives.set" => delivery::set_drive(self, p),
            "drives.test" => delivery::test_drive(self, need_str(p, "provider")?),
            "history.list" => Ok(json!(self.db.history(p["limit"].as_u64().unwrap_or(20) as usize))),
            "history.clear" => {
                self.db.clear_history(p["keyword"].as_str());
                Ok(json!({"ok": true}))
            }
            "index.stats" => Ok(self.db.index_stats()),
            "index.clear" => {
                let n = self.db.clear_index()?;
                telegram::clear_cache();
                Ok(json!({"removed": n}))
            }
            "mcp.status" => Ok(self.mcp_status()),
            "mcp.start" => {
                let port = p["port"].as_u64().map(|x| x as u16);
                mcp::start_http(self, port)?;
                Ok(self.mcp_status())
            }
            "mcp.stop" => {
                mcp::stop_http(self, true);
                Ok(self.mcp_status())
            }
            "mcp.reset_token" => {
                mcp::reset_token(self)?;
                Ok(self.mcp_status())
            }
            "mcp.autostart" => {
                // 界面启动时调用：上次开着的就重新打开
                if mcp::http_config(self).0 {
                    let _ = mcp::start_http(self, None);
                }
                Ok(self.mcp_status())
            }
            "update.status" => Ok(self.update_info()),
            "update.check" => Ok(self.update_info_with(self.update.check())),
            "update.download" => self.update.download().map(|v| self.update_info_with(v)),
            "update.cancel" => Ok(self.update_info_with(self.update.cancel())),
            "update.dismiss" => Ok(self.update_info_with(self.update.dismiss())),
            "update.install" => self.update.install(p["relaunch"].as_bool().unwrap_or(true)),
            "update.autostart" => {
                self.update_autostart();
                Ok(self.update_info())
            }
            _ => Err(format!("未知方法：{method}")),
        }
    }

    fn update_auto_check(&self) -> bool {
        self.db.get_setting("app").and_then(|v| v["update_auto_check"].as_bool()).unwrap_or(true)
    }

    /// UpdateInfo 加上自动检查开关
    fn update_info_with(&self, mut v: Value) -> Value {
        v["auto_check"] = json!(self.update_auto_check());
        v
    }

    fn update_info(&self) -> Value {
        self.update_info_with(self.update.info())
    }

    /// 界面启动时调用一次：8 秒后检查一次，之后每 24 小时一次（关闭自动检查时不查）
    fn update_autostart(&'static self) {
        if self.update_auto.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            let mut last: Option<Instant> = None;
            loop {
                if self.update_auto_check() && last.is_none_or(|t| t.elapsed() >= Duration::from_secs(24 * 3600)) {
                    self.update.check();
                    last = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_secs(600));
            }
        });
    }

    pub fn mcp_status(&self) -> Value {
        mcp::status(self)
    }
}

fn providers_param(p: &Value) -> Vec<String> {
    match &p["providers"] {
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Value::String(s) if !s.is_empty() => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => vec![],
    }
}

/// 接受 频道名 / @频道名 / https://t.me/频道名 / https://t.me/s/频道名
pub fn normalize_channel(raw: &str) -> Result<String, String> {
    let mut s = raw.trim().trim_start_matches('@').to_string();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    for prefix in ["t.me/s/", "t.me/", "telegram.me/s/", "telegram.me/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    let s = s.split(['/', '?', '#']).next().unwrap_or("").to_string();
    let ok = (4..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        return Err(format!("频道名不对：{raw}（只能是 Telegram 公开频道的用户名，例如 QuarkFree）"));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    #[test]
    fn channel_names() {
        assert_eq!(super::normalize_channel("https://t.me/s/QuarkFree?q=1").unwrap(), "QuarkFree");
        assert_eq!(super::normalize_channel("@wpan8").unwrap(), "wpan8");
        assert!(super::normalize_channel("a b").is_err());
    }
}
