//! 「获取链接」：配置并启用了自己的网盘账号时，把分享转存到自己的网盘再新建分享；否则直接给原始分享链接。
//! 支持 夸克（Cookie）、百度（Cookie）、迅雷（Client ID / Device ID / Refresh Token）。
//! 只有平台明确返回完成并拿到新分享地址才算成功；结果不确定的任务标 PENDING，不会自动重复提交。

use crate::db::{Delivery, Resource};
use crate::net::{self, Request, UA_BROWSER};
use crate::util::{now_iso, random_hex, uuid};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const DRIVES: &[&str] = &["quark", "baidu", "xunlei"];

static ACTIVE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static XUNLEI_TOKEN: LazyLock<Mutex<(String, Option<Instant>)>> = LazyLock::new(|| Mutex::new((String::new(), None)));

pub fn drive_config(core: &crate::Core, p: &str) -> (bool, String) {
    let v = core.db.get_setting(&format!("drive:{p}")).unwrap_or(Value::Null);
    (v["enabled"].as_bool().unwrap_or(false), v["folder"].as_str().unwrap_or("").to_string())
}

pub fn drive_configured(core: &crate::Core, p: &str) -> bool {
    match p {
        "xunlei" => ["client_id", "device_id", "refresh_token"].iter().all(|k| !core.db.get_secret(&format!("xunlei:{k}")).is_empty()),
        "quark" | "baidu" => !core.db.get_secret(&format!("{p}:cookie")).is_empty(),
        _ => false,
    }
}

/// 该网盘是否会走「转存到自己网盘」
pub fn drive_active(core: &crate::Core, p: &str) -> bool {
    DRIVES.contains(&p) && drive_config(core, p).0 && drive_configured(core, p)
}

pub fn drives(core: &crate::Core) -> Value {
    Value::Array(
        DRIVES
            .iter()
            .map(|p| {
                let (enabled, folder) = drive_config(core, p);
                let fields: Vec<Value> = match *p {
                    "xunlei" => ["client_id", "device_id", "refresh_token"]
                        .iter()
                        .map(|k| json!({"key": k, "set": !core.db.get_secret(&format!("xunlei:{k}")).is_empty()}))
                        .collect(),
                    _ => vec![json!({"key": "cookie", "set": !core.db.get_secret(&format!("{p}:cookie")).is_empty()})],
                };
                json!({
                    "provider": p,
                    "name": crate::links::provider(p).map(|x| x.full_name).unwrap_or(p),
                    "enabled": enabled,
                    "configured": drive_configured(core, p),
                    "active": enabled && drive_configured(core, p),
                    "folder": folder,
                    "folder_hint": if *p == "baidu" { "目标父目录路径，如 /影视（需已存在，留空为根目录）" } else { "目标文件夹 ID（留空为根目录）" },
                    "fields": fields,
                })
            })
            .collect(),
    )
}

pub fn set_drive(core: &crate::Core, p: &Value) -> Result<Value, String> {
    let provider = p["provider"].as_str().ok_or("缺少 provider")?;
    if !DRIVES.contains(&provider) {
        return Err(format!("不支持转存的网盘：{provider}（支持 quark / baidu / xunlei）"));
    }
    let (mut enabled, mut folder) = drive_config(core, provider);
    if let Some(e) = p["enabled"].as_bool() {
        enabled = e;
    }
    if let Some(f) = p["folder"].as_str() {
        folder = f.trim().to_string();
    }
    let keys: &[&str] = if provider == "xunlei" { &["client_id", "device_id", "refresh_token"] } else { &["cookie"] };
    for k in keys {
        if let Some(v) = p[*k].as_str() {
            core.db.set_secret(&format!("{provider}:{k}"), v.trim())?;
        }
    }
    if provider == "xunlei" {
        *XUNLEI_TOKEN.lock().unwrap() = (String::new(), None);
    }
    core.db.set_setting(&format!("drive:{provider}"), &json!({"enabled": enabled, "folder": folder}))?;
    Ok(drives(core))
}

