//! 链接有效性检测：11 种网盘全部匿名只读判活（方法与实测见 docs/research-sources.md）。
//!
//! 结果四种：
//! - VALID    确认可用（能列出文件）
//! - INVALID  失效（已取消 / 删除 / 过期 / 审核不过 / 文件被删光）
//! - LOCKED   需要提取码或提取码不对——用户拿到也打不开，按失效处理
//! - UNKNOWN  查不了（网络失败、限流、验证页、磁力 / ED2K）
//!
//! 搜索时用 [`validate`] 批量检测，只留可用的；结果写回本地索引：有效的 6 小时内、未知的 30 分钟内不重测，失效 / 锁住的不再测。
//! 每个网盘单独限速（阿里约 1 次/秒），被限流时退避重试一次。

use crate::db::Resource;
use crate::net::{self, Request};
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::Engine;
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const VALID: &str = "VALID";
pub const INVALID: &str = "INVALID";
pub const LOCKED: &str = "LOCKED";
pub const UNKNOWN: &str = "UNKNOWN";

/// 能判活的网盘（其余如磁力、ED2K 只能是 UNKNOWN）
pub fn checkable(provider: &str) -> bool {
    matches!(provider, "quark" | "uc" | "baidu" | "aliyun" | "xunlei" | "pikpak" | "tianyi" | "123" | "115" | "mobile" | "guangya")
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn json_or_empty(r: Result<net::Response, String>) -> Option<Value> {
    let r = r.ok()?;
    if r.status == 429 {
        return Some(json!({"__rate_limited": true}));
    }
    r.json().ok()
}

fn limited(d: &Value) -> bool {
    d["__rate_limited"].as_bool().unwrap_or(false)
}

/// 只检测，不写库。返回 (状态, 说明)
pub fn probe(r: &Resource) -> &'static str {
    probe_detail(r).0
}

pub fn probe_detail(r: &Resource) -> (&'static str, String) {
    let pw = r.password.trim();
    match r.provider.as_str() {
        "quark" => quark(&r.share_id, pw, false),
        "uc" => quark(&r.share_id, pw, true),
        "baidu" => baidu(&r.share_id, pw),
        "aliyun" => aliyun(&r.share_id),
        "xunlei" => xl_like(&XUNLEI, &r.share_id, pw),
        "pikpak" => xl_like(&PIKPAK, &r.share_id, pw),
        "tianyi" => tianyi(&r.share_id, pw),
        "123" => p123(&r.share_id, pw),
        "115" => p115(&r.share_id, pw),
        "mobile" => c139(&r.share_id, pw),
        "guangya" => guangya(&r.share_id, pw),
        _ => (UNKNOWN, "该类链接无法检测".into()),
    }
}

// ---------------- 夸克 / UC：token → detail（文件被删光也算失效） ----------------
fn quark(sid: &str, pw: &str, uc: bool) -> (&'static str, String) {
    let (tu, du, referer) = if uc {
        (
            "https://pc-api.uc.cn/1/clouddrive/share/sharepage/token?entry=ft&fr=pc&pr=UCBrowser",
            "https://pc-api.uc.cn/1/clouddrive/share/sharepage/detail?entry=ft&fr=pc&pr=UCBrowser",
            "https://drive.uc.cn/",
        )
    } else {
        (
            "https://drive-h.quark.cn/1/clouddrive/share/sharepage/token?pr=ucpro&fr=pc",
            "https://drive-pc.quark.cn/1/clouddrive/share/sharepage/detail?pr=ucpro&fr=pc",
            "https://pan.quark.cn/",
        )
    };
    let Some(d) = json_or_empty(net::send(
        Request::post_json(tu, &json!({"pwd_id": sid, "passcode": pw, "support_visit_limit_private_share": true}))
            .header("Referer", referer)
            .header("User-Agent", net::UA_BROWSER)
            .timeout(10),
    )) else {
        return (UNKNOWN, "网络".into());
    };
    if limited(&d) {
        return (UNKNOWN, "限流".into());
    }
    let code = d["code"].as_i64().unwrap_or(-1);
    if code == 0 {
        let Some(st) = d["data"]["stoken"].as_str() else { return (UNKNOWN, "无 stoken".into()) };
        let url = format!("{du}&pwd_id={}&stoken={}&pdir_fid=0&_page=1&_size=1", enc(sid), enc(st));
        let Some(d2) = json_or_empty(net::send(Request::get(&url).header("Referer", referer).header("User-Agent", net::UA_BROWSER).timeout(10))) else {
            return (UNKNOWN, "网络".into());
        };
        if d2["code"].as_i64() == Some(0) {
            return if d2["data"]["list"].as_array().is_some_and(|a| !a.is_empty()) { (VALID, "list".into()) } else { (INVALID, "文件已删光".into()) };
        }
        return (UNKNOWN, format!("detail {}", d2["code"]));
    }
    if code == 41008 || code == 41007 {
        return (LOCKED, code.to_string());
    }
    if (41000..42000).contains(&code) {
        return (INVALID, format!("{code} {}", d["message"].as_str().unwrap_or("")));
    }
    (UNKNOWN, format!("{code} {}", d["message"].as_str().unwrap_or("")))
}

