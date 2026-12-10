//! 客户端自动更新（docs/api.md「自动更新」）。
//!
//! - 检查：官网镜像与 GitHub 同时查、取较新（source.rs），结果缓存在内存里。
//! - 下载：先取 SHA256SUMS 与 SHA256SUMS.sig 用内置 Ed25519 公钥验签（sign.rs），再下载本机的安装包到
//!   `<数据目录>/update/`，边下边算 SHA-256，与清单一致才留下（verified.json 记下文件名、版本与哈希）。
//! - 安装：再核对一次，把命令行程序 lemon-tvs 拷到 `<数据目录>/update/helper-*/` 当替换程序独立启动（helper.rs），
//!   界面随即退出；替换程序等界面退出后安装并重新打开。deb / rpm 只下载校验，给出包管理器命令。
//!
//! 不接受降级与同版本；任何一步失败都保留原程序，结果写 `<数据目录>/update/last.json`，下次启动时读回。

pub mod helper;
pub mod sign;
pub mod source;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use source::{Asset, Release, Sources};
use std::cmp::Ordering as Ord;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const KIND_APP: &str = "app_bundle";
pub const KIND_INSTALLER: &str = "installer";
pub const KIND_PORTABLE: &str = "portable";
pub const KIND_TARBALL: &str = "tarball";
pub const KIND_DEB: &str = "deb";
pub const KIND_RPM: &str = "rpm";
/// 无头版（只有命令行 lemon-tvs，常驻运行 serve 提供 Web 端；docs/web.md）
pub const KIND_HEADLESS: &str = "headless";

/// 这个程序是不是官方无头版（CI 编无头版时设环境变量 LEMON_TVS_HEADLESS=1）
pub const HEADLESS_BUILD: bool = option_env!("LEMON_TVS_HEADLESS").is_some();

pub const DIR_NAME: &str = "update";
pub const MANIFEST: &str = "verified.json";
pub const RESULT: &str = "last.json";
pub const LOCK: &str = "helper.lock";
pub const HELPER_PREFIX: &str = "helper-";
pub const STAGE_PREFIX: &str = ".LemonTVs-update-";

const MAX_PACKAGE: u64 = 1 << 30;
const MAX_SUMS: u64 = 1 << 20;
const MAX_SIG: u64 = 4 << 10;

/// 安装包文件名（与 .github/workflows/build.yml 发布、并进签名清单的文件名一致）。arch 为 Rust 的 x86_64 / aarch64。
pub fn package_name(kind: &str, ver: &str, arch: &str) -> String {
    let ver = ver.trim_start_matches('v');
    let (win, deb) = match arch {
        "x86_64" => ("x64", "amd64"),
        "aarch64" => ("arm64", "arm64"),
        _ => return String::new(),
    };
    if ver.is_empty() {
        return String::new();
    }
    match kind {
        KIND_APP => format!("LemonTVs-{ver}-macos-universal.dmg"),
        KIND_INSTALLER => format!("LemonTVs-{ver}-windows-{win}-setup.exe"),
        KIND_PORTABLE => format!("LemonTVs-{ver}-windows-{win}-portable.zip"),
        KIND_TARBALL => format!("LemonTVs-{ver}-linux-{arch}.tar.gz"),
        KIND_DEB => format!("lemon-tvs_{ver}_{deb}.deb"),
        KIND_RPM => format!("lemon-tvs-{ver}-1.{arch}.rpm"),
        KIND_HEADLESS => format!("lemon-tvs-{ver}-linux-{arch}-headless.tar.gz"),
        _ => String::new(),
    }
}

/// 这台电脑上程序是怎么装的
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Install {
    pub kind: String,
    /// 要替换的：LemonTVs.app、程序目录（Windows）或安装目录（Linux tar.gz）
    pub target: PathBuf,
    /// 装好后打开的：LemonTVs.app 或界面程序
    pub relaunch: PathBuf,
    /// 拷出来当替换程序的命令行程序 lemon-tvs
    pub cli: PathBuf,
}