/// 测试账号是否可用，返回账号名
pub fn test_drive(core: &crate::Core, provider: &str) -> Result<Value, String> {
    if !drive_configured(core, provider) {
        return Err("还没有填写账号凭据".into());
    }
    match provider {
        "quark" => {
            let r = net::send(
                Request::get("https://pan.quark.cn/account/info?fr=pc&platform=pc")
                    .header("Cookie", core.db.get_secret("quark:cookie"))
                    .header("User-Agent", UA_BROWSER)
                    .header("Referer", "https://pan.quark.cn/"),
            )?;
            let d = r.json()?;
            let name = d["data"]["nickname"].as_str().unwrap_or("");
            if name.is_empty() {
                return Err("夸克登录已失效，请重新复制 Cookie".into());
            }
            Ok(json!({"ok": true, "account": name}))
        }
        "baidu" => {
            let (_, bdstoken) = baidu_session(core)?;
            let cookie = core.db.get_secret("baidu:cookie");
            let r = net::send(
                Request::get(&format!("https://pan.baidu.com/rest/2.0/xpan/nas?method=uinfo&bdstoken={bdstoken}"))
                    .header("Cookie", cookie)
                    .header("User-Agent", UA_BROWSER),
            )?;
            let name = r.json().ok().and_then(|d| d["baidu_name"].as_str().map(str::to_string)).unwrap_or_default();
            Ok(json!({"ok": true, "account": if name.is_empty() { "已登录".to_string() } else { name }}))
        }
        "xunlei" => {
            xunlei_token(core)?;
            Ok(json!({"ok": true, "account": "授权有效"}))
        }
        _ => Err("不支持的网盘".into()),
    }
}

/// 获取链接。返回转存记录（直接链接时 id 以 direct- 开头）
pub fn get_link(core: &'static crate::Core, resource_id: &str) -> Result<Delivery, String> {
    let r = core.db.resource(resource_id).ok_or("资源不存在")?;
    if r.health_status == "INVALID" {
        return Err("这个分享已失效，请换一个链接".into());
    }
    if !drive_active(core, &r.provider) {
        return Ok(Delivery {
            id: format!("direct-{}", r.id),
            resource_id: r.id.clone(),
            status: "READY".into(),
            url: Some(r.url.clone()),
            password: Some(r.password.clone()),
            message: Some("原始分享链接".into()),
            created_at: now_iso(),
        });
    }
    if let Some(prev) = core.db.latest_delivery(&r.id) {
        return Ok(prev);
    }
    {
        let mut active = ACTIVE.lock().unwrap();
        if active.len() >= 3 {
            return Err("正在转存的任务较多，请稍后再试".into());
        }
        if !active.insert(r.id.clone()) {
            return Err("这个资源正在转存".into());
        }
    }
    let d = Delivery {
        id: uuid(),
        resource_id: r.id.clone(),
        status: "RUNNING".into(),
        url: None,
        password: None,
        message: Some("正在转存到自己的网盘并生成分享链接".into()),
        created_at: now_iso(),
    };
    if let Err(err) = core.db.insert_delivery(&d) {
        ACTIVE.lock().unwrap().remove(&r.id);
        return Err(err);
    }
    let id = d.id.clone();
    std::thread::spawn(move || {
        let result = match r.provider.as_str() {
            "quark" => quark(core, &r),
            "baidu" => baidu(core, &r),
            "xunlei" => xunlei(core, &r),
            _ => Err(Failure::Failed("不支持的网盘".into())),
        };
        match result {
            Ok((url, pwd)) if url.starts_with("https://") => {
                core.db.finish_delivery(&id, "READY", Some(&url), Some(&pwd), "分享链接已生成")
            }
            Ok(_) => core.db.finish_delivery(&id, "FAILED", None, None, "网盘返回的分享地址无效"),
            Err(Failure::Uncertain(m)) => core.db.finish_delivery(&id, "PENDING", None, None, &m),
            Err(Failure::Failed(m)) => core.db.finish_delivery(&id, "FAILED", None, None, &m.chars().take(250).collect::<String>()),
        }
        ACTIVE.lock().unwrap().remove(&r.id);
        if let Some(done) = core.db.delivery(&id) {
            core.emit(json!({"type": "delivery.update", "delivery": done}));
        }
    });
    Ok(d)
}

enum Failure {
    Failed(String),
    Uncertain(String),
}

impl From<String> for Failure {
    fn from(s: String) -> Self {
        Failure::Failed(s)
    }
}
impl From<&str> for Failure {
    fn from(s: &str) -> Self {
        Failure::Failed(s.to_string())
    }
}

type R<T> = Result<T, Failure>;

fn safe_name(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) || (c as u32) < 0x20 { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(100)
        .collect();
    if s.is_empty() {
        "柠檬影视库资源".into()
    } else {
        s
    }
}

