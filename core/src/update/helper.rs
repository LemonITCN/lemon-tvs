//! 替换程序 `lemon-tvs update-helper …`：由 update.install 拷到 `<数据目录>/update/helper-*/` 独立启动，
//! 等界面退出 → 再核对一次安装包 → 按安装方式安装 → 写下结果 → 重新打开 LemonTVs。
//!
//! - app_bundle（macOS）：hdiutil 挂载 DMG（不出现在访达）→ ditto 拷出 LemonTVs.app 到同一目录下的临时目录 →
//!   codesign 校验签名完整、且满足当前 .app 的签名要求（同一张证书）→ 新的 lemon-tvs 能运行且版本对 →
//!   与当前 .app 原子交换（renamex_np RENAME_SWAP）→ 卸载 DMG → open 重新打开。
//! - installer（Windows）：静默运行安装程序，再打开 LemonTVs.exe。
//! - portable（Windows zip）：解压到程序目录旁边的临时目录 → 检查 → 整个目录换掉。
//! - tarball（Linux）：解压到安装目录里的临时目录 → 检查 → 替换 LemonTVs 与 lemon-tvs。
//! - headless（Linux 无头版）：同上，只替换 lemon-tvs；不重新打开（系统服务由 systemd 拉起）。
//!
//! 任何一步失败都保留原程序（检查都在临时目录里做，换的时候失败就改回去），原因写进 `<数据目录>/logs/update.log` 与
//! `<数据目录>/update/last.json`，并照样重新打开（旧的）LemonTVs。

use super::{sha256_file, source, write_atomic, UpdateResult, DIR_NAME, HELPER_PREFIX, KIND_APP, KIND_INSTALLER, KIND_HEADLESS, KIND_PORTABLE, KIND_TARBALL, LOCK, MANIFEST, RESULT, STAGE_PREFIX};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(600);

#[derive(Debug, Default, Clone)]
pub struct Helper {
    pub data: PathBuf,
    pub kind: String,
    pub package: PathBuf,
    pub sha256: String,
    pub version: String,
    pub from: String,
    pub target: PathBuf,
    pub relaunch: Option<PathBuf>,
    pub pids: Vec<u32>,
}

pub fn parse_args(args: &[String]) -> Result<Helper, String> {
    let usage = "用法：lemon-tvs update-helper --data <目录> --kind <安装方式> --package <安装包> --sha256 <哈希> --version <版本> --from <当前版本> --target <位置> [--wait-pid <进程号>]… [--relaunch <程序>]（由 update.install 启动）";
    let mut h = Helper::default();
    let mut it = args.iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or(usage)?.clone();
        match k.as_str() {
            "--data" => h.data = v.into(),
            "--kind" => h.kind = v,
            "--package" => h.package = v.into(),
            "--sha256" => h.sha256 = v,
            "--version" => h.version = v,
            "--from" => h.from = v,
            "--target" => h.target = v.into(),
            "--relaunch" => h.relaunch = Some(v.into()),
            "--wait-pid" => h.pids.push(v.parse().map_err(|_| format!("进程号不正确：{v}"))?),
            _ => return Err(usage.into()),
        }
    }
    if h.kind.is_empty() || h.sha256.is_empty() || h.version.is_empty() || h.from.is_empty() {
        return Err(usage.into());
    }
    for p in [&h.data, &h.package, &h.target] {
        if !p.is_absolute() {
            return Err(format!("路径必须是绝对路径：{}", p.display()));
        }
    }
    Ok(h)
}

/// `lemon-tvs update-helper` 子命令入口
pub fn run(args: &[String]) -> Result<(), String> {
    let h = parse_args(args)?;
    h.run(true)
}

