//! MCP 服务：把全部功能暴露成工具。
//! - stdio：命令行 `lemon-tvs mcp`（AI 客户端把它当子进程启动），见 cli。
//! - HTTP：图形界面里打开后在 127.0.0.1 上监听（Streamable HTTP，只回 JSON），必须带 `Authorization: Bearer <令牌>`。

use crate::Core;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 17321;
const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

struct Tool {
    name: &'static str,
    method: &'static str,
    title: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    read_only: bool,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}
fn empty() -> Value {
    obj(json!({}), &[])
}
fn id_only() -> Value {
    obj(json!({"id": {"type": "string", "description": "资源 ID（search_resources 返回的 id）"}}), &["id"])
}
fn channel_id() -> Value {
    obj(json!({"id": {"type": "string", "description": "Telegram 公开频道用户名，或 https://t.me/<频道> 链接"}}), &["id"])
}
fn provider_ids() -> Value {
    json!(crate::links::PROVIDERS.iter().map(|p| p.id).collect::<Vec<_>>())
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "search_resources",
        method: "search",
        title: "搜索网盘资源",
        description: "按关键词搜索公开分享的网盘资源和磁力 / ED2K 下载地址（本地索引 + 已启用的 Telegram 公开频道 + 影视 / 盘搜 / 种子网站）。默认先检测有效性：网盘只给确认有效的；磁力向公共 Tracker 查做种人数，无人做种的不返回。返回每条资源的 id、标题、说明、网盘、原始链接与提取码、来源与更新时间、有效性状态，磁力另有 size（大小）、seeders / leechers（做种 / 下载中人数）。关键词要出现在标题或 #标签里（只在简介里提到的不算）；多个词用空格分隔，每个词都要命中。只要下载地址时 providers 传 [\"magnet\", \"ed2k\"]。",
        schema: || {
            obj(
                json!({
                    "query": {"type": "string", "description": "关键词，例如 \"凡人修仙传 4K\""},
                    "providers": {"type": "array", "items": {"type": "string", "enum": provider_ids()}, "description": "只要这些网盘，留空为全部；magnet、ed2k 是下载类"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 2000, "description": "最多返回条数，默认用设置里的结果上限"}
                }),
                &["query"],
            )
        },
        read_only: false,
    },
    Tool { name: "get_resource", method: "resource.get", title: "资源详情", description: "按 id 取一条资源的完整信息（标题、原文说明、原始分享链接、提取码、来源消息地址）。", schema: id_only, read_only: true },
    Tool {
        name: "get_link",
        method: "link.get",
        title: "获取链接",
        description: "获取资源的可用分享链接。若该网盘已配置并启用了自己的账号（list_drives 里 active=true），会先转存到自己的网盘再新建分享并返回新链接（status=READY）；否则直接返回原始分享链接。status 为 PENDING 表示网盘任务结果不确定，不会自动重试，请让用户到网盘里查看。",
        schema: || {
            obj(
                json!({
                    "id": {"type": "string", "description": "资源 ID"},
                    "wait": {"type": "boolean", "description": "转存时是否等到结束再返回，默认 true"},
                    "timeout": {"type": "integer", "minimum": 5, "maximum": 300, "description": "等待秒数，默认 100"}
                }),
                &["id"],
            )
        },
        read_only: false,
    },
    Tool { name: "get_delivery", method: "delivery.get", title: "转存进度", description: "按转存记录 id 查询转存进度与结果。", schema: || obj(json!({"id": {"type": "string"}}), &["id"]), read_only: true },
    Tool { name: "list_deliveries", method: "delivery.list", title: "转存记录", description: "最近的转存记录（新的在前）。", schema: || obj(json!({"limit": {"type": "integer", "minimum": 1, "maximum": 500}}), &[]), read_only: true },
    Tool { name: "check_link", method: "resource.check", title: "检测链接有效性", description: "检测资源的分享链接是否还有效，返回 VALID（可用）/ INVALID（失效）/ LOCKED（需要提取码或提取码不对）/ UNKNOWN（网络失败、限流或 ED2K 等无法检测）。磁力是查公共 Tracker 的做种人数：有人做种为 VALID、无人做种为 INVALID，并返回 seeders / leechers。", schema: id_only, read_only: false },
    Tool { name: "parse_share_links", method: "link.parse", title: "解析分享链接", description: "从任意文字中识别网盘分享链接（夸克、百度、迅雷、阿里、UC、天翼、移动、115、123、PikPak、光鸭、磁力、ED2K），取出规范化地址与附近的提取码。", schema: || obj(json!({"text": {"type": "string"}}), &["text"]), read_only: true },
    Tool { name: "list_channels", method: "channels.list", title: "频道列表", description: "列出搜索用的 Telegram 公开频道（是否启用、上次同步、上次错误、已索引资源数）。", schema: empty, read_only: true },
    Tool { name: "add_channel", method: "channels.add", title: "添加频道", description: "添加一个 Telegram 公开频道作为搜索来源（已存在则重新启用）。", schema: || obj(json!({"id": {"type": "string", "description": "频道用户名或 t.me 链接"}, "name": {"type": "string", "description": "显示名，可省略"}}), &["id"]), read_only: false },
    Tool { name: "remove_channel", method: "channels.remove", title: "删除频道", description: "删除一个搜索频道。", schema: channel_id, read_only: false },
    Tool { name: "set_channel_enabled", method: "channels.set_enabled", title: "启用/停用频道", description: "启用或停用一个搜索频道。", schema: || obj(json!({"id": {"type": "string"}, "enabled": {"type": "boolean"}}), &["id", "enabled"]), read_only: false },
    Tool { name: "test_channel", method: "channels.test", title: "测试频道", description: "读取一次频道公开预览，确认能访问（顺便把最新消息加入本地索引）。", schema: channel_id, read_only: false },
    Tool { name: "reset_channels", method: "channels.reset", title: "恢复默认频道", description: "删除全部频道并恢复内置的默认频道列表。", schema: empty, read_only: false },
    Tool { name: "list_sites", method: "sites.list", title: "网站来源", description: "列出内置的影视 / 网盘搜索网站来源及是否启用。", schema: empty, read_only: true },
    Tool { name: "set_site_enabled", method: "sites.set_enabled", title: "启用/停用网站来源", description: "启用或停用一个网站来源（id 见 list_sites）。", schema: || obj(json!({"id": {"type": "string"}, "enabled": {"type": "boolean"}}), &["id", "enabled"]), read_only: false },
    Tool { name: "get_settings", method: "settings.get", title: "读取设置", description: "读取网络代理（system / none / custom）、结果上限等设置，以及当前识别到的系统代理与实际生效的代理。", schema: empty, read_only: true },
    Tool {
        name: "update_settings",
        method: "settings.set",
        title: "修改设置",
        description: "修改设置。访问 Telegram 需要能连上 t.me，国内网络一般要设代理。",
        schema: || {
            obj(
                json!({
                    "proxy_mode": {"type": "string", "enum": ["system", "none", "custom"], "description": "system=跟随系统代理，none=直连，custom=用 proxy_url"},
                    "proxy_url": {"type": "string", "description": "例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"},
                    "result_limit": {"type": "integer", "minimum": 20, "maximum": 2000},
                    "check_on_open": {"type": "boolean", "description": "界面打开资源时自动检测有效性"},
                    "filter_invalid": {"type": "boolean", "description": "搜索时先检测链接、不返回已失效的（默认开）"},
                    "strict_filter": {"type": "boolean", "description": "严格过滤：网盘只返回检测确认有效的链接（检测失败的不返回，默认开）。磁力 / ED2K 不受影响：只去掉无人做种的磁力"}
                }),
                &[],
            )
        },
        read_only: false,
    },
    Tool { name: "list_drives", method: "drives.list", title: "我的网盘", description: "列出可用于「转存到自己网盘再分享」的网盘（夸克、百度、迅雷）：是否启用、是否已填凭据、目标目录。凭据本身不会返回。", schema: empty, read_only: true },
    Tool {
        name: "configure_drive",
        method: "drives.set",
        title: "配置我的网盘",
        description: "配置自己的网盘账号用于转存。夸克 / 百度填 cookie；迅雷填 client_id、device_id、refresh_token。enabled=true 后，get_link 会对该网盘的资源转存再分享。传空字符串可清除某项凭据。",
        schema: || {
            obj(
                json!({
                    "provider": {"type": "string", "enum": ["quark", "baidu", "xunlei"]},
                    "enabled": {"type": "boolean"},
                    "folder": {"type": "string", "description": "夸克 / 迅雷为目标文件夹 ID；百度为已存在的父目录路径，如 /影视。留空为根目录"},
                    "cookie": {"type": "string"},
                    "client_id": {"type": "string"},
                    "device_id": {"type": "string"},
                    "refresh_token": {"type": "string"}
                }),
                &["provider"],
            )
        },
        read_only: false,
    },
    Tool { name: "test_drive", method: "drives.test", title: "测试我的网盘", description: "用已保存的凭据登录一次，确认账号可用。", schema: || obj(json!({"provider": {"type": "string", "enum": ["quark", "baidu", "xunlei"]}}), &["provider"]), read_only: true },
    Tool { name: "search_history", method: "history.list", title: "搜索历史", description: "最近搜索过的关键词。", schema: || obj(json!({"limit": {"type": "integer", "minimum": 1, "maximum": 200}}), &[]), read_only: true },
    Tool { name: "clear_search_history", method: "history.clear", title: "清除搜索历史", description: "清除全部搜索历史，或只删除一个关键词。", schema: || obj(json!({"keyword": {"type": "string"}}), &[]), read_only: false },
    Tool { name: "index_stats", method: "index.stats", title: "本地索引统计", description: "本地索引里的资源总数及各网盘数量。", schema: empty, read_only: true },
    Tool { name: "clear_index", method: "index.clear", title: "清空本地索引", description: "清空本地资源索引（不影响频道、设置与网盘账号）。", schema: empty, read_only: false },
    Tool { name: "check_update", method: "update.check", title: "检查更新", description: "检查柠檬影视库有没有新版本（同时查官网镜像与 GitHub），返回当前版本、最新版本、更新说明与能否在线安装。只检查，不下载也不安装。", schema: empty, read_only: true },
    Tool { name: "app_info", method: "app.info", title: "程序信息", description: "程序版本、数据目录、支持的网盘列表。", schema: empty, read_only: true },
];

