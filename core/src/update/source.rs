//! 去哪里找新版本：官网镜像（product.lemonit.cn）与 GitHub Releases。
//!
//! 官网镜像的启动器定时从 GitHub 同步 Release，最新版本的文件全部到齐后才写 current.json：
//!
//! ```json
//! {"schema":1,"product":"LemonTVs","version":"1.0.17","tag":"v1.0.17","publishedAt":"…","dir":"1.0.17/","notes":"…",
//!  "files":[{"name":"SHA256SUMS","size":1234}, …]}
//! ```
//!
//! 文件在 `<镜像地址><dir><name>`。两边同时查，取版本号大的；一样新时用官网（国内访问快），官网的文件下载失败时改用
//! GitHub 上同一个文件；一边查失败就用另一边，官网 404 当作没有。两边都经同一把公钥验签，镜像只是搬运，改不了任何东西。

use crate::net;
use serde_json::Value;
use std::cmp::Ordering;
use std::time::Duration;

pub const DEFAULT_PORTAL: &str = "https://product.lemonit.cn/lemon-tvs/releases/";
pub const GITHUB_API: &str = "https://api.github.com/repos/LemonITCN/lemon-tvs/releases?per_page=30";
pub const GITHUB_DOWNLOAD: &str = "https://github.com/LemonITCN/lemon-tvs/releases/download/";
pub const GITHUB_PAGE: &str = "https://github.com/LemonITCN/lemon-tvs/releases/tag/";
/// 关闭官网（off）或换镜像地址的环境变量
pub const PORTAL_ENV: &str = "LEMON_TVS_UPDATE_PORTAL";

#[derive(Clone, Debug)]
pub struct Sources {
    /// 官网镜像地址（以 / 结尾）；None 表示不查官网
    pub portal: Option<String>,
    pub github_api: String,
    pub github_download: String,
    pub github_page: String,
}

impl Sources {
    pub fn from_env() -> Sources {
        let portal = match std::env::var(PORTAL_ENV).map(|v| v.trim().to_string()).unwrap_or_default() {
            v if v.is_empty() => Some(DEFAULT_PORTAL.to_string()),
            v if v.eq_ignore_ascii_case("off") || v == "0" || v.eq_ignore_ascii_case("false") => None,
            v if v.ends_with('/') => Some(v),
            v => Some(format!("{v}/")),
        };
        Sources { portal, github_api: GITHUB_API.into(), github_download: GITHUB_DOWNLOAD.into(), github_page: GITHUB_PAGE.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// 主地址下载失败时用的备用地址（官网文件 → GitHub 同名文件）
    pub fallback: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub published_at: String,
    pub url: String,
    /// portal / github
    pub source: &'static str,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

// ---------- 版本号 ----------

/// 解析「主.次.修订」（前面可带 v）。带预发布标记（-）或无法解析的返回 None：只升级到正式版。
pub fn parse_version(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split('+').next().unwrap_or("");
    if v.is_empty() || v.contains('-') {
        return None;
    }
    v.split('.').map(|p| if p.is_empty() || p.len() > 9 || !p.bytes().all(|b| b.is_ascii_digit()) { None } else { p.parse().ok() }).collect()
}

/// 比较两个正式版版本号；无法解析的一律视为最旧
pub fn compare(a: &str, b: &str) -> Ordering {
    match (parse_version(a), parse_version(b)) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Less,
        (_, None) => Ordering::Greater,
        (Some(x), Some(y)) => {
            for i in 0..x.len().max(y.len()) {
                let c = x.get(i).unwrap_or(&0).cmp(y.get(i).unwrap_or(&0));
                if c != Ordering::Equal {
                    return c;
                }
            }
            Ordering::Equal
        }
    }
}

fn safe_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('.') && !n.contains('/') && !n.contains('\\')
}

fn enc(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string().replace("%2E", ".").replace("%2D", "-").replace("%5F", "_")
}

fn allowed_base(u: &str) -> bool {
    match url::Url::parse(u) {
        Ok(x) => x.scheme() == "https" || (x.scheme() == "http" && matches!(x.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))),
        Err(_) => false,
    }
}

// ---------- 官网 ----------