fn need(v: &Value, msg: &str) -> R<String> {
    match v {
        Value::String(s) if !s.is_empty() => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(Failure::Failed(msg.into())),
    }
}

fn json_of(r: net::Response) -> R<Value> {
    if !r.ok() {
        return Err(Failure::Failed(format!("网盘服务返回 HTTP {}，请检查账号或稍后重试", r.status)));
    }
    r.json().map_err(|_| Failure::Failed("网盘返回了验证页面或异常响应，请在网盘客户端检查账号状态".into()))
}

/// 轮询异步任务，最多 90 秒；超时算「结果不确定」
fn poll(mut read: impl FnMut(usize) -> R<Value>, done: impl Fn(&Value) -> bool, failed: impl Fn(&Value) -> bool) -> R<Value> {
    let end = Instant::now() + Duration::from_secs(90);
    let mut i = 0;
    while Instant::now() < end {
        let d = read(i)?;
        if failed(&d) {
            return Err(Failure::Failed("网盘任务执行失败，请检查账号空间或到网盘里查看任务".into()));
        }
        if done(&d) {
            return Ok(d);
        }
        std::thread::sleep(Duration::from_millis((1000 + i as u64 * 250).min(3000)));
        i += 1;
    }
    Err(Failure::Uncertain("任务状态尚未确认，请稍后到网盘里查看；为避免重复转存，不会自动重新提交。".into()))
}

// ---------------- 夸克 ----------------
fn quark(core: &crate::Core, r: &Resource) -> R<(String, String)> {
    let cookie = core.db.get_secret("quark:cookie");
    let (_, folder) = drive_config(core, "quark");
    let call = |path: &str, body: Option<Value>, query: &[(&str, String)], read: bool| -> R<Value> {
        let base = if read { "https://drive-h.quark.cn" } else { "https://drive-pc.quark.cn" };
        let mut u = url::Url::parse(&format!("{base}/1/clouddrive{path}")).unwrap();
        {
            let mut q = u.query_pairs_mut();
            q.append_pair("pr", "ucpro").append_pair("fr", "pc").append_pair("uc_param_str", "");
            for (k, v) in query {
                q.append_pair(k, v);
            }
        }
        let us = u.to_string();
        let req = match &body {
            Some(b) => Request::post_json(&us, b),
            None => Request::get(&us),
        };
        let d = json_of(net::send(req.header("Cookie", cookie.clone()).header("Referer", "https://pan.quark.cn/").header("User-Agent", UA_BROWSER).timeout(20))?)?;
        if d["code"].as_i64() != Some(0) {
            return Err(Failure::Failed(format!("夸克：{}", d["message"].as_str().unwrap_or("请求失败").chars().take(150).collect::<String>())));
        }
        Ok(d["data"].clone())
    };
    let token = call(
        "/share/sharepage/token",
        Some(json!({"pwd_id": r.share_id, "passcode": r.password, "support_visit_limit_private_share": true})),
        &[],
        true,
    )?;
    let stoken = need(&token["stoken"], "夸克分享验证失败")?;
    let save = call(
        "/share/sharepage/save",
        Some(json!({
            "pwd_id": r.share_id, "stoken": stoken, "pdir_fid": "0",
            "to_pdir_fid": if folder.is_empty() { "0".to_string() } else { folder.clone() },
            "pack_dir_name": safe_name(&r.title), "pdir_save_all": true, "scene": "link"
        })),
        &[],
        false,
    )?;
    let task = need(&save["task_id"], "夸克没有返回转存任务")?;
    let status_ok = |d: &Value| d["status"].as_i64() == Some(2);
    let status_bad = |d: &Value| !matches!(d["status"].as_i64(), Some(0..=2));
    let saved = poll(|i| call("/task", None, &[("task_id", task.clone()), ("retry_index", i.to_string())], false), status_ok, status_bad)?;
    let fid = need(&saved["save_as"]["save_as_top_fids"][0], "转存完成但没有返回文件，未创建分享")?;
    let share = call(
        "/share",
        Some(json!({"fid_list": [fid], "title": safe_name(&r.title), "url_type": 1, "expired_type": 1})),
        &[],
        false,
    )?;
    let share_task = need(&share["task_id"], "夸克没有返回分享任务")?;
    let shared = poll(|i| call("/task", None, &[("task_id", share_task.clone()), ("retry_index", i.to_string())], false), status_ok, status_bad)?;
    let share_id = need(&shared["share_id"], "没有取得新分享 ID")?;
    let data = call("/share/password", Some(json!({"share_id": share_id})), &[], false)?;
    let url = need(&data["share_url"], "夸克没有返回分享链接")?;
    let pwd = data["passcode"].as_str().or(data["password"].as_str()).unwrap_or("").to_string();
    Ok((url, pwd))
}