pub fn tools_json() -> Value {
    Value::Array(
        TOOLS
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "title": t.title,
                    "description": t.description,
                    "inputSchema": (t.schema)(),
                    "annotations": {"title": t.title, "readOnlyHint": t.read_only, "openWorldHint": true}
                })
            })
            .collect(),
    )
}

fn call_tool(core: &'static Core, name: &str, args: &Value) -> Value {
    let Some(t) = TOOLS.iter().find(|t| t.name == name) else {
        return json!({"content": [{"type": "text", "text": format!("没有这个工具：{name}")}], "isError": true});
    };
    let mut args = if args.is_object() { args.clone() } else { json!({}) };
    if t.name == "get_link" && args.get("wait").is_none() {
        args["wait"] = json!(true);
    }
    match core.call(t.method, &args) {
        Ok(v) => {
            let structured = if v.is_object() { v.clone() } else { json!({"items": v}) };
            json!({
                "content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}],
                "structuredContent": structured,
                "isError": false
            })
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

/// 处理一条 JSON-RPC 消息；通知返回 None
pub fn handle(core: &'static Core, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let id = id?; // 没有 id 的是通知
    let result = match method {
        "initialize" => {
            let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
            let v = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[1] };
            Ok(json!({
                "protocolVersion": v,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "lemon-tvs", "title": "柠檬影视库", "version": crate::VERSION},
                "instructions": "柠檬影视库：搜索公开分享的网盘资源和磁力 / ED2K 下载地址。一般流程：search_resources 找到资源 → get_link 取可用链接（配置了自己网盘时会自动转存再分享）→ 需要时 check_link 检测有效性。连不上 Telegram 时用 update_settings 设置代理。"
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools_json()})),
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            Ok(call_tool(core, name, &msg["params"]["arguments"]))
        }
        "resources/list" => Ok(json!({"resources": []})),
        "prompts/list" => Ok(json!({"prompts": []})),
        _ => Err(json!({"code": -32601, "message": format!("Method not found: {method}")})),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}

fn handle_payload(core: &'static Core, body: &[u8]) -> Option<Value> {
    let v: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(_) => return Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})),
    };
    match v {
        Value::Array(list) => {
            let out: Vec<Value> = list.iter().filter_map(|m| handle(core, m)).collect();
            (!out.is_empty()).then(|| Value::Array(out))
        }
        m => handle(core, &m),
    }
}