fn exe_name(os: &str, base: &str) -> String {
    if os == "windows" {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// 按程序位置判断安装方式。`exe` 可以是界面程序，也可以是命令行 lemon-tvs。
pub fn detect(exe: &Path, os: &str, dpkg_list: &Path) -> Result<Install, String> {
    detect_with(exe, os, dpkg_list, HEADLESS_BUILD)
}

/// `headless`：当前程序是官方无头版。无头版只认它自己（不在 /usr/bin、目录里没有界面程序）
pub fn detect_with(exe: &Path, os: &str, dpkg_list: &Path, headless: bool) -> Result<Install, String> {
    let dir = exe.parent().ok_or("找不到程序目录")?.to_path_buf();
    match os {
        "macos" => {
            let contents = dir.parent();
            let app = contents.and_then(Path::parent);
            let ok = matches!(dir.file_name().and_then(|x| x.to_str()), Some("MacOS" | "Helpers"))
                && contents.and_then(|c| c.file_name()).and_then(|x| x.to_str()) == Some("Contents")
                && app.and_then(|a| a.extension()).and_then(|x| x.to_str()) == Some("app");
            let Some(app) = app.filter(|_| ok) else {
                return Err("当前运行的不是安装好的 LemonTVs.app（开发版），不能在线更新".into());
            };
            let s = app.to_string_lossy();
            if s.contains("/AppTranslocation/") || s.starts_with("/Volumes/") {
                return Err("LemonTVs 是直接从下载位置或 DMG 里运行的，请先把 LemonTVs.app 拖进「应用程序」文件夹再更新".into());
            }
            let cli = app.join("Contents/Helpers/lemon-tvs");
            if !cli.is_file() {
                return Err("LemonTVs.app 里缺少 lemon-tvs，不能在线更新".into());
            }
            Ok(Install { kind: KIND_APP.into(), target: app.to_path_buf(), relaunch: app.to_path_buf(), cli })
        }
        "windows" => {
            let ui = dir.join("LemonTVs.exe");
            let cli = dir.join("lemon-tvs.exe");
            if !ui.is_file() || !cli.is_file() {
                return Err("程序目录里没有 LemonTVs.exe 与 lemon-tvs.exe（开发版），不能在线更新".into());
            }
            let installer = std::fs::read_dir(&dir).ok().into_iter().flatten().flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.starts_with("unins") && n.ends_with(".exe")
            });
            let kind = if installer { KIND_INSTALLER } else { KIND_PORTABLE };
            Ok(Install { kind: kind.into(), target: dir, relaunch: ui, cli })
        }
        "linux" => {
            if dir == Path::new("/usr/bin") {
                let kind = if dpkg_list.is_file() { KIND_DEB } else { KIND_RPM };
                return Ok(Install { kind: kind.into(), target: dir.clone(), relaunch: dir.join("LemonTVs"), cli: dir.join("lemon-tvs") });
            }
            let ui = dir.join("LemonTVs");
            let cli = dir.join("lemon-tvs");
            if headless && !ui.is_file() && cli.is_file() {
                return Ok(Install { kind: KIND_HEADLESS.into(), target: dir, relaunch: PathBuf::new(), cli });
            }
            if !ui.is_file() || !cli.is_file() {
                return Err("安装目录里没有 LemonTVs 与 lemon-tvs（开发版），不能在线更新".into());
            }
            Ok(Install { kind: KIND_TARBALL.into(), target: dir, relaunch: ui, cli })
        }
        _ => Err("这个系统没有图形客户端安装包".into()),
    }
}

/// 能在 dir 里建文件（替换时在旁边建临时目录再改名）
pub fn can_write_dir(dir: &Path) -> Result<(), String> {
    let p = dir.join(format!(".lemon-tvs-write-test-{}", crate::util::random_hex(4)));
    match std::fs::File::create(&p) {
        Ok(_) => {
            let _ = std::fs::remove_file(&p);
            Ok(())
        }
        Err(_) => Err(format!("没有权限写入 {}（用安装 LemonTVs 的账号运行，或者到下载页手动安装新版本）", dir.display())),
    }
}