// ---------------- 百度 ----------------
fn baidu_session(core: &crate::Core) -> Result<(String, String), String> {
    let cookie: String = core
        .db
        .get_secret("baidu:cookie")
        .split(';')
        .filter(|x| !x.trim().starts_with("BDCLND="))
        .collect::<Vec<_>>()
        .join(";");
    let root = net::send(Request::get("https://pan.baidu.com/disk/main").header("Cookie", cookie.clone()).header("User-Agent", UA_BROWSER))?;
    let html = root.text();
    let re = regex::Regex::new(r#""bdstoken"\s*:\s*"([a-f0-9]{32})""#).unwrap();
    let token = re.captures(&html).map(|c| c[1].to_string()).ok_or("百度登录已失效，请重新复制 Cookie")?;
    Ok((cookie, token))
}

fn numeric_array(values: &[Value]) -> R<String> {
    let mut parts = vec![];
    for v in values {
        let s = match v {
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            _ => String::new(),
        };
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
            return Err("网盘文件 ID 无效".into());
        }
        parts.push(s);
    }
    Ok(format!("[{}]", parts.join(",")))
}

fn baidu(core: &crate::Core, r: &Resource) -> R<(String, String)> {
    let (mut cookie, bdstoken) = baidu_session(core)?;
    let (_, folder) = drive_config(core, "baidu");
    let shorturl = r.share_id.strip_prefix('1').unwrap_or(&r.share_id).to_string();
    let referer = format!("https://pan.baidu.com/s/1{shorturl}");
    let call = |cookie: &str, path: &str, params: &[(&str, String)], form: Option<&[(&str, String)]>| -> R<Value> {
        let mut u = url::Url::parse(&format!("https://pan.baidu.com{path}")).unwrap();
        {
            let mut q = u.query_pairs_mut();
            for (k, v) in [("app_id", "250528"), ("channel", "chunlei"), ("clienttype", "0"), ("web", "1"), ("bdstoken", bdstoken.as_str())] {
                q.append_pair(k, v);
            }
            for (k, v) in params {
                q.append_pair(k, v);
            }
        }
        let us = u.to_string();
        let req = match form {
            Some(f) => Request::post_form(&us, f),
            None => Request::get(&us),
        };
        let d = json_of(net::send(
            req.header("Cookie", cookie.to_string())
                .header("Referer", referer.clone())
                .header("Origin", "https://pan.baidu.com")
                .header("X-Requested-With", "XMLHttpRequest")
                .header("User-Agent", UA_BROWSER)
                .timeout(20),
        )?)?;
        if d["errno"].as_i64() != Some(0) {
            return Err(Failure::Failed(format!("百度请求失败（{}），请检查提取码、账号空间或登录状态", d["errno"])));
        }
        Ok(d)
    };
    let mut sekey = String::new();
    if !r.password.is_empty() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis().to_string();
        let v = call(&cookie, "/share/verify", &[("surl", shorturl.clone()), ("t", t)], Some(&[("pwd", r.password.clone()), ("vcode", String::new()), ("vcode_str", String::new())]))?;
        let randsk = need(&v["randsk"], "百度分享验证失败")?;
        sekey = percent_encoding::percent_decode_str(&randsk).decode_utf8_lossy().into_owned();
        cookie.push_str(&format!("; BDCLND={}", percent_encoding::utf8_percent_encode(&sekey, percent_encoding::NON_ALPHANUMERIC)));
    }
    let mut files: Vec<Value> = vec![];
    let (mut share_id, mut uk) = (String::new(), String::new());
    for page in 1..=50 {
        let d = call(
            &cookie,
            "/share/list",
            &[
                ("shorturl", shorturl.clone()),
                ("root", "1".into()),
                ("page", page.to_string()),
                ("num", "100".into()),
                ("order", "time".into()),
                ("desc", "1".into()),
                ("showempty", "0".into()),
                ("view_mode", "1".into()),
            ],
            None,
        )?;
        share_id = need(&d["share_id"], "没有取得百度分享 ID")?;
        uk = need(&d["uk"], "没有取得分享者 ID")?;
        let list = d["list"].as_array().cloned().unwrap_or_default();
        let n = list.len();
        files.extend(list);
        if n < 100 {
            break;
        }
        if page == 50 {
            return Err("分享里的文件太多，请到百度网盘里手动保存".into());
        }
    }
    if files.is_empty() {
        return Err("分享里没有可以转存的文件".into());
    }
    let created = call(
        &cookie,
        "/api/create",
        &[("a", "commit".into())],
        Some(&[
            ("path", format!("{}/{}-{}", folder.trim_end_matches('/'), safe_name(&r.title), random_hex(3))),
            ("isdir", "1".into()),
            ("block_list", "[]".into()),
        ]),
    )?;
    let folder_id = created["fs_id"].clone();
    let path = need(&created["path"], "没有取得目标目录路径")?;
    let ids: Vec<Value> = files.iter().map(|f| f["fs_id"].clone()).collect();
    let transfer = call(
        &cookie,
        "/share/transfer",
        &[("shareid", share_id.clone()), ("from", uk.clone()), ("sekey", sekey.clone()), ("ondup", "newcopy".into()), ("async", "1".into())],
        Some(&[("fsidlist", numeric_array(&ids)?), ("path", path)]),
    )?;
    let task = if transfer["task_id"].is_null() { transfer["taskid"].clone() } else { transfer["task_id"].clone() };
    if !task.is_null() {
        let task = need(&task, "百度任务 ID 无效")?;
        poll(
            |_| call(&cookie, "/share/taskquery", &[("taskid", task.clone()), ("shareid", share_id.clone()), ("from", uk.clone())], None),
            |d| d["status"].as_str() == Some("success") && d["task_errno"].as_i64().unwrap_or(0) == 0,
            |d| d["status"].as_str() == Some("failed") || d["task_errno"].as_i64().unwrap_or(0) != 0,
        )?;
    } else if transfer["extra"]["list"].as_array().is_none_or(|a| a.is_empty()) {
        return Err(Failure::Uncertain("百度没有确认转存结果，未创建分享；请到网盘里查看。".into()));
    }
    let pwd = random_hex(2);
    let share = call(
        &cookie,
        "/share/pset",
        &[],
        Some(&[
            ("is_knowledge", "0".into()),
            ("public", "0".into()),
            ("period", "0".into()),
            ("pwd", pwd.clone()),
            ("eflag_disable", "true".into()),
            ("linkOrQrcode", "link".into()),
            ("channel_list", "[]".into()),
            ("schannel", "4".into()),
            ("fid_list", numeric_array(&[folder_id])?),
        ]),
    )?;
    let link = need(&share["link"], "百度没有返回分享链接")?;
    let mut u = url::Url::parse(&link).map_err(|_| "百度返回的分享链接无效")?;
    u.query_pairs_mut().append_pair("pwd", &pwd);
    Ok((u.to_string(), pwd))
}