// ---------------- 百度：verify（有提取码时）→ share/list ----------------
/// 分享页内嵌数据：404 / share_page_type=error / errno≠0 为失效（不会触发验证码）
fn baidu_page(share_id: &str) -> (&'static str, String) {
    let url = format!("https://pan.baidu.com/s/{share_id}");
    let Ok(resp) = net::send(Request::get(&url).header("User-Agent", net::UA_BROWSER).timeout(10)) else { return (UNKNOWN, "网络".into()) };
    if resp.status == 404 {
        return (INVALID, "404".into());
    }
    if !resp.ok() {
        return (UNKNOWN, format!("HTTP {}", resp.status));
    }
    let html = resp.text();
    if html.contains("\"share_page_type\":\"error\"") {
        return (INVALID, "error page".into());
    }
    match first_errno(&html) {
        Some(0) => (VALID, "page".into()),
        Some(e) => (INVALID, format!("page {e}")),
        None => (UNKNOWN, "page?".into()),
    }
}

fn first_errno(html: &str) -> Option<i64> {
    let i = html.find("\"errno\":")?;
    let rest = &html[i + 8..];
    let end = rest.find(|c: char| c != '-' && !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// 提取码验证接口太快会要验证码：全局每 300 毫秒最多一次
fn baidu_verify_pace() {
    static NEXT: LazyLock<Mutex<Instant>> = LazyLock::new(|| Mutex::new(Instant::now()));
    let wait = {
        let mut n = NEXT.lock().unwrap();
        let now = Instant::now();
        let start = (*n).max(now);
        *n = start + Duration::from_millis(300);
        start - now
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

fn baidu(share_id: &str, pw: &str) -> (&'static str, String) {
    // 先看分享页；页面已经说失效就不用再验证
    let page = baidu_page(share_id);
    if page.0 != VALID {
        return page;
    }
    let surl = share_id.strip_prefix('1').unwrap_or(share_id);
    let referer = format!("https://pan.baidu.com/s/1{surl}");
    let mut cookie = String::new();
    if !pw.is_empty() {
        baidu_verify_pace();
        let url = format!("https://pan.baidu.com/share/verify?surl={}&web=1&clienttype=0", enc(surl));
        let Some(d) = json_or_empty(net::send(
            Request::post_form(&url, &[("pwd", pw.to_string()), ("vcode", String::new()), ("vcode_str", String::new())])
                .header("Referer", referer.clone())
                .header("User-Agent", net::UA_BROWSER)
                .timeout(10),
        )) else {
            return (UNKNOWN, "网络".into());
        };
        match d["errno"].as_i64() {
            Some(0) => cookie = format!("BDCLND={}", d["randsk"].as_str().unwrap_or("")),
            Some(-9) | Some(-12) => return (LOCKED, "提取码错误".into()),
            Some(105) => return (INVALID, "verify 105".into()),
            // -62：验证太频繁要验证码，按分享页结果算
            _ => return page,
        }
    }
    let url = format!("https://pan.baidu.com/share/list?web=1&page=1&num=1&shorturl={}&root=1&clienttype=0", enc(surl));
    let mut req = Request::get(&url).header("Referer", referer).header("User-Agent", net::UA_BROWSER).timeout(10);
    if !cookie.is_empty() {
        req = req.header("Cookie", cookie);
    }
    let Some(d) = json_or_empty(net::send(req)) else { return (UNKNOWN, "网络".into()) };
    match d["errno"].as_i64() {
        Some(0) => {
            if d["list"].as_array().is_some_and(|a| !a.is_empty()) {
                (VALID, "list".into())
            } else {
                (INVALID, "空分享".into())
            }
        }
        Some(-9) | Some(-12) => (LOCKED, "需要提取码".into()),
        Some(e @ (-7 | -21 | 105 | 115 | 117 | 145 | 2)) => (INVALID, e.to_string()),
        _ => page,
    }
}

// ---------------- 阿里 ----------------
fn aliyun(sid: &str) -> (&'static str, String) {
    let url = format!("https://api.aliyundrive.com/adrive/v3/share_link/get_share_by_anonymous?share_id={}", enc(sid));
    let Some(d) = json_or_empty(net::send(
        Request::post_json(&url, &json!({"share_id": sid})).header("Origin", "https://www.alipan.com").header("Referer", "https://www.alipan.com/").timeout(10),
    )) else {
        return (UNKNOWN, "网络".into());
    };
    if limited(&d) {
        return (UNKNOWN, "限流".into());
    }
    if let Some(c) = d["code"].as_str().filter(|c| !c.is_empty()) {
        if c.contains("TooManyRequests") {
            return (UNKNOWN, "限流".into());
        }
        if c.contains("ShareLink") || c.contains("NotFound") {
            return (INVALID, c.to_string());
        }
        return (UNKNOWN, c.to_string());
    }
    if d["file_count"].as_i64().is_some_and(|n| n > 0) || d["share_name"].as_str().is_some() {
        return (VALID, "ok".into());
    }
    (UNKNOWN, "无数据".into())
}

// ---------------- 迅雷 / PikPak：匿名 captcha token ----------------
struct XlConf {
    cid: &'static str,
    ver: &'static str,
    pkg: &'static str,
    salts: &'static [&'static str],
    init: &'static str,
    action: &'static str,
    api: &'static str,
}

static XUNLEI: XlConf = XlConf {
    cid: "ZUBzD9J_XPXfn7f7",
    ver: "1.10.0.2633",
    pkg: "com.xunlei.browser",
    salts: &[
        "uWRwO7gPfdPB/0NfPtfQO+71",
        "F93x+qPluYy6jdgNpq+lwdH1ap6WOM+nfz8/V",
        "0HbpxvpXFsBK5CoTKam",
        "dQhzbhzFRcawnsZqRETT9AuPAJ+wTQso82mRv",
        "SAH98AmLZLRa6DB2u68sGhyiDh15guJpXhBzI",
        "unqfo7Z64Rie9RNHMOB",
        "7yxUdFADp3DOBvXdz0DPuKNVT35wqa5z0DEyEvf",
        "RBG",
        "ThTWPG5eC0UBqlbQ+04nZAptqGCdpv9o55A",
    ],
    init: "https://xluser-ssl.xunlei.com/v1/shield/captcha/init",
    action: "get:/drive/v1/share",
    api: "https://api-pan.xunlei.com/drive/v1/share",
};

static PIKPAK: XlConf = XlConf {
    cid: "YUMx5nI8ZU8Ap8pm",
    ver: "2.0.0",
    pkg: "mypikpak.com",
    salts: &[
        "C9qPpZLN8ucRTaTiUMWYS9cQvWOE",
        "+r6CQVxjzJV6LCV",
        "F",
        "pFJRC",
        "9WXYIDGrwTCz2OiVlgZa90qpECPD6olt",
        "/750aCr4lm/Sly/c",
        "RB+DT/gZCrbV",
        "",
        "CyLsf7hdkIRxRm215hl",
        "7xHvLi2tOYP0Y92b",
        "ZGTXXxu8E/MIWaEDB+Sm/",
        "1UI3",
        "E7fP5Pfijd+7K+t6Tg/NhuLq0eEUVChpJSkrKxpO",
        "ihtqpG6FMt65+Xk+tWUH2",
        "NhXXU9rg4XXdzo7u5o",
    ],
    init: "https://user.mypikpak.net/v1/shield/captcha/init",
    action: "GET:/drive/v1/share",
    api: "https://api-drive.mypikpak.net/drive/v1/share",
};

static XL_TOKENS: LazyLock<Mutex<HashMap<&'static str, (String, String, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn md5_hex(s: &str) -> String {
    Md5::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn xl_token(c: &XlConf, refresh: bool) -> Option<(String, String)> {
    let mut g = XL_TOKENS.lock().unwrap();
    if !refresh {
        if let Some((t, dev, exp)) = g.get(c.cid) {
            if Instant::now() < *exp && !t.is_empty() {
                return Some((t.clone(), dev.clone()));
            }
        }
    }
    let dev = crate::util::random_hex(16);
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis().to_string();
    let mut sign = format!("{}{}{}{}{}", c.cid, c.ver, c.pkg, dev, ts);
    for salt in c.salts {
        sign = md5_hex(&format!("{sign}{salt}"));
    }
    let body = json!({
        "action": c.action, "captcha_token": "", "client_id": c.cid, "device_id": dev,
        "meta": {"timestamp": ts, "captcha_sign": format!("1.{sign}"), "client_version": c.ver, "package_name": c.pkg, "user_id": ""},
        "redirect_uri": "xlaccsdk01://xunlei.com/callback?state=harbor"
    });
    let r = net::send(Request::post_json(c.init, &body).header("x-device-id", dev.clone()).header("x-client-id", c.cid).timeout(10)).ok()?;
    let d = r.json().ok()?;
    let tok = d["captcha_token"].as_str().filter(|t| !t.is_empty())?.to_string();
    let ttl = d["expires_in"].as_u64().unwrap_or(300).min(300).saturating_sub(30);
    g.insert(c.cid, (tok.clone(), dev.clone(), Instant::now() + Duration::from_secs(ttl)));
    Some((tok, dev))
}

fn xl_like(c: &XlConf, sid: &str, pw: &str) -> (&'static str, String) {
    for attempt in 0..2 {
        let Some((tok, dev)) = xl_token(c, attempt > 0) else { return (UNKNOWN, "拿不到验证令牌".into()) };
        let url = format!("{}?share_id={}&pass_code={}&limit=1", c.api, enc(sid), enc(pw));
        let Some(d) = json_or_empty(net::send(
            Request::get(&url).header("x-client-id", c.cid).header("x-device-id", dev).header("x-captcha-token", tok).timeout(10),
        )) else {
            return (UNKNOWN, "网络".into());
        };
        let st = d["share_status"].as_str().unwrap_or("");
        match st {
            "OK" => return (VALID, st.into()),
            "PASS_CODE_EMPTY" | "PASS_CODE_ERROR" => return (LOCKED, st.into()),
            "DELETED" | "NOT_FOUND" | "EXPIRED" | "SENSITIVE_RESOURCE" | "CANCELLED" | "BANNED" => return (INVALID, st.into()),
            _ => {}
        }
        let err = d["error"].as_str().unwrap_or("");
        if err.contains("captcha") && attempt == 0 {
            continue; // 令牌过期，重新取一次
        }
        return (UNKNOWN, if err.is_empty() { st.to_string() } else { err.to_string() });
    }
    (UNKNOWN, "验证失败".into())
}

// ---------------- 天翼 ----------------
fn tianyi(code: &str, pw: &str) -> (&'static str, String) {
    let sc = if pw.is_empty() { code.to_string() } else { format!("{code}（访问码：{pw}）") };
    let url = format!("https://cloud.189.cn/api/open/share/getShareInfoByCodeV2.action?shareCode={}", enc(&sc));
    let Some(d) = json_or_empty(net::send(
        Request::get(&url)
            .header("Accept", "application/json;charset=UTF-8")
            .header("Sign-Type", "1")
            .header("Referer", format!("https://cloud.189.cn/web/share?code={code}"))
            .timeout(10),
    )) else {
        return (UNKNOWN, "网络".into());
    };
    let rc = &d["res_code"];
    if rc.as_i64() == Some(0) {
        if d["needAccessCode"].as_i64() == Some(1) && d["shareId"].is_null() {
            return (LOCKED, "需要访问码".into());
        }
        return (VALID, "ok".into());
    }
    let s = rc.as_str().unwrap_or("");
    match s {
        "ErrorAccessCode" => (LOCKED, s.into()),
        "ShareInfoNotFound" | "ShareNotFound" | "FileNotFound" | "ShareExpiredError" | "ShareAuditNotPass" | "FolderNotFound" | "ShareAuditWaiting" => {
            (INVALID, s.into())
        }
        _ => (UNKNOWN, rc.to_string()),
    }
}

// ---------------- 123 ----------------
fn p123(key: &str, pw: &str) -> (&'static str, String) {
    let url = format!(
        "https://www.123865.com/b/api/share/get?limit=1&next=0&orderBy=file_id&orderDirection=desc&parentFileId=0&Page=1&shareKey={}&SharePwd={}",
        enc(key),
        enc(pw)
    );
    let Some(d) = json_or_empty(net::send(Request::get(&url).header("platform", "web").header("app-version", "3").header("User-Agent", net::UA_BROWSER).timeout(10))) else {
        return (UNKNOWN, "网络".into());
    };
    if limited(&d) {
        return (UNKNOWN, "限流".into());
    }
    let c = d["code"].as_i64().unwrap_or(-1);
    let m = d["message"].as_str().unwrap_or("");
    if c == 0 {
        if d["data"]["Expired"].as_bool() == Some(true) {
            return (INVALID, "已过期".into());
        }
        return if d["data"]["InfoList"].as_array().is_some_and(|a| !a.is_empty()) { (VALID, "list".into()) } else { (INVALID, "空分享".into()) };
    }
    if m.contains("提取码") {
        return (LOCKED, format!("{c} {m}"));
    }
    if c == 429 || m.contains("频繁") {
        return (UNKNOWN, "限流".into());
    }
    if matches!(c, 5103 | 5104 | 5107) || m.contains("不存在") || m.contains("过期") || m.contains("取消") {
        return (INVALID, format!("{c} {m}"));
    }
    (UNKNOWN, format!("{c} {m}"))
}

// ---------------- 115 ----------------
fn p115(code: &str, pw: &str) -> (&'static str, String) {
    let url = format!("https://115cdn.com/webapi/share/snap?share_code={}&receive_code={}&offset=0&limit=1&cid=", enc(code), enc(pw));
    let Some(d) = json_or_empty(net::send(
        Request::get(&url).header("Referer", "https://115cdn.com/").header("X-Requested-With", "XMLHttpRequest").header("User-Agent", net::UA_BROWSER).timeout(10),
    )) else {
        return (UNKNOWN, "网络".into());
    };
    if d["state"].as_bool() == Some(true) {
        let si = &d["data"]["shareinfo"];
        let ss = si["share_state"].to_string().trim_matches('"').to_string();
        let forbid = si["forbid_reason"].as_str().unwrap_or("");
        if ss == "1" && forbid.is_empty() {
            return (VALID, "share_state=1".into());
        }
        return (INVALID, format!("share_state={ss} {forbid}"));
    }
    match d["errno"].as_i64() {
        Some(4100012) | Some(4100008) => (LOCKED, "提取码".into()),
        Some(e @ (4100010 | 4100009 | 4100016 | 4100005 | 4100033 | 990002)) => (INVALID, e.to_string()),
        e => (UNKNOWN, format!("{e:?}")),
    }
}

// ---------------- 移动云盘：AES-128-CBC 加密的请求与响应 ----------------
const K139: &[u8; 16] = b"PVGDwmcvfs1uV3d1";

fn c139_encrypt(plain: &[u8]) -> String {
    let mut iv = [0u8; 16];
    let _ = getrandom::fill(&mut iv);
    let mut buf = vec![0u8; plain.len() + 16];
    buf[..plain.len()].copy_from_slice(plain);
    let ct = cbc::Encryptor::<aes::Aes128>::new(K139.into(), (&iv).into())
        .encrypt_padded_mut::<Pkcs7>(&mut buf, plain.len())
        .map(|c| c.to_vec())
        .unwrap_or_default();
    let mut all = iv.to_vec();
    all.extend(ct);
    base64::engine::general_purpose::STANDARD.encode(all)
}

fn c139_decrypt(b64: &str) -> Option<Value> {
    let raw = base64::engine::general_purpose::STANDARD.decode(b64.trim().trim_matches('"')).ok()?;
    if raw.len() < 32 {
        return None;
    }
    let (iv, ct) = raw.split_at(16);
    let mut buf = ct.to_vec();
    let pt = cbc::Decryptor::<aes::Aes128>::new(K139.into(), iv.into()).decrypt_padded_mut::<Pkcs7>(&mut buf).ok()?;
    serde_json::from_slice(pt).ok()
}

fn c139(link_id: &str, pw: &str) -> (&'static str, String) {
    let body = json!({
        "getOutLinkInfoReq": {"account": "", "linkID": link_id, "passwd": pw, "caSrt": 1, "coSrt": 1, "srtDr": 0, "bNum": 1, "pCaID": "root", "eNum": 1},
        "commonAccountInfo": {"account": "", "accountType": 1}
    });
    let enc_body = c139_encrypt(body.to_string().as_bytes());
    let mut req = Request::get("https://share-kd-njs.yun.139.com/yun-share/richlifeApp/devapp/IOutLink/getOutLinkInfoV6");
    req.method = "POST";
    req.body = Some(serde_json::to_vec(&Value::String(enc_body)).unwrap_or_default());
    let req = req
        .header("Content-Type", "application/json")
        .header("hcy-cool-flag", "1")
        .header("x-deviceinfo", "||3|12.27.0|chrome|131.0.0.0|5c7c68368f048245e1ce47f1c0f8f2d0||windows 10|1536X695|zh-CN|||")
        .header("User-Agent", net::UA_BROWSER)
        .timeout(10);
    let Ok(r) = net::send(req) else { return (UNKNOWN, "网络".into()) };
    let Some(d) = c139_decrypt(&r.text()) else { return (UNKNOWN, "解密失败".into()) };
    let rc = d["resultCode"].as_str().unwrap_or("");
    let desc = d["desc"].as_str().unwrap_or("");
    if rc == "0" && !d["data"].is_null() {
        return (VALID, "ok".into());
    }
    if desc.contains("提取码") || desc.contains("密码") {
        return (LOCKED, desc.into());
    }
    if rc == "200000727" || ["不存在", "取消", "失效", "过期", "违规"].iter().any(|k| desc.contains(k)) {
        return (INVALID, format!("{rc} {desc}"));
    }
    (UNKNOWN, format!("{rc} {desc}"))
}

// ---------------- 光鸭：access token → 文件列表 ----------------
fn guangya(sid: &str, pw: &str) -> (&'static str, String) {
    let post = |url: &str, body: Value| {
        json_or_empty(net::send(
            Request::post_json(url, &body).header("Origin", "https://www.guangyapan.com").header("Referer", "https://www.guangyapan.com/").timeout(10),
        ))
    };
    let Some(d) = post("https://api.guangyapan.com/userres/v1/get_share_access_token", json!({"shareId": sid, "code": pw})) else {
        return (UNKNOWN, "网络".into());
    };
    let Some(tok) = d["data"]["accessToken"].as_str().filter(|t| !t.is_empty()) else {
        let c = d["code"].to_string().trim_matches('"').to_string();
        return match c.as_str() {
            "209" => (LOCKED, c),
            "200" | "201" | "202" => (INVALID, c),
            _ => (UNKNOWN, c),
        };
    };
    let Some(d) = post(
        "https://api.guangyapan.com/userres/v1/get_share_page_files_list",
        json!({"pageSize": 1, "accessToken": tok, "parentId": "", "orderBy": 0, "sortType": 0}),
    ) else {
        return (UNKNOWN, "网络".into());
    };
    if d["data"]["list"].as_array().is_some_and(|a| !a.is_empty()) {
        return (VALID, "list".into());
    }
    if d["msg"].as_str() == Some("success") {
        (INVALID, "空分享".into())
    } else {
        (UNKNOWN, d["msg"].to_string())
    }
}

// ---------------- 写库、限速、批量 ----------------

pub fn check(core: &crate::Core, id: &str) -> Result<String, String> {
    let r = core.db.resource(id).ok_or("资源不存在")?;
    if r.provider == "magnet" {
        let (st, sw) = magnet_status(&[(r.share_id.as_str(), r.url.as_str())]).pop().unwrap_or((UNKNOWN, None));
        match sw {
            Some(sw) => core.db.set_swarm(id, st, sw.seeders, sw.leechers),
            None => core.db.set_health(id, st),
        }
        return Ok(st.to_string());
    }
    let status = gated(&r.provider, || probe_retry(&r));
    core.db.set_health(id, status);
    Ok(status.to_string())
}

fn probe_retry(r: &Resource) -> &'static str {
    let (st, why) = probe_detail(r);
    if st == UNKNOWN && why == "限流" {
        std::thread::sleep(Duration::from_millis(1500));
        return probe_detail(r).0;
    }
    st
}

/// 下载类（磁力 / ED2K）：放在「下载」分区，判活规则不同
pub fn is_download(provider: &str) -> bool {
    matches!(provider, "magnet" | "ed2k")
}

/// 一批磁力的状态与做种人数（与输入同序）；没有 Tracker 回答的是 (UNKNOWN, None)
/// 参数是 (share_id, 磁力链接)；会连同链接里自带的 Tracker 一起查
pub fn magnet_status(items: &[(&str, &str)]) -> Vec<(&'static str, Option<crate::swarm::Swarm>)> {
    let hashes: Vec<Option<[u8; 20]>> = items.iter().map(|(s, _)| crate::swarm::info_hash(s)).collect();
    let mut req: HashMap<[u8; 20], Vec<String>> = HashMap::new();
    for (h, (_, url)) in hashes.iter().zip(items) {
        if let Some(h) = h {
            let e = req.entry(*h).or_default();
            for t in crate::swarm::magnet_trackers(url) {
                if !e.contains(&t) {
                    e.push(t);
                }
            }
        }
    }
    let got = crate::swarm::scrape_with(req.into_iter().collect());
    hashes
        .iter()
        .map(|h| match h.and_then(|h| got.get(&h).copied()) {
            Some(sw) if sw.seeders > 0 => (VALID, Some(sw)),
            Some(sw) => (INVALID, Some(sw)),
            None => (UNKNOWN, None),
        })
        .collect()
}

fn stale(r: &Resource) -> bool {
    if r.provider == "magnet" {
        // 做种人数会变：查过 2 小时后重查（没查到的 20 分钟后重查）
        let Some(at) = r.health_checked_at.as_deref() else { return true };
        let Ok(t) = time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339) else { return true };
        let age = time::OffsetDateTime::now_utc() - t;
        return age > if r.health_status == UNKNOWN { time::Duration::minutes(20) } else { time::Duration::hours(2) };
    }
    if !checkable(&r.provider) {
        return false;
    }
    let Some(at) = r.health_checked_at.as_deref() else { return true };
    let Ok(t) = time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339) else { return true };
    let age = time::OffsetDateTime::now_utc() - t;
    match r.health_status.as_str() {
        INVALID | LOCKED => false,
        VALID => age > time::Duration::hours(6),
        _ => age > time::Duration::minutes(30),
    }
}

