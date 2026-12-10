//! 无头版 Web 端（docs/web.md）：内嵌网页 + /api/call 转发内核方法 + /api/events 推送内核事件。
//! 设置在 <数据目录>/web.json，`serve` 每 2 秒看一次，菜单或命令改了不用重启就生效。

use lemon_tvs_core::util::random_hex;
use lemon_tvs_core::Core;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod assets {
    include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));
}

pub const DEFAULT_PORT: u16 = 17320;
const ITERATIONS: u32 = 100_000;
const SESSION_SECS: u64 = 30 * 24 * 3600;
const MAX_FAILS: u32 = 5;
const LOCK_SECS: u64 = 300;
const MAX_CONNS: usize = 64;
const MAX_STREAMS: usize = 16;
const MAX_BODY: usize = 1 << 20;

// ---------- 设置 ----------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub password_hash: String,
    #[serde(default)]
    pub salt: String,
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

impl Default for Config {
    fn default() -> Self {
        Config { enabled: false, port: DEFAULT_PORT, password_hash: String::new(), salt: String::new() }
    }
}

impl Config {
    pub fn has_password(&self) -> bool {
        !self.password_hash.is_empty() && !self.salt.is_empty()
    }

    pub fn verify(&self, password: &str) -> bool {
        self.has_password() && constant_eq(hash_password(password, &self.salt).as_bytes(), self.password_hash.as_bytes())
    }
}

fn config_path(dir: &Path) -> PathBuf {
    dir.join("web.json")
}

fn sessions_path(dir: &Path) -> PathBuf {
    dir.join("web-sessions.json")
}

