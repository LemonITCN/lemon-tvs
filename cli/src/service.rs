//! 无头版装成 systemd 系统服务（docs/web.md）：程序拷到 /opt/lemon-tvs/，以执行 sudo 的用户身份运行 `lemon-tvs serve`。

use std::path::{Path, PathBuf};
use std::process::Command;

pub const NAME: &str = "lemon-tvs";
const INSTALL_DIR: &str = "/opt/lemon-tvs";
const UNIT: &str = "/etc/systemd/system/lemon-tvs.service";
const LINK: &str = "/usr/local/bin/lemon-tvs";

pub fn supported() -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("系统服务只支持 Linux（systemd）".into());
    }
    if !Path::new("/run/systemd/system").is_dir() {
        return Err("这台电脑没有运行 systemd，不能装成系统服务；可以用 lemon-tvs serve 前台运行，或交给 supervisor、tmux 等常驻".into());
    }
    Ok(())
}

pub fn is_root() -> bool {
    #[cfg(unix)]
    {
        // SAFETY: geteuid 没有前置条件
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

pub fn installed() -> bool {
    Path::new(UNIT).is_file()
}

pub fn active() -> bool {
    Command::new("systemctl").args(["is-active", "--quiet", NAME]).status().is_ok_and(|s| s.success())
}

pub fn installed_exe() -> PathBuf {
    Path::new(INSTALL_DIR).join("lemon-tvs")
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("运行 {:?} 失败：{e}", cmd.get_program()))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{:?} 失败：{}", cmd.get_program(), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

fn user_exists(u: &str) -> bool {
    Command::new("id").arg("-u").arg(u).output().is_ok_and(|o| o.status.success())
}

/// 装成开机自启的系统服务（需要 root）。返回运行服务的用户名
pub fn install() -> Result<String, String> {
    supported()?;
    if !is_root() {
        return Err("装系统服务需要 root：sudo lemon-tvs install-service".into());
    }
    let user = std::env::var("SUDO_USER").ok().filter(|u| !u.is_empty() && u != "root").unwrap_or_else(|| "root".into());
    if !user_exists(&user) {
        return Err(format!("找不到用户 {user}"));
    }
    let exe = std::env::current_exe().map_err(|e| format!("找不到程序位置：{e}"))?;
    let target = installed_exe();
    std::fs::create_dir_all(INSTALL_DIR).map_err(|e| format!("创建 {INSTALL_DIR} 失败：{e}"))?;
    let same = std::fs::canonicalize(&exe).ok() == std::fs::canonicalize(&target).ok();
    if !same {
        let tmp = Path::new(INSTALL_DIR).join(".lemon-tvs.new");
        std::fs::copy(&exe, &tmp).map_err(|e| format!("拷贝程序到 {INSTALL_DIR} 失败：{e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::rename(&tmp, &target).map_err(|e| format!("放入程序失败：{e}"))?;
    }
    // 安装目录归运行服务的用户，在线更新（替换程序）才写得进去
    run(Command::new("chown").arg("-R").arg(format!("{user}:")).arg(INSTALL_DIR))?;
    let link = Path::new(LINK);
    if link.symlink_metadata().is_ok() {
        let _ = std::fs::remove_file(link);
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, link).map_err(|e| format!("创建 {LINK} 失败：{e}"))?;

    let unit = format!(
        "[Unit]\n\
Description=LemonTVs (柠檬影视库) Web\n\
After=network-online.target\n\
Wants=network-online.target\n\
\n\
[Service]\n\
Type=simple\n\
User={user}\n\
ExecStart={exe} serve\n\
Restart=always\n\
RestartSec=3\n\
# 在线更新时替换程序要活过主进程退出\n\
KillMode=process\n\
NoNewPrivileges=true\n\
\n\
[Install]\n\
WantedBy=multi-user.target\n",
        exe = target.display()
    );
    std::fs::write(UNIT, unit).map_err(|e| format!("写入 {UNIT} 失败：{e}"))?;
    run(Command::new("systemctl").arg("daemon-reload"))?;
    run(Command::new("systemctl").args(["enable", NAME]))?;
    run(Command::new("systemctl").args(["restart", NAME]))?;
    Ok(user)
}

pub fn uninstall() -> Result<(), String> {
    supported()?;
    if !is_root() {
        return Err("卸载系统服务需要 root：sudo lemon-tvs uninstall-service".into());
    }
    if installed() {
        let _ = Command::new("systemctl").args(["disable", "--now", NAME]).output();
        std::fs::remove_file(UNIT).map_err(|e| format!("删除 {UNIT} 失败：{e}"))?;
        let _ = Command::new("systemctl").arg("daemon-reload").output();
    }
    let link = Path::new(LINK);
    if std::fs::read_link(link).is_ok_and(|t| t == installed_exe()) {
        let _ = std::fs::remove_file(link);
    }
    if Path::new(INSTALL_DIR).is_dir() {
        std::fs::remove_dir_all(INSTALL_DIR).map_err(|e| format!("删除 {INSTALL_DIR} 失败：{e}"))?;
    }
    Ok(())
}