/// 并发闸门：全局 ≤32，每个网盘按耐受度限并发（max_parallel），阿里、百度、123、115 另有最小间隔
struct Gate {
    st: Mutex<(usize, HashMap<String, usize>, HashMap<String, Instant>)>,
    cv: Condvar,
}
static GATE: LazyLock<Gate> = LazyLock::new(|| Gate { st: Mutex::new((0, HashMap::new(), HashMap::new())), cv: Condvar::new() });

fn min_interval(provider: &str) -> Duration {
    match provider {
        "aliyun" => Duration::from_millis(1000),
        "123" | "115" => Duration::from_millis(300),
        _ => Duration::ZERO,
    }
}

fn max_parallel(provider: &str) -> usize {
    match provider {
        "quark" | "uc" | "xunlei" | "pikpak" | "guangya" | "mobile" | "tianyi" => 10,
        "aliyun" => 1,
        "baidu" => 8,
        _ => 3,
    }
}

fn gated<T>(provider: &str, f: impl FnOnce() -> T) -> T {
    {
        let mut g = GATE.st.lock().unwrap();
        loop {
            let per = *g.1.get(provider).unwrap_or(&0);
            let next = g.2.get(provider).copied();
            let now = Instant::now();
            if g.0 < 32 && per < max_parallel(provider) && next.is_none_or(|n| n <= now) {
                g.0 += 1;
                *g.1.entry(provider.to_string()).or_insert(0) += 1;
                g.2.insert(provider.to_string(), now + min_interval(provider));
                break;
            }
            let wait = next.filter(|n| *n > now).map(|n| n - now).unwrap_or(Duration::from_millis(200));
            g = GATE.cv.wait_timeout(g, wait).unwrap().0;
        }
    }
    let out = f();
    {
        let mut g = GATE.st.lock().unwrap();
        g.0 -= 1;
        if let Some(n) = g.1.get_mut(provider) {
            *n = n.saturating_sub(1);
        }
    }
    GATE.cv.notify_all();
    out
}

