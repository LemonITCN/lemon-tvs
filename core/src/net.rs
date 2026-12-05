//! 出站 HTTP：同步 ureq，按设置走 系统代理 / 不用代理 / 自定义代理。
//! 系统代理在内核里自己识别（环境变量 → macOS scutil → Windows 注册表 → GNOME gsettings），
//! 所以命令行 / MCP 进程与图形界面用的是同一套规则。

use std::io::Read;
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const UA_BROWSER: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

#[derive(Clone, Debug, PartialEq)]
pub enum ProxyMode {
    System,
    None,
    Custom(String),
}

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: String,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.body).map_err(|_| "返回的不是 JSON（可能是验证页面）".to_string())
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: Vec<(&'a str, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_bytes: u64,
    pub follow_redirects: bool,
}

impl<'a> Request<'a> {
    pub fn get(url: &'a str) -> Self {
        Request {
            method: "GET",
            url,
            headers: vec![],
            body: None,
            timeout: Duration::from_secs(15),
            max_bytes: 8 * 1024 * 1024,
            follow_redirects: true,
        }
    }
    pub fn post_json(url: &'a str, body: &serde_json::Value) -> Self {
        let mut r = Self::get(url);
        r.method = "POST";
        r.headers.push(("Content-Type", "application/json".into()));
        r.body = Some(serde_json::to_vec(body).unwrap_or_default());
        r
    }
    pub fn post_form(url: &'a str, form: &[(&str, String)]) -> Self {
        let mut r = Self::get(url);
        r.method = "POST";
        r.headers.push(("Content-Type", "application/x-www-form-urlencoded".into()));
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form.iter().map(|(k, v)| (*k, v.as_str()))).finish();
        r.body = Some(body.into_bytes());
        r
    }
    pub fn header(mut self, k: &'a str, v: impl Into<String>) -> Self {
        self.headers.push((k, v.into()));
        self
    }
    pub fn timeout(mut self, secs: u64) -> Self {
        self.timeout = Duration::from_secs(secs);
        self
    }
}

struct AgentCache {
    proxy: Option<String>,
    follow: bool,
    agent: ureq::Agent,
}

static AGENTS: LazyLock<Mutex<Vec<AgentCache>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static MODE: LazyLock<Mutex<ProxyMode>> = LazyLock::new(|| Mutex::new(ProxyMode::System));
static SYSTEM: LazyLock<Mutex<(Option<Instant>, Option<String>)>> = LazyLock::new(|| Mutex::new((None, None)));

pub fn set_proxy_mode(mode: ProxyMode) {
    *MODE.lock().unwrap() = mode;
}

/// 当前实际使用的代理地址（None 表示直连）
pub fn effective_proxy() -> Option<String> {
    let mode = MODE.lock().unwrap().clone();
    match mode {
        ProxyMode::None => None,
        ProxyMode::Custom(u) => Some(u).filter(|u| !u.trim().is_empty()).map(|u| normalize_proxy(&u)),
        ProxyMode::System => system_proxy(),
    }
}

fn normalize_proxy(u: &str) -> String {
    let u = u.trim();
    if u.contains("://") {
        u.to_string()
    } else {
        format!("http://{u}")
    }
}

/// 系统代理，60 秒缓存
pub fn system_proxy() -> Option<String> {
    let mut g = SYSTEM.lock().unwrap();
    if let Some(at) = g.0 {
        if at.elapsed() < Duration::from_secs(60) {
            return g.1.clone();
        }
    }
    let v = detect_system_proxy();
    *g = (Some(Instant::now()), v.clone());
    v
}

fn env_proxy() -> Option<String> {
    for k in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return Some(normalize_proxy(&v));
            }
        }
    }
    None
}