// ---------------- 迅雷 ----------------
fn xunlei_token(core: &crate::Core) -> Result<String, String> {
    {
        let g = XUNLEI_TOKEN.lock().unwrap();
        if let Some(exp) = g.1 {
            if Instant::now() + Duration::from_secs(120) < exp {
                return Ok(g.0.clone());
            }
        }
    }
    let client_id = core.db.get_secret("xunlei:client_id");
    let r = net::send(
        Request::post_json(
            "https://xluser-ssl.xunlei.com/v1/auth/token",
            &json!({"client_id": client_id, "grant_type": "refresh_token", "refresh_token": core.db.get_secret("xunlei:refresh_token")}),
        )
        .header("x-client-id", client_id.clone())
        .timeout(20),
    )?;
    let d = r.json()?;
    let token = d["access_token"].as_str().filter(|s| !s.is_empty()).ok_or("迅雷授权已失效，请重新填写授权信息")?.to_string();
    if let Some(rt) = d["refresh_token"].as_str().filter(|s| !s.is_empty()) {
        core.db.set_secret("xunlei:refresh_token", rt)?;
    }
    let ttl = d["expires_in"].as_u64().unwrap_or(3600);
    *XUNLEI_TOKEN.lock().unwrap() = (token.clone(), Some(Instant::now() + Duration::from_secs(ttl)));
    Ok(token)
}