/// 解析 current.json；预发布版当作没有（Ok(None)）
pub fn parse_portal(v: &Value, base: &str, s: &Sources) -> Result<Option<Release>, String> {
    let bad = || "检查新版本失败（官网）：版本信息不正确".to_string();
    let ver = v["version"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if ver.is_empty() || ver.contains('/') || ver.contains('\\') || v["dir"].as_str() != Some(&format!("{ver}/")) {
        return Err(bad());
    }
    if ver.contains('-') {
        return Ok(None);
    }
    if parse_version(&ver).is_none() {
        return Err(bad());
    }
    let tag = v["tag"].as_str().filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| format!("v{ver}"));
    if tag.trim_start_matches('v') != ver || tag.contains('/') {
        return Err(bad());
    }
    let mut rel = Release {
        version: ver.clone(),
        tag: tag.clone(),
        notes: v["notes"].as_str().unwrap_or("").to_string(),
        published_at: v["publishedAt"].as_str().unwrap_or("").to_string(),
        url: format!("{}{}", s.github_page, enc(&tag)),
        source: "portal",
        assets: vec![],
    };
    for f in v["files"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or("");
        if !safe_name(name) {
            continue;
        }
        rel.assets.push(Asset {
            name: name.to_string(),
            size: f["size"].as_u64().unwrap_or(0),
            url: format!("{base}{ver}/{}", enc(name)),
            fallback: Some(format!("{}{}/{}", s.github_download, enc(&tag), enc(name))),
        });
    }
    Ok(Some(rel))
}

fn check_portal(s: &Sources, base: &str) -> Result<Option<Release>, String> {
    if !allowed_base(base) {
        return Err("官网镜像地址必须是 HTTPS".into());
    }
    let url = format!("{base}current.json");
    let r = net::send(net::Request::get(&url).header("Cache-Control", "no-cache").timeout(15)).map_err(|e| format!("检查新版本失败（官网）：{e}"))?;
    if r.status == 404 {
        return Ok(None);
    }
    if !r.ok() {
        return Err(format!("检查新版本失败（官网）：HTTP {}", r.status));
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| "检查新版本失败（官网）：返回内容无法解析".to_string())?;
    parse_portal(&v, base, s)
}

// ---------- GitHub ----------

/// 从 Releases 列表里取 v* 标签、版本号最大的正式版
pub fn parse_github(list: &Value, s: &Sources) -> Option<Release> {
    let mut best: Option<Release> = None;
    for r in list.as_array().into_iter().flatten() {
        if r["draft"].as_bool().unwrap_or(false) || r["prerelease"].as_bool().unwrap_or(false) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("");
        if !tag.starts_with('v') || tag.contains('/') || parse_version(tag).is_none() {
            continue;
        }
        let ver = tag.trim_start_matches('v').to_string();
        if best.as_ref().is_some_and(|b| compare(&ver, &b.version) != Ordering::Greater) {
            continue;
        }
        let assets = r["assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let name = a["name"].as_str()?;
                let url = a["browser_download_url"].as_str()?;
                (safe_name(name) && allowed_base(url)).then(|| Asset { name: name.into(), size: a["size"].as_u64().unwrap_or(0), url: url.into(), fallback: None })
            })
            .collect();
        best = Some(Release {
            version: ver,
            tag: tag.to_string(),
            notes: r["body"].as_str().unwrap_or("").to_string(),
            published_at: r["published_at"].as_str().unwrap_or("").to_string(),
            url: r["html_url"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}{}", s.github_page, enc(tag))),
            source: "github",
            assets,
        });
    }
    best
}

fn check_github(s: &Sources) -> Result<Option<Release>, String> {
    let r = net::send(net::Request::get(&s.github_api).header("Accept", "application/vnd.github+json").timeout(20))
        .map_err(|e| format!("检查新版本失败（GitHub）：{e}"))?;
    if r.status == 403 || r.status == 429 {
        return Err("检查新版本失败（GitHub）：请求太频繁，稍后再试".into());
    }
    if !r.ok() {
        return Err(format!("检查新版本失败（GitHub）：HTTP {}", r.status));
    }
    let v: Value = serde_json::from_slice(&r.body).map_err(|_| "检查新版本失败（GitHub）：返回内容无法解析".to_string())?;
    Ok(parse_github(&v, s))
}