impl Helper {
    fn log(&self, msg: &str) {
        let dir = self.data.join("logs");
        let _ = std::fs::create_dir_all(&dir);
        let line = format!("{} {msg}\n", crate::util::now_iso());
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("update.log")) {
            let _ = f.write_all(line.as_bytes());
        }
        eprint!("{line}");
    }

    fn record(&self, r: &Result<(), String>) {
        let res = UpdateResult {
            ok: r.is_ok(),
            from: self.from.clone(),
            to: self.version.clone(),
            at: crate::util::now_iso(),
            message: r.as_ref().err().cloned().unwrap_or_default(),
        };
        if let Err(e) = write_atomic(&self.data.join(DIR_NAME).join(RESULT), &serde_json::to_vec(&res).unwrap_or_default()) {
            self.log(&format!("写结果失败：{e}"));
        }
    }

    /// 同一时间只运行一个替换程序（锁文件超过 30 分钟视为残留）
    fn lock(&self) -> Option<PathBuf> {
        let p = self.data.join(DIR_NAME).join(LOCK);
        let _ = std::fs::create_dir_all(p.parent()?);
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    return Some(p);
                }
                Err(_) => {
                    let stale = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(1800));
                    if !stale {
                        return None;
                    }
                    let _ = std::fs::remove_file(&p);
                }
            }
        }
        None
    }

    pub fn run(&self, relaunch: bool) -> Result<(), String> {
        let Some(lock) = self.lock() else {
            self.log("另一个替换程序正在运行，这一个退出");
            return Err("另一个替换程序正在运行".into());
        };
        self.log(&format!("替换程序启动：{} → {}，安装方式 {}，位置 {}", self.from, self.version, self.kind, self.target.display()));
        let end = Instant::now() + WAIT;
        for &pid in &self.pids {
            if pid != std::process::id() && !wait_exit(pid, end) {
                let r = Err(format!("等 LemonTVs 退出超时（进程 {pid} 还在运行），没有安装"));
                self.log(r.as_ref().unwrap_err());
                self.record(&r);
                let _ = std::fs::remove_file(&lock);
                return r;
            }
        }
        let r = self.install();
        match &r {
            Ok(()) => {
                self.log(&format!("已安装 {}", self.version));
                let _ = std::fs::remove_file(&self.package);
                let _ = std::fs::remove_file(self.data.join(DIR_NAME).join(MANIFEST));
            }
            Err(e) => self.log(&format!("没有安装，保留原来的程序：{e}")),
        }
        self.record(&r);
        let _ = std::fs::remove_file(&lock);
        if let (true, Some(p)) = (relaunch, &self.relaunch) {
            match relaunch_app(&self.kind, p) {
                Ok(()) => self.log(&format!("已重新打开 {}", p.display())),
                Err(e) => self.log(&format!("重新打开 {} 失败：{e}", p.display())),
            }
        }
        self.remove_self();
        r
    }

    /// 删掉拷出来的替换程序（Windows 上运行中的程序删不掉，留给下次启动时清理）
    fn remove_self(&self) {
        if cfg!(windows) {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let Some(dir) = exe.parent().map(|d| std::fs::canonicalize(d).unwrap_or(d.to_path_buf())) else { return };
        let up = std::fs::canonicalize(self.data.join(DIR_NAME)).unwrap_or(self.data.join(DIR_NAME));
        if dir.parent() == Some(up.as_path()) && dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with(HELPER_PREFIX)) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    pub fn install(&self) -> Result<(), String> {
        if source::compare(&self.version, &self.from) != std::cmp::Ordering::Greater {
            return Err(format!("不接受降级或重复安装（当前 {}，安装包 {}）", self.from, self.version));
        }
        let (got, _) = sha256_file(&self.package).map_err(|e| format!("读取安装包失败：{e}"))?;
        if !got.eq_ignore_ascii_case(&self.sha256) {
            return Err("安装包的 SHA-256 与校验过的不一致（文件被改动过），拒绝安装".into());
        }
        match self.kind.as_str() {
            KIND_APP => self.install_app(),
            KIND_INSTALLER => self.run_installer(),
            KIND_PORTABLE => self.replace_dir(),
            KIND_TARBALL => self.replace_tarball(&["LemonTVs", "lemon-tvs"]),
            KIND_HEADLESS => self.replace_tarball(&["lemon-tvs"]),
            k => Err(format!("替换程序不支持安装方式 {k}")),
        }
    }

    fn stage_in(&self, parent: &Path) -> Result<PathBuf, String> {
        let d = parent.join(format!("{STAGE_PREFIX}{}", crate::util::random_hex(4)));
        std::fs::create_dir_all(&d).map_err(|e| format!("没有权限写入 {}：{e}", parent.display()))?;
        Ok(d)
    }

    /// Windows 免安装版：解压到程序目录旁边的临时目录（同一个卷，换目录是改名），检查后整目录换掉
    fn replace_dir(&self) -> Result<(), String> {
        let parent = self.target.parent().ok_or("程序目录不正确")?;
        let stage = self.stage_in(parent)?;
        let r = (|| {
            let unpacked = stage.join("new");
            extract(&self.package, &unpacked)?;
            let root = single_root(&unpacked);
            for n in ["LemonTVs.exe", "lemon-tvs.exe", "lemon_tvs_core.dll"] {
                if !root.join(n).is_file() {
                    return Err(format!("安装包里没有 {n}"));
                }
            }
            check_cli_version(&root.join("lemon-tvs.exe"), &self.version)?;
            let old = stage.join("old");
            std::fs::rename(&self.target, &old).map_err(|e| format!("移开旧程序失败（旧程序没有改动，可能还有文件被占用）：{e}"))?;
            if let Err(e) = std::fs::rename(&root, &self.target) {
                return match std::fs::rename(&old, &self.target) {
                    Ok(()) => Err(format!("放入新程序失败（已改回旧程序）：{e}")),
                    Err(e2) => Err(format!("放入新程序失败：{e}；改回旧程序也失败：{e2}，旧程序在 {}", old.display())),
                };
            }
            Ok(())
        })();
        let stranded = r.as_ref().err().is_some_and(|e| e.contains("改回旧程序也失败"));
        if !stranded {
            if let Err(e) = std::fs::remove_dir_all(&stage) {
                self.log(&format!("清理临时目录 {} 失败：{e}", stage.display()));
            }
        }
        r
    }

    /// Linux tar.gz：解压到安装目录里的临时目录，检查后替换 names（图形版 LemonTVs 与 lemon-tvs，无头版只有 lemon-tvs；换到一半失败就改回去）
    fn replace_tarball(&self, names: &[&str]) -> Result<(), String> {
        let stage = self.stage_in(&self.target)?;
        let r = (|| {
            let unpacked = stage.join("new");
            extract(&self.package, &unpacked)?;
            let root = single_root(&unpacked);
            for &n in names {
                if !root.join(n).is_file() {
                    return Err(format!("安装包里没有 {n}"));
                }
            }
            check_cli_version(&root.join("lemon-tvs"), &self.version)?;
            let mut done: Vec<&str> = vec![];
            for &n in names {
                let cur = self.target.join(n);
                let old = stage.join(format!("{n}.old"));
                let step = std::fs::rename(&cur, &old).and_then(|_| {
                    std::fs::rename(root.join(n), &cur).inspect_err(|_| {
                        let _ = std::fs::rename(&old, &cur);
                    })
                });
                if let Err(e) = step {
                    for d in done.iter().rev() {
                        let _ = std::fs::remove_file(self.target.join(d));
                        let _ = std::fs::rename(stage.join(format!("{d}.old")), self.target.join(d));
                    }
                    return Err(format!("替换 {n} 失败（已改回旧程序）：{e}"));
                }
                done.push(n);
            }
            Ok(())
        })();
        if let Err(e) = std::fs::remove_dir_all(&stage) {
            self.log(&format!("清理临时目录 {} 失败：{e}", stage.display()));
        }
        r
    }

    #[cfg(target_os = "macos")]
    fn install_app(&self) -> Result<(), String> {
        let req = designated_requirement(&self.target)?;
        let mnt = std::env::temp_dir().join(format!("lemon-tvs-update-mnt-{}", crate::util::random_hex(4)));
        std::fs::create_dir_all(&mnt).map_err(|e| e.to_string())?;
        let out = Command::new("/usr/bin/hdiutil")
            .args(["attach", "-nobrowse", "-noautoopen", "-noverify", "-readonly", "-quiet", "-mountpoint"])
            .arg(&mnt)
            .arg(&self.package)
            .output()
            .map_err(|e| format!("挂载 DMG 失败：{e}"))?;
        if !out.status.success() {
            let _ = std::fs::remove_dir(&mnt);
            return Err(format!("挂载 DMG 失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let parent = self.target.parent().ok_or("程序位置不正确")?;
        let stage = self.stage_in(parent);
        let r = stage.clone().and_then(|stage| {
            let src = mnt.join("LemonTVs.app");
            if !src.is_dir() {
                return Err("DMG 里没有 LemonTVs.app".into());
            }
            let new_app = stage.join(self.target.file_name().ok_or("程序位置不正确")?);
            let o = Command::new("/usr/bin/ditto").arg(&src).arg(&new_app).output().map_err(|e| e.to_string())?;
            if !o.status.success() {
                return Err(format!("拷出 LemonTVs.app 失败：{}", String::from_utf8_lossy(&o.stderr).trim()));
            }
            // 先验签名（完整，且满足当前 .app 的签名要求 = 同一张证书），再运行里面的任何程序
            let o = Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict", "-R"])
                .arg(format!("={req}"))
                .arg(&new_app)
                .output()
                .map_err(|e| e.to_string())?;
            if !o.status.success() {
                return Err(format!("新版本的代码签名不完整，或与当前程序不是同一个签名证书，拒绝安装：{}", String::from_utf8_lossy(&o.stderr).trim()));
            }
            check_cli_version(&new_app.join("Contents/Helpers/lemon-tvs"), &self.version)?;
            swap(&new_app, &self.target)
        });
        let detached = Command::new("/usr/bin/hdiutil").arg("detach").arg(&mnt).arg("-quiet").status().is_ok_and(|s| s.success())
            || Command::new("/usr/bin/hdiutil").arg("detach").arg(&mnt).args(["-force", "-quiet"]).status().is_ok_and(|s| s.success());
        if !detached {
            self.log("卸载 DMG 失败");
        }
        let _ = std::fs::remove_dir(&mnt);
        if let Ok(stage) = stage {
            if !r.as_ref().err().is_some_and(|e| e.contains("改回旧程序也失败")) {
                let _ = std::fs::remove_dir_all(&stage);
            }
        }
        r
    }

    #[cfg(not(target_os = "macos"))]
    fn install_app(&self) -> Result<(), String> {
        Err("只有 macOS 能安装 .app".into())
    }

    #[cfg(windows)]
    fn run_installer(&self) -> Result<(), String> {
        let log = self.data.join("logs").join("update-setup.log");
        let mut args: Vec<String> = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/SP-"].iter().map(|s| s.to_string()).collect();
        if per_user_install(&self.target) {
            args.push("/CURRENTUSER".into());
        }
        args.push(format!("/LOG={}", log.display()));
        let status = match hidden(Command::new(&self.package)).args(&args).status() {
            Ok(s) => s.code(),
            // 740：需要管理员权限，改用 UAC 提权运行
            Err(e) if e.raw_os_error() == Some(740) => {
                let ps_args = args.iter().map(|a| format!("'{}'", a.replace('\'', "''"))).collect::<Vec<_>>().join(",");
                let script = format!(
                    "$p = Start-Process -FilePath '{}' -ArgumentList {} -Verb RunAs -Wait -PassThru; exit $p.ExitCode",
                    self.package.display().to_string().replace('\'', "''"),
                    ps_args
                );
                hidden(Command::new("powershell.exe")).args(["-NoProfile", "-NonInteractive", "-Command", &script]).status().map_err(|e| format!("运行安装程序失败：{e}"))?.code()
            }
            Err(e) => return Err(format!("运行安装程序失败：{e}")),
        };
        match status {
            Some(0) => Ok(()),
            c => Err(format!("安装程序没有成功（退出码 {}，日志 {}）", c.map(|c| c.to_string()).unwrap_or("?".into()), log.display())),
        }
    }

    #[cfg(not(windows))]
    fn run_installer(&self) -> Result<(), String> {
        Err("安装程序只能在 Windows 上运行".into())
    }
}

/// 按当前用户安装的（装在 %LOCALAPPDATA% 下）要加 /CURRENTUSER，否则静默安装会改装到所有用户
#[cfg(windows)]
fn per_user_install(target: &Path) -> bool {
    let Some(la) = std::env::var_os("LOCALAPPDATA") else { return false };
    let t = target.to_string_lossy().to_lowercase().replace("\\\\?\\", "");
    t.starts_with(&PathBuf::from(la).to_string_lossy().to_lowercase().to_string())
}

#[cfg(windows)]
fn hidden(mut c: Command) -> Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

#[cfg(not(windows))]
fn hidden(c: Command) -> Command {
    c
}

/// 解压安装包（.zip / .tar.gz）到 dest：用系统自带的 tar（Windows 10 起自带 bsdtar，能解 zip；它默认拒绝绝对路径与 ..）
pub fn extract(pkg: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let tar = if cfg!(windows) {
        std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("tar.exe")).unwrap_or_else(|| "tar.exe".into())
    } else {
        PathBuf::from("tar")
    };
    let name = pkg.to_string_lossy().to_lowercase();
    let mut c = hidden(Command::new(tar));
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        c.arg("-xzf");
    } else {
        c.arg("-xf");
    }
    let out = c.arg(pkg).arg("-C").arg(dest).output().map_err(|e| format!("解压安装包失败：{e}"))?;
    if !out.status.success() {
        return Err(format!("解压安装包失败：{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    // 只接受普通文件与目录
    fn walk(d: &Path) -> Result<(), String> {
        for e in std::fs::read_dir(d).map_err(|e| e.to_string())?.flatten() {
            let t = e.file_type().map_err(|e| e.to_string())?;
            if t.is_symlink() {
                return Err(format!("安装包里有不支持的链接文件：{}", e.file_name().to_string_lossy()));
            }
            if t.is_dir() {
                walk(&e.path())?;
            }
        }
        Ok(())
    }
    walk(dest)
}

/// 解出来只有一个目录时用它（安装包里带一层同名目录）
pub fn single_root(dir: &Path) -> PathBuf {
    let entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        return entries[0].path();
    }
    dir.to_path_buf()
}

/// 运行新版本的 lemon-tvs version：确认它能在这台电脑上运行，且版本号对得上（输出「LemonTVs <版本>」）
pub fn check_cli_version(cli: &Path, want: &str) -> Result<(), String> {
    let out = hidden(Command::new(cli)).arg("version").output().map_err(|e| format!("新版本的程序无法在这台电脑上运行：{e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next().unwrap_or("").trim();
    if !out.status.success() || line != format!("LemonTVs {}", want.trim_start_matches('v')) {
        return Err(format!("新版本的程序报告的版本与 {want} 不符：{line}"));
    }
    Ok(())
}

pub fn copy_exec(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::copy(src, dst)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// 把 new（与 target 在同一个目录下的临时目录里）换到 target：macOS 能原子交换就直接交换；
/// 否则先把 target 改名移开、再把新的改名过去，第二步失败时改回去
pub fn swap(new: &Path, target: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        extern "C" {
            fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: std::ffi::c_uint) -> std::ffi::c_int;
        }
        const RENAME_SWAP: std::ffi::c_uint = 0x2;
        if let (Ok(a), Ok(b)) = (CString::new(new.as_os_str().as_bytes()), CString::new(target.as_os_str().as_bytes())) {
            // SAFETY: 两个以 NUL 结尾的路径
            if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_SWAP) } == 0 {
                return Ok(());
            }
        }
    }
    let old = PathBuf::from(format!("{}.old", new.display()));
    std::fs::rename(target, &old).map_err(|e| format!("移开旧程序失败（旧程序没有改动）：{e}"))?;
    if let Err(e) = std::fs::rename(new, target) {
        return match std::fs::rename(&old, target) {
            Ok(()) => Err(format!("放入新程序失败（已改回旧程序）：{e}")),
            Err(e2) => Err(format!("放入新程序失败：{e}；改回旧程序也失败：{e2}，旧程序在 {}", old.display())),
        };
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn designated_requirement(app: &Path) -> Result<String, String> {
    let out = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(app).output().map_err(|e| e.to_string())?;
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if !out.status.success() {
        return Err("读取当前程序的代码签名失败（没有签名的程序不能在线更新）".into());
    }
    parse_designated_requirement(&text).ok_or_else(|| "当前程序没有代码签名要求，不能在线更新".into())
}

/// 从 codesign -d -r- 的输出里取 designated 要求（隐式生成的那一行前面带「# 」）
pub fn parse_designated_requirement(out: &str) -> Option<String> {
    out.lines().find_map(|l| {
        let l = l.trim();
        let l = l.strip_prefix("# ").unwrap_or(l);
        l.strip_prefix("designated => ").map(|r| r.trim().to_string())
    })
}

#[cfg(target_os = "macos")]
fn relaunch_app(kind: &str, p: &Path) -> Result<(), String> {
    if kind == KIND_APP {
        let s = Command::new("/usr/bin/open").arg(p).status().map_err(|e| e.to_string())?;
        return if s.success() { Ok(()) } else { Err("open 失败".into()) };
    }
    spawn_detached(p, &[])
}

#[cfg(not(target_os = "macos"))]
fn relaunch_app(_kind: &str, p: &Path) -> Result<(), String> {
    spawn_detached(p, &[])
}

/// 启动一个不随本进程退出的子进程
pub fn spawn_detached(exe: &Path, args: &[String]) -> Result<(), String> {
    use std::process::Stdio;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        const BREAKAWAY: u32 = 0x0100_0000; // CREATE_BREAKAWAY_FROM_JOB
        let start = |flags: u32| Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn().map(|_| ());
        start(DETACHED | BREAKAWAY).or_else(|_| start(DETACHED)).map_err(|e| e.to_string())
    }
}

/// 等进程退出，到 end 还在运行返回 false
#[cfg(unix)]
pub fn wait_exit(pid: u32, end: Instant) -> bool {
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    loop {
        // SAFETY: 信号 0 只检查进程是否存在
        let r = unsafe { kill(pid as i32, 0) };
        if r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(3) {
            return true; // ESRCH
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
pub fn wait_exit(pid: u32, end: Instant) -> bool {
    type Handle = *mut std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn CloseHandle(h: Handle) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    // SAFETY: 标准 Win32 调用，句柄用完关闭
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return true; // 进程已经不在了
        }
        let ms = end.saturating_duration_since(Instant::now()).as_millis().min(u32::MAX as u128 - 1) as u32;
        let r = WaitForSingleObject(h, ms);
        CloseHandle(h);
        r == 0
    }
}