/// stdio 模式：一行一条 JSON-RPC
pub fn run_stdio(core: &'static Core) {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = handle_payload(core, line.as_bytes()) {
            let mut out = stdout.lock();
            let _ = writeln!(out, "{}", resp);
            let _ = out.flush();
        }
    }
}

// ---------------- HTTP ----------------

pub struct HttpServer {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

pub fn http_config(core: &Core) -> (bool, u16, String) {
    let v = core.db.get_setting("mcp_http").unwrap_or(Value::Null);
    let token = v["token"].as_str().unwrap_or("").to_string();
    (v["enabled"].as_bool().unwrap_or(false), v["port"].as_u64().map(|p| p as u16).unwrap_or(DEFAULT_PORT), token)
}

fn save_config(core: &Core, enabled: bool, port: u16, token: &str) -> Result<(), String> {
    core.db.set_setting("mcp_http", &json!({"enabled": enabled, "port": port, "token": token}))
}

fn ensure_token(core: &Core) -> Result<String, String> {
    let (en, port, token) = http_config(core);
    if token.len() >= 32 {
        return Ok(token);
    }
    let t = crate::util::random_hex(24);
    save_config(core, en, port, &t)?;
    Ok(t)
}

pub fn reset_token(core: &'static Core) -> Result<(), String> {
    let (en, port, _) = http_config(core);
    save_config(core, en, port, &crate::util::random_hex(24))
}

pub fn status(core: &Core) -> Value {
    let (enabled, port, token) = http_config(core);
    let running = core.mcp_http.lock().unwrap().as_ref().map(|s| s.port);
    let port = running.unwrap_or(port);
    json!({
        "enabled": enabled,
        "running": running.is_some(),
        "port": port,
        "url": format!("http://127.0.0.1:{port}/mcp"),
        "token": token,
        "stdio_command": stdio_command(),
    })
}

/// 命令行程序（stdio MCP）的完整路径：与界面程序放在一起
fn stdio_command() -> String {
    let exe = if cfg!(windows) { "lemon-tvs.exe" } else { "lemon-tvs" };
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for cand in [dir.join(exe), dir.join("../Helpers").join(exe), dir.join("../libexec/lemon-tvs").join(exe)] {
                if cand.exists() {
                    return cand.canonicalize().unwrap_or(cand).to_string_lossy().trim_start_matches(r"\\?\").to_string();
                }
            }
            if me.file_name().and_then(|n| n.to_str()) == Some(exe) {
                return me.to_string_lossy().into_owned();
            }
        }
    }
    "lemon-tvs".into()
}