/// 能给用户的：`strict`（默认）只要确认有效的——检测失败的、以及没法检测的磁力 / ED2K 都不给；非严格时只剔除失效和锁住的
pub fn usable(r: &Resource, strict: bool) -> bool {
    // 下载类：只剔除确认无人做种的磁力；查不了的（ED2K、Tracker 不通）照样给
    if is_download(&r.provider) {
        return r.health_status != INVALID;
    }
    match r.health_status.as_str() {
        VALID => true,
        INVALID | LOCKED => false,
        _ => !strict,
    }
}

/// 批量检测（只测过期的），写回索引。返回 (可用的, 到截止时间还没来得及测的)，都保持原顺序。
/// `deadline` 之后不再开始新的检测，剩下的交回给调用方稍后再测。
pub fn validate(core: &crate::Core, items: Vec<Resource>, strict: bool, deadline: Option<Instant>) -> (Vec<Resource>, Vec<Resource>) {
    let results: Mutex<Vec<Option<&'static str>>> = Mutex::new(vec![None; items.len()]);
    let idx: Vec<usize> = (0..items.len()).filter(|&i| stale(&items[i])).collect();
    // 磁力一次批量查 Tracker
    let mag: Vec<usize> = idx.iter().copied().filter(|&i| items[i].provider == "magnet").collect();
    let mut swarms: HashMap<usize, crate::swarm::Swarm> = HashMap::new();
    if !mag.is_empty() && deadline.is_none_or(|d| Instant::now() < d) {
        let ids: Vec<(&str, &str)> = mag.iter().map(|&i| (items[i].share_id.as_str(), items[i].url.as_str())).collect();
        for (&i, (st, sw)) in mag.iter().zip(magnet_status(&ids)) {
            match sw {
                Some(sw) => {
                    core.db.set_swarm(&items[i].id, st, sw.seeders, sw.leechers);
                    swarms.insert(i, sw);
                }
                None => core.db.set_health(&items[i].id, st),
            }
            results.lock().unwrap()[i] = Some(st);
        }
    }
    let idx_rest: Vec<usize> = idx.iter().copied().filter(|&i| items[i].provider != "magnet").collect();
    net::map_concurrent(&idx_rest, 16, |&i| {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return;
        }
        let st = gated(&items[i].provider, || probe_retry(&items[i]));
        core.db.set_health(&items[i].id, st);
        results.lock().unwrap()[i] = Some(st);
    });
    let results = results.into_inner().unwrap();
    let now = crate::util::now_iso();
    let (mut ok, mut pending) = (vec![], vec![]);
    for (i, (mut r, st)) in items.into_iter().zip(results).enumerate() {
        match st {
            Some(st) => {
                r.health_status = st.to_string();
                r.health_checked_at = Some(now.clone());
                if let Some(sw) = swarms.get(&i) {
                    r.seeders = Some(sw.seeders);
                    r.leechers = Some(sw.leechers);
                }
            }
            None if idx.binary_search(&i).is_ok() => {
                pending.push(r);
                continue;
            }
            None => {}
        }
        if usable(&r, strict) {
            ok.push(r);
        }
    }
    (ok, pending)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c139_roundtrip() {
        let enc = c139_encrypt(br#"{"a":1}"#);
        assert_eq!(c139_decrypt(&format!("\"{enc}\"")).unwrap()["a"], 1);
    }

    #[test]
    fn usable_rules() {
        let mut r = Resource {
            id: "x".into(),
            title: String::new(),
            note: String::new(),
            url: String::new(),
            password: String::new(),
            provider: "quark".into(),
            share_id: String::new(),
            source: String::new(),
            source_url: String::new(),
            discovered_at: String::new(),
            updated_at: String::new(),
            health_status: UNKNOWN.into(),
            health_checked_at: None,
            size: String::new(),
            seeders: None,
            leechers: None,
        };
        assert!(!usable(&r, true));
        assert!(usable(&r, false));
        r.provider = "magnet".into();
        assert!(usable(&r, true));
        r.health_status = INVALID.into();
        assert!(!usable(&r, true));
        r.provider = "quark".into();
        r.health_status = LOCKED.into();
        assert!(!usable(&r, false));
    }
}