fn xunlei(core: &crate::Core, r: &Resource) -> R<(String, String)> {
    let token = xunlei_token(core)?;
    let (_, folder) = drive_config(core, "xunlei");
    let client_id = core.db.get_secret("xunlei:client_id");
    let device_id = core.db.get_secret("xunlei:device_id");
    let call = |path: &str, body: Option<Value>, params: &[(&str, String)]| -> R<Value> {
        let mut u = url::Url::parse(&format!("https://api-pan.xunlei.com{path}")).unwrap();
        if !params.is_empty() {
            let mut q = u.query_pairs_mut();
            for (k, v) in params {
                q.append_pair(k, v);
            }
        }
        let us = u.to_string();
        let req = match &body {
            Some(b) => Request::post_json(&us, b),
            None => Request::get(&us),
        };
        let d = json_of(net::send(
            req.header("Authorization", format!("Bearer {token}"))
                .header("x-client-id", client_id.clone())
                .header("x-device-id", device_id.clone())
                .timeout(20),
        )?)?;
        if let Some(err) = d["error"].as_str().filter(|s| !s.is_empty()) {
            let desc = d["error_description"].as_str().unwrap_or(err);
            return Err(Failure::Failed(format!("迅雷：{}", desc.chars().take(150).collect::<String>())));
        }
        Ok(d)
    };
    let source = call("/drive/v1/share", None, &[("share_id", r.share_id.clone()), ("pass_code", r.password.clone())])?;
    if let Some(st) = source["share_status"].as_str() {
        if st != "OK" {
            return Err("迅雷分享不可用".into());
        }
    }
    let files = source["file_infos"].as_array().or(source["files"].as_array()).cloned().unwrap_or_default();
    if files.is_empty() {
        return Err("分享里没有文件".into());
    }
    if source["next_page_token"].as_str().is_some_and(|s| !s.is_empty()) {
        return Err("分享包含多页文件，请到迅雷里手动保存".into());
    }
    let share_token = need(&source["pass_code_token"], "没有取得迅雷分享令牌")?;
    let created = call(
        "/drive/v1/files",
        Some(json!({"kind": "drive#folder", "name": safe_name(&r.title), "parent_id": folder, "ignore_duplicated_name": true})),
        &[],
    )?;
    let folder_id = need(if created["file"]["id"].is_null() { &created["id"] } else { &created["file"]["id"] }, "迅雷没有创建目标文件夹")?;
    let ids: Vec<String> = files.iter().filter_map(|f| f["id"].as_str().map(str::to_string)).collect();
    let restore = call(
        "/drive/v1/share/restore",
        Some(json!({
            "share_id": r.share_id, "pass_code_token": share_token, "file_ids": ids,
            "ancestor_ids": [], "parent_id": folder_id, "specify_parent_id": true
        })),
        &[],
    )?;
    let task = need(&restore["restore_task_id"], "迅雷没有返回转存任务")?;
    let phase = |d: &Value| d["phase"].as_str().or(d["task"]["phase"].as_str()).unwrap_or("").to_string();
    poll(
        |_| call(&format!("/drive/v1/tasks/{}", percent_encoding::utf8_percent_encode(&task, percent_encoding::NON_ALPHANUMERIC)), None, &[]),
        |d| phase(d) == "PHASE_TYPE_COMPLETE",
        |d| phase(d) == "PHASE_TYPE_ERROR",
    )?;
    let d = call(
        "/drive/v1/share",
        Some(json!({
            "file_ids": [folder_id], "share_to": "copy", "title": safe_name(&r.title),
            "expiration_days": "-1", "restore_limit": "-1",
            "params": {"subscribe_push": "false", "WithPassCodeInLink": "true"}
        })),
        &[],
    )?;
    let shared = if d["share_list"][0].is_null() { d.clone() } else { d["share_list"][0].clone() };
    let link = shared["share_url"]
        .as_str()
        .map(str::to_string)
        .or_else(|| shared["share_id"].as_str().map(|id| format!("https://pan.xunlei.com/s/{id}")))
        .ok_or("迅雷没有返回新分享链接")?;
    let mut u = url::Url::parse(&link).map_err(|_| "迅雷返回的分享链接无效")?;
    let pwd = shared["pass_code"].as_str().unwrap_or("").to_string();
    if !pwd.is_empty() && !u.query_pairs().any(|(k, _)| k == "pwd") {
        u.query_pairs_mut().append_pair("pwd", &pwd);
    }
    Ok((u.to_string(), pwd))
}