pub fn start_http(core: &'static Core, port: Option<u16>) -> Result<(), String> {
    let token = ensure_token(core)?;
    let (_, saved_port, _) = http_config(core);
    let port = port.unwrap_or(saved_port);
    {
        let g = core.mcp_http.lock().unwrap();
        if let Some(s) = g.as_ref() {
            if s.port == port {
                save_config(core, true, port, &token)?;
                return Ok(());
            }
        }
    }
    stop_http(core, false);
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("端口 {port} 无法监听：{e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    save_config(core, true, port, &token)?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    std::thread::spawn(move || serve_conn(core, stream, port));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(120)),
                Err(_) => std::thread::sleep(Duration::from_millis(300)),
            }
        }
    });
    *core.mcp_http.lock().unwrap() = Some(HttpServer { stop, port });
    core.emit(json!({"type": "mcp.status", "status": status(core)}));
    Ok(())
}

pub fn stop_http(core: &Core, persist: bool) {
    if let Some(s) = core.mcp_http.lock().unwrap().take() {
        s.stop.store(true, Ordering::Relaxed);
    }
    if persist {
        let (_, port, token) = http_config(core);
        let _ = save_config(core, false, port, &token);
    }
    core.emit(json!({"type": "mcp.status", "status": status(core)}));
}