pub fn load(dir: &Path) -> Config {
    std::fs::read(config_path(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(dir: &Path, c: &Config) -> Result<(), String> {
    write_private(&config_path(dir), &serde_json::to_vec_pretty(c).unwrap_or_default()).map_err(|e| format!("保存 Web 端设置失败：{e}"))
}

/// 设访问密码；所有已登录的浏览器都要重新登录
pub fn set_password(dir: &Path, password: &str) -> Result<(), String> {
    check_password(password)?;
    let mut c = load(dir);
    c.salt = random_hex(16);
    c.password_hash = hash_password(password, &c.salt);
    save(dir, &c)?;
    write_private(&sessions_path(dir), b"{}").map_err(|e| format!("清除登录状态失败：{e}"))
}

pub fn check_password(p: &str) -> Result<(), String> {
    if p.chars().count() < 6 {
        return Err("访问密码至少 6 位".into());
    }
    if p.len() > 256 {
        return Err("访问密码太长".into());
    }
    Ok(())
}

pub fn check_port(p: u16) -> Result<(), String> {
    if p < 1024 {
        return Err("端口请用 1024～65535（小于 1024 的端口需要 root）".into());
    }
    Ok(())
}

fn write_private(p: &Path, b: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension(format!("tmp-{}", random_hex(4)));
    std::fs::write(&tmp, b)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, p).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

// ---------- 密码（PBKDF2-HMAC-SHA256） ----------

fn hmac_keys(key: &[u8]) -> (Sha256, Sha256) {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    (inner, outer)
}

pub fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let (inner, outer) = hmac_keys(password);
    let mac = |m: &[u8]| -> [u8; 32] {
        let mut a = inner.clone();
        a.update(m);
        let mut b = outer.clone();
        b.update(a.finalize());
        b.finalize().into()
    };
    let mut s = salt.to_vec();
    s.extend_from_slice(&1u32.to_be_bytes());
    let mut u = mac(&s);
    let mut t = u;
    for _ in 1..iterations.max(1) {
        u = mac(&u);
        for (x, y) in t.iter_mut().zip(u.iter()) {
            *x ^= y;
        }
    }
    t
}

fn hash_password(password: &str, salt: &str) -> String {
    hex(&pbkdf2_sha256(password.as_bytes(), salt.as_bytes(), ITERATIONS))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------- 访问地址 ----------

/// 本机在局域网里的地址（取去往外网时用的那块网卡，不真的发包）
pub fn lan_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("223.5.5.5:53").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub fn urls(port: u16) -> Vec<String> {
    let mut v = vec![];
    if let Some(ip) = lan_ip() {
        v.push(format!("http://{ip}:{port}"));
    }
    v.push(format!("http://127.0.0.1:{port}"));
    v
}

// ---------- 服务 ----------

struct Sessions {
    mtime: Option<SystemTime>,
    map: HashMap<String, u64>,
}

struct State {
    core: &'static Core,
    dir: PathBuf,
    cfg: Mutex<Config>,
    sessions: Mutex<Sessions>,
    fails: Mutex<HashMap<IpAddr, (u32, Option<Instant>)>>,
    login: Mutex<()>,
    subs: Mutex<Vec<mpsc::Sender<String>>>,
    conns: AtomicUsize,
}

impl State {
    fn reload_sessions(&self) {
        let p = sessions_path(&self.dir);
        let mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        let mut s = self.sessions.lock().unwrap();
        if s.mtime != mtime || mtime.is_none() {
            s.map = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            s.mtime = mtime;
        }
    }

    fn save_sessions(&self, s: &mut Sessions) {
        let now = unix_now();
        s.map.retain(|_, exp| *exp > now);
        let p = sessions_path(&self.dir);
        if let Err(e) = write_private(&p, &serde_json::to_vec(&s.map).unwrap_or_default()) {
            eprintln!("保存登录状态失败：{e}");
        }
        s.mtime = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
    }

    fn authed(&self, cookie: &str) -> Option<String> {
        let token = cookie.split(';').filter_map(|kv| kv.trim().strip_prefix("ltv_session=")).next()?.trim();
        if token.len() != 64 {
            return None;
        }
        let key = hex(&Sha256::digest(token.as_bytes()));
        self.reload_sessions();
        let s = self.sessions.lock().unwrap();
        s.map.get(&key).filter(|exp| **exp > unix_now()).map(|_| key)
    }

    fn broadcast(&self, ev: &Value) {
        let msg = ev.to_string();
        self.subs.lock().unwrap().retain(|tx| tx.send(msg.clone()).is_ok());
    }
}

/// 前台常驻运行：Web 端（开启时）+ MCP HTTP（开启时）+ 每天检查更新。不返回。
pub fn serve(core: &'static Core) -> ! {
    let st = Arc::new(State {
        core,
        dir: core.data_dir.clone(),
        cfg: Mutex::new(load(&core.data_dir)),
        sessions: Mutex::new(Sessions { mtime: None, map: HashMap::new() }),
        fails: Mutex::new(HashMap::new()),
        login: Mutex::new(()),
        subs: Mutex::new(vec![]),
        conns: AtomicUsize::new(0),
    });
    {
        let st = st.clone();
        core.set_event_sink(Some(Box::new(move |ev: &Value| st.broadcast(ev))));
    }
    let _ = core.call("mcp.autostart", &json!({}));
    let _ = core.call("update.autostart", &json!({}));
    eprintln!("柠檬影视库 {} 已启动，数据目录 {}", lemon_tvs_core::VERSION, core.data_dir.display());

    let under_service = std::env::var_os("INVOCATION_ID").is_some();
    let exe = std::env::current_exe().ok();
    let exe_id = exe.as_deref().and_then(file_id);

    let mut running: Option<(u16, Arc<AtomicBool>)> = None;
    let mut last_err = String::new();
    let mut warned_no_password = false;
    loop {
        let cfg = load(&st.dir);
        *st.cfg.lock().unwrap() = cfg.clone();
        if cfg.enabled && !cfg.has_password() && !warned_no_password {
            eprintln!("Web 端已开启但还没有设访问密码，暂不提供：运行 lemon-tvs web password 设置");
            warned_no_password = true;
        }
        let want = (cfg.enabled && cfg.has_password()).then_some(cfg.port);
        if running.as_ref().map(|r| r.0) != want {
            if let Some((port, stop)) = running.take() {
                stop.store(true, Ordering::Relaxed);
                eprintln!("Web 端已关闭（端口 {port}）");
            }
            if let Some(port) = want {
                match listen(st.clone(), port) {
                    Ok(stop) => {
                        eprintln!("Web 端已开启：{}", urls(port).join("  "));
                        running = Some((port, stop));
                        last_err.clear();
                    }
                    Err(e) => {
                        if e != last_err {
                            eprintln!("{e}");
                            last_err = e;
                        }
                    }
                }
            }
        }
        // 系统服务：程序文件被替换成新版本（菜单里的「检查更新」、update install）后退出，由 systemd 用新程序拉起
        if under_service {
            if let (Some(p), Some(id)) = (exe.as_deref(), exe_id) {
                if file_id(p).is_some_and(|now| now != id) {
                    eprintln!("程序已更新，退出后由系统服务重新启动");
                    std::process::exit(0);
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(unix)]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs()))
}

fn listen(st: Arc<State>, port: u16) -> Result<Arc<AtomicBool>, String> {
    // 先试双栈（IPv4 与 IPv6 都能连），系统关了 IPv6 时只听 IPv4
    let l = TcpListener::bind(("::", port))
        .or_else(|_| TcpListener::bind(("0.0.0.0", port)))
        .map_err(|e| format!("Web 端端口 {port} 无法监听：{e}（换个端口：lemon-tvs web port <端口>）"))?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || loop {
        if flag.load(Ordering::Relaxed) {
            return;
        }
        match l.accept() {
            Ok((s, addr)) => {
                let _ = s.set_nonblocking(false);
                if st.conns.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
                    st.conns.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let st = st.clone();
                let ip = addr.ip().to_canonical();
                std::thread::spawn(move || {
                    serve_conn(&st, s, ip);
                    st.conns.fetch_sub(1, Ordering::SeqCst);
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    });
    Ok(stop)
}

struct Req {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Req {
    fn header(&self, k: &str) -> &str {
        self.headers.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str()).unwrap_or("")
    }
}

fn read_req(r: &mut BufReader<TcpStream>) -> Option<Req> {
    let mut line = String::new();
    if r.read_line(&mut line).ok()? == 0 || line.len() > 8192 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 || h.len() > 8192 {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
        if headers.len() > 100 {
            return None;
        }
    }
    let mut req = Req { method, path, headers, body: vec![] };
    let len: usize = req.header("content-length").parse().unwrap_or(0);
    if len > MAX_BODY {
        return None;
    }
    req.body = vec![0u8; len];
    r.read_exact(&mut req.body).ok()?;
    Some(req)
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8], extra: &str) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        429 => "Too Many Requests",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{extra}\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    s.flush()
}

fn json_resp(s: &mut TcpStream, code: u16, v: &Value, extra: &str) -> std::io::Result<()> {
    respond(s, code, "application/json; charset=utf-8", v.to_string().as_bytes(), &format!("Cache-Control: no-store\r\n{extra}"))
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn etag(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b {
        h ^= *x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("\"{}-{h:016x}\"", lemon_tvs_core::VERSION)
}

const PAGE_HEADERS: &str = "X-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\n";

/// 带 Origin 的请求要求与 Host 一致（防别的网站在浏览器里替用户调用）
fn same_origin(req: &Req) -> bool {
    let origin = req.header("origin");
    if origin.is_empty() {
        return true;
    }
    let host = req.header("host");
    let o = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")).unwrap_or("");
    !host.is_empty() && o.eq_ignore_ascii_case(host)
}

fn serve_conn(st: &Arc<State>, stream: TcpStream, ip: IpAddr) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Ok(mut w) = stream.try_clone() else { return };
    let mut r = BufReader::new(stream);
    while let Some(req) = read_req(&mut r) {
        let keep = !req.header("connection").eq_ignore_ascii_case("close");
        let path = req.path.split('?').next().unwrap_or("").to_string();
        let res = if path.starts_with("/api/") {
            if !same_origin(&req) {
                json_resp(&mut w, 403, &json!({"ok": false, "error": "来源不允许"}), "")
            } else if req.method == "POST" && req.header("x-ltv") != "1" {
                json_resp(&mut w, 403, &json!({"ok": false, "error": "缺少请求头 X-LTV"}), "")
            } else {
                match api(st, &req, &path, ip, &mut w) {
                    Ok(true) => return, // 连接已交给事件流或需要关闭
                    Ok(false) => Ok(()),
                    Err(e) => Err(e),
                }
            }
        } else if req.method != "GET" && req.method != "HEAD" {
            respond(&mut w, 405, "text/plain", b"", "Allow: GET\r\n")
        } else {
            let name = if path == "/" || path == "/index.html" { Some("index.html") } else { path.strip_prefix("/assets/") };
            match name.and_then(|n| assets::FILES.iter().find(|(p, _)| *p == n)) {
                Some((p, body)) => {
                    let tag = etag(body);
                    let extra = format!("Cache-Control: no-cache\r\nETag: {tag}\r\n{}", if *p == "index.html" { PAGE_HEADERS } else { "" });
                    if req.header("if-none-match") == tag {
                        respond(&mut w, 304, mime(p), b"", &extra).map(|_| ())
                    } else if req.method == "HEAD" {
                        respond(&mut w, 200, mime(p), b"", &extra)
                    } else {
                        respond(&mut w, 200, mime(p), body, &extra)
                    }
                }
                None => respond(&mut w, 404, "text/plain; charset=utf-8", "找不到".as_bytes(), ""),
            }
        };
        if res.is_err() || !keep {
            return;
        }
    }
}

/// 返回 Ok(true) 表示连接不再继续处理后续请求
fn api(st: &Arc<State>, req: &Req, path: &str, ip: IpAddr, w: &mut TcpStream) -> std::io::Result<bool> {
    let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
    match (req.method.as_str(), path) {
        ("GET", "/api/session") => {
            let ok = st.authed(req.header("cookie")).is_some();
            json_resp(w, 200, &json!({"authenticated": ok, "version": lemon_tvs_core::VERSION, "name": "柠檬影视库"}), "")?;
        }
        ("POST", "/api/login") => {
            let pw = body["password"].as_str().unwrap_or("");
            {
                let mut f = st.fails.lock().unwrap();
                if let Some((_, Some(until))) = f.get(&ip) {
                    if *until > Instant::now() {
                        let mins = (until.duration_since(Instant::now()).as_secs() / 60) + 1;
                        let msg = format!("登录失败次数太多，请 {mins} 分钟后再试");
                        drop(f);
                        json_resp(w, 429, &json!({"ok": false, "error": msg}), "")?;
                        return Ok(false);
                    }
                    f.remove(&ip);
                }
            }
            // 同一时间只算一个密码（每次约零点几秒），防止并发登录占满处理器
            let ok = {
                let _g = st.login.lock().unwrap();
                st.cfg.lock().unwrap().clone().verify(pw)
            };
            if !ok {
                let mut f = st.fails.lock().unwrap();
                if f.len() > 10_000 {
                    f.clear();
                }
                let e = f.entry(ip).or_insert((0, None));
                e.0 += 1;
                if e.0 >= MAX_FAILS {
                    *e = (0, Some(Instant::now() + Duration::from_secs(LOCK_SECS)));
                    eprintln!("{ip} 连续 {MAX_FAILS} 次密码错误，锁定 {} 分钟", LOCK_SECS / 60);
                }
                json_resp(w, 401, &json!({"ok": false, "error": "密码不对"}), "")?;
                return Ok(false);
            }
            st.fails.lock().unwrap().remove(&ip);
            let token = random_hex(32);
            st.reload_sessions();
            {
                let mut s = st.sessions.lock().unwrap();
                s.map.insert(hex(&Sha256::digest(token.as_bytes())), unix_now() + SESSION_SECS);
                st.save_sessions(&mut s);
            }
            let cookie = format!("Set-Cookie: ltv_session={token}; Path=/; Max-Age={SESSION_SECS}; HttpOnly; SameSite=Strict\r\n");
            json_resp(w, 200, &json!({"ok": true}), &cookie)?;
        }
        ("POST", "/api/logout") => {
            if let Some(key) = st.authed(req.header("cookie")) {
                let mut s = st.sessions.lock().unwrap();
                s.map.remove(&key);
                st.save_sessions(&mut s);
            }
            json_resp(w, 200, &json!({"ok": true}), "Set-Cookie: ltv_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict\r\n")?;
        }
        ("POST", "/api/call") => {
            if st.authed(req.header("cookie")).is_none() {
                json_resp(w, 401, &json!({"ok": false, "error": "请先登录"}), "")?;
                return Ok(false);
            }
            let method = body["method"].as_str().unwrap_or("");
            let params = if body["params"].is_null() { json!({}) } else { body["params"].clone() };
            let r = st.core.call(method, &params);
            let quit = method == "update.install" && r.as_ref().is_ok_and(|v| v["action"] == "quit");
            let v = match r {
                Ok(v) => json!({"ok": true, "result": v}),
                Err(e) => json!({"ok": false, "error": e}),
            };
            json_resp(w, 200, &v, if quit { "Connection: close\r\n" } else { "" })?;
            if quit {
                // 替换程序等本进程退出后安装；系统服务由 systemd 用新程序拉起
                eprintln!("开始安装新版本，退出");
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(300));
                    std::process::exit(0);
                });
                return Ok(true);
            }
        }
        ("GET", "/api/events") => {
            let Some(key) = st.authed(req.header("cookie")) else {
                json_resp(w, 401, &json!({"ok": false, "error": "请先登录"}), "")?;
                return Ok(false);
            };
            let (tx, rx) = mpsc::channel::<String>();
            {
                let mut subs = st.subs.lock().unwrap();
                if subs.len() >= MAX_STREAMS {
                    subs.remove(0); // 挤掉最早的一个（多半是已经关掉的页面）
                }
                subs.push(tx);
            }
            w.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nX-Accel-Buffering: no\r\nConnection: keep-alive\r\n\r\n: ok\n\n")?;
            w.flush()?;
            loop {
                let chunk = match rx.recv_timeout(Duration::from_secs(20)) {
                    Ok(m) => format!("data: {m}\n\n"),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // 改了密码或退出登录后断开
                        st.reload_sessions();
                        if !st.sessions.lock().unwrap().map.get(&key).is_some_and(|exp| *exp > unix_now()) {
                            return Ok(true);
                        }
                        ": ping\n\n".to_string()
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(true),
                };
                if w.write_all(chunk.as_bytes()).and_then(|_| w.flush()).is_err() {
                    return Ok(true);
                }
            }
        }
        (_, "/api/session" | "/api/login" | "/api/logout" | "/api/call" | "/api/events") => {
            json_resp(w, 405, &json!({"ok": false, "error": "方法不对"}), "")?;
        }
        _ => {
            json_resp(w, 404, &json!({"ok": false, "error": "找不到"}), "")?;
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_vectors() {
        // RFC 7914 / 常见 PBKDF2-HMAC-SHA256 测试向量
        assert_eq!(hex(&pbkdf2_sha256(b"password", b"salt", 1)), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
        assert_eq!(hex(&pbkdf2_sha256(b"password", b"salt", 4096)), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
    }

    #[test]
    fn password_roundtrip() {
        let d = std::env::temp_dir().join(format!("ltv-web-{}", random_hex(4)));
        assert!(set_password(&d, "12345").is_err());
        set_password(&d, "secret-pass").unwrap();
        let c = load(&d);
        assert!(c.verify("secret-pass"));
        assert!(!c.verify("secret-pas"));
        assert_eq!(c.port, DEFAULT_PORT);
        let _ = std::fs::remove_dir_all(d);
    }
}