fn run(cmd: &str, args: &[&str]) -> Option<String> {
    let mut c = Command::new(cmd);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = c.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn detect_system_proxy() -> Option<String> {
    if let Some(p) = env_proxy() {
        return Some(p);
    }
    #[cfg(target_os = "macos")]
    {
        let out = run("/usr/sbin/scutil", &["--proxy"])?;
        let get = |k: &str| {
            out.lines().find_map(|l| {
                let l = l.trim();
                let (a, b) = l.split_once(" : ")?;
                (a.trim() == k).then(|| b.trim().to_string())
            })
        };
        for (en, host, port, scheme) in [
            ("HTTPSEnable", "HTTPSProxy", "HTTPSPort", "http"),
            ("HTTPEnable", "HTTPProxy", "HTTPPort", "http"),
            ("SOCKSEnable", "SOCKSProxy", "SOCKSPort", "socks5"),
        ] {
            if get(en).as_deref() == Some("1") {
                if let (Some(h), Some(p)) = (get(host), get(port)) {
                    return Some(format!("{scheme}://{h}:{p}"));
                }
            }
        }
        None
    }
    #[cfg(windows)]
    {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let en = run("reg", &["query", key, "/v", "ProxyEnable"])?;
        if !en.contains("0x1") {
            return None;
        }
        let srv = run("reg", &["query", key, "/v", "ProxyServer"])?;
        let value = srv.lines().find(|l| l.contains("ProxyServer"))?.split("REG_SZ").nth(1)?.trim().to_string();
        if !value.contains('=') {
            return Some(normalize_proxy(&value));
        }
        let parts: Vec<(&str, &str)> = value.split(';').filter_map(|p| p.split_once('=')).collect();
        for (want, scheme) in [("https", "http"), ("http", "http"), ("socks", "socks5")] {
            if let Some((_, v)) = parts.iter().find(|(k, _)| k.eq_ignore_ascii_case(want)) {
                return Some(format!("{scheme}://{}", v.trim()));
            }
        }
        None
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mode = run("gsettings", &["get", "org.gnome.system.proxy", "mode"])?;
        if !mode.contains("manual") {
            return None;
        }
        for (schema, scheme) in [("org.gnome.system.proxy.https", "http"), ("org.gnome.system.proxy.http", "http"), ("org.gnome.system.proxy.socks", "socks5")] {
            let host = run("gsettings", &["get", schema, "host"]).unwrap_or_default();
            let host = host.trim().trim_matches('\'').to_string();
            let port = run("gsettings", &["get", schema, "port"]).unwrap_or_default();
            let port = port.trim().to_string();
            if !host.is_empty() && port != "0" && !port.is_empty() {
                return Some(format!("{scheme}://{host}:{port}"));
            }
        }
        None
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// 本机地址（127.0.0.1 / localhost / ::1）不走代理
fn is_loopback(u: &str) -> bool {
    url::Url::parse(u).ok().and_then(|x| x.host_str().map(|h| matches!(h, "127.0.0.1" | "localhost" | "[::1]" | "::1"))).unwrap_or(false)
}

fn agent_for(url: &str, follow: bool) -> Result<ureq::Agent, String> {
    agent(follow, is_loopback(url))
}

fn agent(follow: bool, direct: bool) -> Result<ureq::Agent, String> {
    let proxy = if direct { None } else { effective_proxy() };
    let mut cache = AGENTS.lock().unwrap();
    if let Some(a) = cache.iter().find(|a| a.proxy == proxy && a.follow == follow) {
        return Ok(a.agent.clone());
    }
    let p = match &proxy {
        Some(u) => Some(ureq::Proxy::new(u).map_err(|e| format!("代理地址无效：{e}"))?),
        None => None,
    };
    let config = ureq::Agent::config_builder()
        .proxy(p)
        .http_status_as_error(false)
        .max_redirects(if follow { 8 } else { 0 })
        .user_agent("LemonTVs/1.0")
        .build();
    let a: ureq::Agent = config.into();
    cache.retain(|c| c.proxy == proxy || c.proxy.is_none());
    cache.push(AgentCache { proxy, follow, agent: a.clone() });
    Ok(a)
}

pub fn send(req: Request) -> Result<Response, String> {
    let a = agent_for(req.url, req.follow_redirects)?;
    let mut b = ureq::http::Request::builder().method(req.method).uri(req.url);
    let mut has_ua = false;
    let mut has_accept = false;
    for (k, v) in &req.headers {
        has_ua |= k.eq_ignore_ascii_case("user-agent");
        has_accept |= k.eq_ignore_ascii_case("accept");
        b = b.header(*k, v.as_str());
    }
    if !has_ua {
        b = b.header("User-Agent", "LemonTVs/1.0 (desktop)");
    }
    if !has_accept {
        b = b.header("Accept", "application/json,text/html;q=0.9,*/*;q=0.8");
    }
    let body = req.body.unwrap_or_default();
    let http_req = b.body(body).map_err(|e| e.to_string())?;
    let config = a.configure_request(http_req).timeout_global(Some(req.timeout)).build();
    let resp = a.run(config).map_err(friendly_error)?;
    let status = resp.status().as_u16();
    let content_type =
        resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let mut body = Vec::new();
    let reader = resp.into_body().into_reader();
    reader.take(req.max_bytes + 1).read_to_end(&mut body).map_err(|e| friendly_error(ureq::Error::Io(e)))?;
    if body.len() as u64 > req.max_bytes {
        return Err("上游响应过大".into());
    }
    Ok(Response { status, body, content_type })
}

/// 流式下载（大文件）：每读到一块交给 `on_chunk`，它返回 Err 时中止（取消、超出大小等）。
/// 返回 HTTP 状态码；非 2xx 时不读正文。连接 15 秒、等响应头 30 秒、整体最长 `total` 时长。
pub fn download(url: &str, total: Duration, on_chunk: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<u16, String> {
    let a = agent_for(url, true)?;
    let http_req = ureq::http::Request::builder()
        .method("GET")
        .uri(url)
        .header("User-Agent", "LemonTVs/1.0 (desktop)")
        .header("Accept", "*/*")
        .header("Cache-Control", "no-cache")
        .body(Vec::<u8>::new())
        .map_err(|e| e.to_string())?;
    let config = a
        .configure_request(http_req)
        .timeout_global(Some(total))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build();
    let resp = a.run(config).map_err(friendly_error)?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Ok(status);
    }
    let mut reader = resp.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| friendly_error(ureq::Error::Io(e)))?;
        if n == 0 {
            break;
        }
        on_chunk(&buf[..n])?;
    }
    Ok(status)
}

fn friendly_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "连接超时（检查网络或代理设置）".into(),
        ureq::Error::HostNotFound => "域名解析失败（检查网络或代理设置）".into(),
        ureq::Error::ConnectionFailed => "连接失败（检查网络或代理设置）".into(),
        ureq::Error::Io(io) => format!("网络错误：{io}"),
        other => format!("网络错误：{other}"),
    }
}

/// 有限并发地处理一组任务（线程池），`f` 在工作线程里执行
pub fn map_concurrent<T: Sync, F: Fn(&T) + Sync>(items: &[T], limit: usize, f: F) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..limit.min(items.len()).max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= items.len() {
                    break;
                }
                f(&items[i]);
            });
        }
    });
}