fn respond(s: &mut TcpStream, code: u16, reason: &str, ctype: &str, body: &[u8], extra: &str) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{extra}\r\n",
        body.len()
    );
    s.write_all(head.as_bytes())?;
    s.write_all(body)?;
    s.flush()
}

fn serve_conn(core: &'static Core, stream: TcpStream, port: u16) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("").to_string();
        let mut headers: Vec<(String, String)> = vec![];
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
            if headers.len() > 100 {
                return;
            }
        }
        let header = |k: &str| headers.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str()).unwrap_or("");
        let len: usize = header("content-length").parse().unwrap_or(0);
        if len > 4 * 1024 * 1024 {
            let _ = respond(&mut writer, 413, "Payload Too Large", "text/plain", b"too large", "Connection: close\r\n");
            return;
        }
        let mut body = vec![0u8; len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let keep = !header("connection").eq_ignore_ascii_case("close");
        // 防 DNS 重绑定：Host 只能是本机；浏览器跨站请求带的 Origin 也只能是本机
        let host = header("host");
        let host_ok = [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("[::1]:{port}")].iter().any(|h| h == host);
        let origin = header("origin");
        let origin_ok = origin.is_empty()
            || ["http://127.0.0.1", "http://localhost", "https://127.0.0.1", "https://localhost"].iter().any(|o| origin == *o || origin.starts_with(&format!("{o}:")));
        let r = if !host_ok || !origin_ok {
            respond(&mut writer, 403, "Forbidden", "text/plain", b"forbidden", "")
        } else if path.split('?').next() != Some("/mcp") {
            respond(&mut writer, 404, "Not Found", "text/plain", b"not found", "")
        } else {
            let (_, _, token) = http_config(core);
            let auth = header("authorization");
            let ok = !token.is_empty() && auth.strip_prefix("Bearer ").is_some_and(|t| constant_eq(t.trim().as_bytes(), token.as_bytes()));
            if !ok {
                respond(
                    &mut writer,
                    401,
                    "Unauthorized",
                    "application/json",
                    br#"{"error":"missing or invalid bearer token"}"#,
                    "WWW-Authenticate: Bearer realm=\"lemon-tvs\"\r\n",
                )
            } else if method == "POST" {
                match handle_payload(core, &body) {
                    Some(v) => respond(&mut writer, 200, "OK", "application/json", v.to_string().as_bytes(), ""),
                    None => respond(&mut writer, 202, "Accepted", "application/json", b"", ""),
                }
            } else if method == "DELETE" {
                respond(&mut writer, 200, "OK", "text/plain", b"", "")
            } else {
                respond(&mut writer, 405, "Method Not Allowed", "text/plain", b"", "Allow: POST\r\n")
            }
        };
        if r.is_err() || !keep {
            return;
        }
    }
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