/// 两边同时查，按规则合并。Ok(None) 表示两边都还没有正式版。
pub fn fetch_latest(s: &Sources) -> Result<Option<Release>, String> {
    let Some(base) = s.portal.clone() else { return check_github(s) };
    let (portal, github) = std::thread::scope(|sc| {
        let p = sc.spawn(|| check_portal(s, &base));
        let g = check_github(s);
        (p.join().unwrap_or_else(|_| Err("检查新版本失败（官网）".into())), g)
    });
    merge(portal, github)
}

/// 合并两边的结果：取版本号大的；一样新时用官网并补上 GitHub 的备用地址与官网没有的文件
pub fn merge(portal: Result<Option<Release>, String>, github: Result<Option<Release>, String>) -> Result<Option<Release>, String> {
    let (p, g) = match (portal, github) {
        (Err(_), Err(ge)) => return Err(ge),
        (Ok(None), Err(ge)) => return Err(ge), // 官网没有而 GitHub 查不了：不能当成「没有新版本」
        (Ok(p), Err(_)) => return Ok(p),
        (Err(_), Ok(g)) => return Ok(g),
        (Ok(p), Ok(g)) => (p, g),
    };
    match (p, g) {
        (None, g) => Ok(g),
        (p, None) => Ok(p),
        (Some(p), Some(g)) => match compare(&g.version, &p.version) {
            Ordering::Greater => Ok(Some(g)),
            Ordering::Less => Ok(Some(p)),
            Ordering::Equal => {
                let mut p = p;
                for a in p.assets.iter_mut() {
                    if let Some(ga) = g.asset(&a.name) {
                        a.fallback = Some(ga.url.clone());
                        if a.size == 0 {
                            a.size = ga.size;
                        }
                    }
                }
                for ga in &g.assets {
                    if p.asset(&ga.name).is_none() {
                        p.assets.push(ga.clone());
                    }
                }
                p.url = g.url.clone();
                if p.notes.is_empty() {
                    p.notes = g.notes.clone();
                }
                if p.published_at.is_empty() {
                    p.published_at = g.published_at.clone();
                }
                Ok(Some(p))
            }
        },
    }
}

// ---------- 下载 ----------

/// 下载一个小文件（签名清单等），主地址失败时用备用地址
pub fn fetch_small(a: &Asset, max: u64) -> Result<Vec<u8>, String> {
    let once = |u: &str| -> Result<Vec<u8>, String> {
        let mut req = net::Request::get(u).header("Cache-Control", "no-cache").timeout(30);
        req.max_bytes = max;
        let r = net::send(req)?;
        if !r.ok() {
            return Err(format!("HTTP {}", r.status));
        }
        Ok(r.body)
    };
    match once(&a.url) {
        Ok(b) => Ok(b),
        Err(e) => match &a.fallback {
            Some(f) => once(f).map_err(|e2| format!("下载 {} 失败：{e2}", a.name)),
            None => Err(format!("下载 {} 失败：{e}", a.name)),
        },
    }
}

/// 下载大文件：`begin` 在每次尝试前调用（清空已写的内容），`chunk` 处理每一块（返回 Err 中止）。
/// 主地址失败时用备用地址重下一次；`chunk` 主动中止（取消、超出大小）时不再换地址。
pub fn download_large(
    a: &Asset,
    begin: &mut dyn FnMut() -> Result<(), String>,
    chunk: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut stopped: Option<String> = None;
    let mut once = |u: &str, stopped: &mut Option<String>| -> Result<(), String> {
        begin()?;
        let st = net::download(u, Duration::from_secs(3600), &mut |b| {
            chunk(b).inspect_err(|e| *stopped = Some(e.clone()))
        })?;
        if !(200..300).contains(&st) {
            return Err(format!("HTTP {st}"));
        }
        Ok(())
    };
    match once(&a.url, &mut stopped) {
        Ok(()) => Ok(()),
        Err(e) => {
            if let Some(s) = stopped {
                return Err(s);
            }
            match a.fallback.clone() {
                Some(f) => once(&f, &mut stopped).map_err(|e2| stopped.clone().unwrap_or_else(|| format!("下载 {} 失败：{e2}", a.name))),
                None => Err(format!("下载 {} 失败：{e}", a.name)),
            }
        }
    }
}