pub fn sha256_file(p: &Path) -> Result<(String, u64), String> {
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut buf).map_err(|e| e.to_string())?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    Ok((hex(&h.finalize()), n))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn write_atomic(p: &Path, b: &[u8]) -> Result<(), String> {
    let tmp = p.with_extension(format!("tmp-{}", crate::util::random_hex(4)));
    std::fs::write(&tmp, b).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct UpdateResult {
    pub ok: bool,
    pub from: String,
    pub to: String,
    pub at: String,
    pub message: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Download {
    pub state: String,
    pub version: String,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}

impl Default for Download {
    fn default() -> Self {
        Download { state: "idle".into(), version: String::new(), name: String::new(), done: 0, total: 0, error: None }
    }
}

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;
pub type Spawn = Arc<dyn Fn(&Path, &[String]) -> Result<(), String> + Send + Sync>;

pub struct Options {
    pub data_dir: PathBuf,
    pub current: String,
    pub sources: Sources,
    pub public_key: [u8; 32],
    /// 程序路径（None 为本进程），据此判断安装方式
    pub exe: Option<PathBuf>,
    pub os: String,
    pub arch: String,
    pub dpkg_list: PathBuf,
    /// 状态变化时调用（参数为 UpdateInfo）
    pub emit: Option<Emit>,
    /// 启动替换程序（None 为脱离本进程启动）
    pub spawn: Option<Spawn>,
}

impl Options {
    pub fn new(data_dir: &Path, current: &str) -> Options {
        Options {
            data_dir: data_dir.to_path_buf(),
            current: current.to_string(),
            sources: Sources::from_env(),
            public_key: sign::builtin_public_key(),
            exe: None,
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            dpkg_list: PathBuf::from("/var/lib/dpkg/info/lemon-tvs.list"),
            emit: None,
            spawn: None,
        }
    }
}

#[derive(Default)]
struct State {
    rel: Option<Release>,
    checked_at: Option<String>,
    error: Option<String>,
    checking: bool,
    dl: Download,
    cancel: Option<Arc<AtomicBool>>,
    last_emit: Option<Instant>,
    applying: bool,
    last: Option<UpdateResult>,
}

pub struct Service {
    o: Options,
    dir: PathBuf,
    st: Mutex<State>,
}

struct Plan {
    install: Install,
    asset: String,
    action: &'static str,
    reason: String,
}

impl Service {
    pub fn new(o: Options) -> Service {
        let dir = o.data_dir.join(DIR_NAME);
        let s = Service { o, dir, st: Mutex::new(State::default()) };
        s.startup();
        s
    }

    pub fn current(&self) -> &str {
        &self.o.current
    }

    /// 读回替换程序上次留下的结果；清理用过的替换程序、没下完的文件与不再需要的安装包
    fn startup(&self) {
        let p = self.dir.join(RESULT);
        if let Ok(b) = std::fs::read(&p) {
            match serde_json::from_slice::<UpdateResult>(&b) {
                Ok(r) if !r.ok && !r.to.is_empty() => self.st.lock().unwrap().last = Some(r),
                _ => {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        let mut m = self.manifest();
        if m.as_ref().is_some_and(|m| source::compare(&m.version, &self.o.current) != Ord::Greater) {
            let _ = std::fs::remove_file(self.dir.join(MANIFEST));
            m = None;
        }
        let keep = m.as_ref().map(|m| m.name.clone()).unwrap_or_default();
        if let Some(m) = m {
            self.st.lock().unwrap().dl = Download { state: "ready".into(), version: m.version, name: m.name, done: m.size, total: m.size, error: None };
        }
        self.prune(&keep);
    }

    fn prune(&self, keep: &str) {
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n == MANIFEST || n == RESULT || n == LOCK || (!keep.is_empty() && n == keep) {
                continue;
            }
            let p = e.path();
            let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        }
    }

    fn manifest(&self) -> Option<Manifest> {
        let b = std::fs::read(self.dir.join(MANIFEST)).ok()?;
        let m: Manifest = serde_json::from_slice(&b).ok()?;
        let ok = !m.name.is_empty() && !m.name.contains('/') && !m.name.contains('\\') && !m.name.starts_with('.') && m.sha256.len() == 64;
        ok.then_some(m)
    }

    fn exe(&self) -> Result<PathBuf, String> {
        let exe = match &self.o.exe {
            Some(p) => p.clone(),
            None => std::env::current_exe().map_err(|e| format!("找不到程序路径：{e}"))?,
        };
        let p = std::fs::canonicalize(&exe).unwrap_or(exe);
        // Windows 的 canonicalize 会加 \\?\ 前缀，去掉（传给安装程序与重新打开时用普通路径）
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\").filter(|r| !r.starts_with("UNC")) {
            return Ok(PathBuf::from(rest));
        }
        Ok(p)
    }

    fn plan(&self, ver: &str) -> Plan {
        let mut p = Plan { install: Install::default(), asset: String::new(), action: "restart", reason: String::new() };
        let inst = match self.exe().and_then(|e| detect(&e, &self.o.os, &self.o.dpkg_list)) {
            Ok(i) => i,
            Err(e) => {
                p.reason = e;
                return p;
            }
        };
        if inst.kind == KIND_DEB || inst.kind == KIND_RPM {
            p.action = "manual";
        }
        p.asset = package_name(&inst.kind, ver, &self.o.arch);
        if !ver.is_empty() && p.asset.is_empty() {
            p.reason = format!("没有 {} 架构的安装包", self.o.arch);
        } else if p.action == "restart" {
            let dir = match inst.kind.as_str() {
                KIND_APP | KIND_PORTABLE => inst.target.parent().map(Path::to_path_buf),
                KIND_TARBALL | KIND_HEADLESS => Some(inst.target.clone()),
                _ => None, // 安装程序自己处理位置与权限
            };
            if let Some(d) = dir {
                if let Err(e) = can_write_dir(&d) {
                    p.reason = e;
                }
            }
        }
        p.install = inst;
        p
    }

    /// 最近一次检查的结果与下载状态（不联网）
    pub fn info(&self) -> Value {
        let st = self.st.lock().unwrap();
        let rel = st.rel.clone();
        let mut dl = st.dl.clone();
        let (checking, checked_at, error, last) = (st.checking, st.checked_at.clone(), st.error.clone(), st.last.clone());
        drop(st);
        let ver = rel.as_ref().map(|r| r.version.clone()).unwrap_or_default();
        let available = rel.as_ref().is_some_and(|r| source::compare(&r.version, &self.o.current) == Ord::Greater);
        let p = self.plan(&ver);
        let mut reason = String::new();
        let (mut asset, mut size) = (String::new(), 0u64);
        if let Some(r) = rel.as_ref().filter(|_| available) {
            if !p.reason.is_empty() {
                reason = p.reason.clone();
            } else if let Some(a) = r.asset(&p.asset) {
                asset = a.name.clone();
                size = a.size;
                if r.asset(sign::SUMS_NAME).is_none() || r.asset(sign::SIG_NAME).is_none() {
                    reason = "这个版本没有发布签名（SHA256SUMS.sig），不能在线更新".into();
                }
            } else {
                reason = format!("这个版本没有本机的安装包（{}）", p.asset);
            }
        } else if rel.is_some() {
            reason = "已是最新版本".into();
        } else if let Some(e) = &error {
            reason = e.clone();
        } else if checked_at.is_some() {
            reason = "还没有发布任何正式版".into();
        } else {
            reason = "还没有检查过更新".into();
        }
        if dl.state == "ready" && rel.is_some() && (rel.as_ref().map(|r| r.version.as_str()) != Some(dl.version.as_str()) || dl.name != p.asset) {
            dl = Download::default(); // 下载好的不是现在要装的（又出了新版本，或换了安装方式）
        }
        json!({
            "current": self.o.current,
            "latest": rel.as_ref().map(|r| r.version.clone()),
            "available": available,
            "notes": rel.as_ref().map(|r| r.notes.clone()).unwrap_or_default(),
            "published_at": rel.as_ref().map(|r| r.published_at.clone()).unwrap_or_default(),
            "release_url": rel.as_ref().map(|r| r.url.clone()).unwrap_or_else(|| "https://github.com/LemonITCN/lemon-tvs/releases".into()),
            "source": rel.as_ref().map(|r| r.source).unwrap_or(""),
            "checking": checking,
            "checked_at": checked_at,
            "error": error,
            "kind": p.install.kind,
            "action": p.action,
            "asset": asset,
            "size": size,
            "can_install": reason.is_empty(),
            "reason": reason,
            "download": dl,
            "last_result": last,
        })
    }

    fn emit(&self, force: bool) {
        let Some(f) = self.o.emit.clone() else { return };
        {
            let mut st = self.st.lock().unwrap();
            if !force && st.last_emit.is_some_and(|t| t.elapsed().as_millis() < 300) {
                return;
            }
            st.last_emit = Some(Instant::now());
        }
        f(self.info());
    }

    /// 联网检查（两边同时查）
    pub fn check(&self) -> Value {
        {
            let mut st = self.st.lock().unwrap();
            if st.checking {
                drop(st);
                return self.info();
            }
            st.checking = true;
        }
        self.emit(true);
        let r = source::fetch_latest(&self.o.sources);
        {
            let mut st = self.st.lock().unwrap();
            st.checking = false;
            st.checked_at = Some(crate::util::now_iso());
            match r {
                Ok(rel) => {
                    st.error = None;
                    if rel.is_some() || st.rel.is_none() {
                        st.rel = rel;
                    }
                }
                Err(e) => st.error = Some(e),
            }
        }
        self.emit(true);
        self.info()
    }

    /// 后台下载并校验安装包，立即返回
    pub fn download(self: &Arc<Self>) -> Result<Value, String> {
        if self.st.lock().unwrap().rel.is_none() {
            self.check();
        }
        let info = self.info();
        let rel = self.st.lock().unwrap().rel.clone().ok_or("还没有发布任何正式版")?;
        if !info["available"].as_bool().unwrap_or(false) {
            return Err("已是最新版本".into());
        }
        if !info["can_install"].as_bool().unwrap_or(false) {
            return Err(info["reason"].as_str().unwrap_or("不能在线更新").to_string());
        }
        let name = info["asset"].as_str().unwrap_or("").to_string();
        let pkg = rel.asset(&name).cloned().ok_or("没有本机的安装包")?;
        let sums = rel.asset(sign::SUMS_NAME).cloned().ok_or("缺少 SHA256SUMS")?;
        let sig = rel.asset(sign::SIG_NAME).cloned().ok_or("缺少 SHA256SUMS.sig")?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut st = self.st.lock().unwrap();
            if st.dl.state == "downloading" {
                drop(st);
                return Ok(self.info());
            }
            if st.dl.state == "ready" && st.dl.version == rel.version && st.dl.name == pkg.name && self.manifest().is_some_and(|m| m.name == pkg.name) {
                drop(st);
                return Ok(self.info());
            }
            st.dl = Download { state: "downloading".into(), version: rel.version.clone(), name: pkg.name.clone(), done: 0, total: pkg.size, error: None };
            st.cancel = Some(cancel.clone());
        }
        self.emit(true);
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.fetch_package(&rel.version, &pkg, &sums, &sig, &cancel);
            {
                let mut st = me.st.lock().unwrap();
                st.cancel = None;
                match r {
                    Ok(n) => {
                        st.dl.state = "ready".into();
                        st.dl.done = n;
                        st.dl.total = n;
                        st.dl.error = None;
                    }
                    Err(e) => {
                        st.dl.state = "failed".into();
                        st.dl.error = Some(if cancel.load(Ordering::Relaxed) { "已取消下载".into() } else { e });
                    }
                }
            }
            me.emit(true);
        });
        Ok(self.info())
    }

    pub fn cancel(&self) -> Value {
        if let Some(c) = self.st.lock().unwrap().cancel.as_ref() {
            c.store(true, Ordering::Relaxed);
        }
        self.info()
    }

    pub fn dismiss(&self) -> Value {
        self.st.lock().unwrap().last = None;
        let _ = std::fs::remove_file(self.dir.join(RESULT));
        self.emit(true);
        self.info()
    }

    /// 同步下载（先验签名清单，再下安装包并核对 SHA-256）；返回安装包大小。测试直接调用。
    pub fn fetch_package(&self, ver: &str, pkg: &Asset, sums_a: &Asset, sig_a: &Asset, cancel: &AtomicBool) -> Result<u64, String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("无法创建 {}：{e}", self.dir.display()))?;
        let sums = source::fetch_small(sums_a, MAX_SUMS)?;
        let sig = source::fetch_small(sig_a, MAX_SIG)?;
        sign::verify_sums(&self.o.public_key, &sums, &sig)?;
        let list = sign::parse_sums(&sums)?;
        let want = list.get(&pkg.name).cloned().ok_or_else(|| format!("签名清单里没有 {}（清单与版本 {ver} 不符），拒绝更新", pkg.name))?;
        let dest = self.dir.join(&pkg.name);
        if let Some(m) = self.manifest().filter(|m| m.name == pkg.name && m.version == ver && m.sha256 == want) {
            if sha256_file(&dest).is_ok_and(|(h, _)| h == want) {
                return Ok(m.size);
            }
        }
        let _ = std::fs::remove_file(self.dir.join(MANIFEST));
        let part = self.dir.join(format!("{}.part", pkg.name));
        let file: Mutex<Option<std::fs::File>> = Mutex::new(None);
        let hasher: Mutex<Sha256> = Mutex::new(Sha256::new());
        let done = std::sync::atomic::AtomicU64::new(0);
        let r = source::download_large(
            pkg,
            &mut || {
                *file.lock().unwrap() = Some(std::fs::File::create(&part).map_err(|e| format!("无法写入 {}：{e}", self.dir.display()))?);
                *hasher.lock().unwrap() = Sha256::new();
                done.store(0, Ordering::Relaxed);
                Ok(())
            },
            &mut |b| {
                if cancel.load(Ordering::Relaxed) {
                    return Err("已取消下载".into());
                }
                let n = done.fetch_add(b.len() as u64, Ordering::Relaxed) + b.len() as u64;
                if n > MAX_PACKAGE {
                    return Err("安装包超过大小上限".into());
                }
                file.lock().unwrap().as_mut().ok_or("写入失败")?.write_all(b).map_err(|e| format!("写入失败：{e}"))?;
                hasher.lock().unwrap().update(b);
                self.st.lock().unwrap().dl.done = n;
                self.emit(false);
                Ok(())
            },
        );
        let f = file.into_inner().unwrap();
        if let Err(e) = r {
            drop(f);
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        let mut f = f.ok_or("写入失败")?;
        f.flush().and_then(|_| f.sync_all()).map_err(|e| format!("写入失败：{e}"))?;
        drop(f);
        let got = hex(&hasher.into_inner().unwrap().finalize());
        let n = done.load(Ordering::Relaxed);
        if got != want {
            let _ = std::fs::remove_file(&part);
            return Err(format!("安装包 {} 的 SHA-256 与签名清单不一致，已删除，拒绝更新", pkg.name));
        }
        std::fs::rename(&part, &dest).map_err(|e| format!("保存失败：{e}"))?;
        let m = Manifest { name: pkg.name.clone(), version: ver.to_string(), sha256: want, size: n };
        if let Err(e) = write_atomic(&self.dir.join(MANIFEST), &serde_json::to_vec(&m).unwrap_or_default()) {
            let _ = std::fs::remove_file(&dest);
            return Err(format!("保存失败：{e}"));
        }
        self.prune(&pkg.name);
        Ok(n)
    }

    /// 安装已下载的新版本：启动替换程序（返回 action=quit，调用方立即退出），deb / rpm 返回命令
    pub fn install(&self, relaunch: bool) -> Result<Value, String> {
        let m = self.manifest().ok_or("还没有下载新版本")?;
        if source::compare(&m.version, &self.o.current) != Ord::Greater {
            return Err(format!("不接受降级或重复安装（当前 {}，安装包 {}）", self.o.current, m.version));
        }
        let p = self.plan(&m.version);
        if !p.reason.is_empty() {
            return Err(p.reason);
        }
        if p.asset != m.name {
            return Err(format!("安装包 {} 不适用于这台电脑（应为 {}）", m.name, p.asset));
        }
        let pkg = self.dir.join(&m.name);
        if !sha256_file(&pkg).is_ok_and(|(h, _)| h == m.sha256) {
            let _ = std::fs::remove_file(self.dir.join(MANIFEST));
            let _ = std::fs::remove_file(&pkg);
            self.st.lock().unwrap().dl = Download::default();
            return Err("安装包已损坏或被改动，已删除，请重新下载".into());
        }
        if p.action == "manual" {
            let cmd = manual_command(&p.install.kind, &pkg);
            return Ok(json!({
                "action": "manual",
                "version": m.version,
                "path": pkg.to_string_lossy(),
                "command": cmd,
                "message": format!("LemonTVs {} 的安装包已下载并校验。它是用包管理器安装的，请在终端里运行下面的命令完成更新，然后重新打开 LemonTVs。", m.version),
            }));
        }
        {
            let mut st = self.st.lock().unwrap();
            if st.applying {
                return Err("已经在安装了".into());
            }
            st.applying = true;
        }
        let fail = |e: String| {
            self.st.lock().unwrap().applying = false;
            Err(e)
        };
        let helper = match self.prepare_helper(&p.install.cli) {
            Ok(h) => h,
            Err(e) => return fail(e),
        };
        let mut args: Vec<String> = vec!["update-helper".into()];
        for (k, v) in [
            ("--data", self.o.data_dir.to_string_lossy().into_owned()),
            ("--kind", p.install.kind.clone()),
            ("--package", pkg.to_string_lossy().into_owned()),
            ("--sha256", m.sha256.clone()),
            ("--version", m.version.clone()),
            ("--from", self.o.current.clone()),
            ("--target", p.install.target.to_string_lossy().into_owned()),
            ("--wait-pid", std::process::id().to_string()),
        ] {
            args.push(k.into());
            args.push(v);
        }
        // 无头版不重新打开：系统服务由 systemd 拉起，前台运行的由用户再运行
        if relaunch && p.install.kind != KIND_HEADLESS {
            args.push("--relaunch".into());
            args.push(p.install.relaunch.to_string_lossy().into_owned());
        }
        let r = match &self.o.spawn {
            Some(f) => f(&helper, &args),
            None => helper::spawn_detached(&helper, &args),
        };
        if let Err(e) = r {
            if let Some(d) = helper.parent() {
                let _ = std::fs::remove_dir_all(d);
            }
            return fail(format!("启动替换程序失败：{e}"));
        }
        Ok(json!({"action": "quit", "version": m.version}))
    }

    /// 把命令行程序拷到 <数据目录>/update/helper-*/：Windows 上运行中的 exe 不能被覆盖，替换程序也不能在要替换的目录里运行
    fn prepare_helper(&self, cli: &Path) -> Result<PathBuf, String> {
        let d = self.dir.join(format!("{HELPER_PREFIX}{}", crate::util::random_hex(4)));
        std::fs::create_dir_all(&d).map_err(|e| format!("无法创建替换程序目录：{e}"))?;
        let dst = d.join(exe_name(&self.o.os, "lemon-tvs"));
        if let Err(e) = helper::copy_exec(cli, &dst) {
            let _ = std::fs::remove_dir_all(&d);
            return Err(format!("准备替换程序失败：{e}"));
        }
        Ok(dst)
    }
}

fn has_bin(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// deb / rpm 的安装命令：用这台电脑上有的包管理器装刚下载并校验过的包
pub fn manual_command(kind: &str, pkg: &Path) -> String {
    let q = shell_quote(&pkg.to_string_lossy());
    match kind {
        KIND_DEB if has_bin("apt") => format!("sudo apt install {q}"),
        KIND_DEB => format!("sudo dpkg -i {q}"),
        KIND_RPM if has_bin("dnf") => format!("sudo dnf install {q}"),
        KIND_RPM if has_bin("zypper") => format!("sudo zypper install {q}"),
        KIND_RPM if has_bin("yum") => format!("sudo yum install {q}"),
        KIND_RPM => format!("sudo rpm -U {q}"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests;
