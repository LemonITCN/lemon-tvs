//! 交互菜单（终端里不带参数运行 lemon-tvs 时进入）与 `lemon-tvs web …` 命令（docs/web.md）。

use crate::{service, web};
use lemon_tvs_core::Core;
use serde_json::json;
use std::io::{BufRead, Write};
use std::path::Path;

fn read_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    match std::io::stdin().lock().read_line(&mut s) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(s.trim_end_matches(['\r', '\n']).to_string()),
    }
}

/// 不回显地读一行（终端里输入密码）
fn read_secret(prompt: &str) -> Option<String> {
    #[cfg(unix)]
    let echo_off = std::process::Command::new("stty").arg("-echo").stdin(std::process::Stdio::inherit()).status().is_ok_and(|s| s.success());
    let r = read_line(prompt);
    #[cfg(unix)]
    if echo_off {
        let _ = std::process::Command::new("stty").arg("echo").stdin(std::process::Stdio::inherit()).status();
        println!();
    }
    r
}

fn confirm(prompt: &str) -> bool {
    matches!(read_line(&format!("{prompt}（y/N）")).as_deref().map(str::trim), Some("y" | "Y" | "yes"))
}

/// 在终端里设访问密码（输两遍）
pub fn prompt_password(dir: &Path) -> Result<(), String> {
    loop {
        let Some(a) = read_secret("设置访问密码（至少 6 位）：") else { return Err("已取消".into()) };
        if let Err(e) = web::check_password(&a) {
            println!("{e}");
            continue;
        }
        let Some(b) = read_secret("再输一遍：") else { return Err("已取消".into()) };
        if a != b {
            println!("两次输入不一样，重新设置");
            continue;
        }
        return web::set_password(dir, &a);
    }
}

fn stdin_password(dir: &Path) -> Result<(), String> {
    let mut s = String::new();
    std::io::stdin().lock().read_line(&mut s).map_err(|e| e.to_string())?;
    web::set_password(dir, s.trim_end_matches(['\r', '\n']))
}

fn print_web_status(dir: &Path) {
    let c = web::load(dir);
    if !c.enabled {
        println!("Web 端：未开启");
        return;
    }
    if !c.has_password() {
        println!("Web 端：已开启，但还没有设访问密码（lemon-tvs web password）");
        return;
    }
    println!("Web 端：已开启，端口 {}", c.port);
    for u in web::urls(c.port) {
        println!("  {u}");
    }
    if !(service::installed() && service::active()) {
        println!("  （lemon-tvs serve 运行时才能访问：装成系统服务，或前台运行 lemon-tvs serve）");
    }
}

/// `lemon-tvs web [on|off|password|port] …`
pub fn web_cmd(core: &'static Core, args: &[String]) -> Result<(), String> {
    let dir = core.data_dir.as_path();
    let sub = args.first().map(String::as_str).unwrap_or("");
    let flag = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let pw_stdin = args.iter().any(|a| a == "--password-stdin");
    let interactive = std::io::IsTerminal::is_terminal(&std::io::stdin());
    match sub {
        "" | "status" => {
            print_web_status(dir);
            Ok(())
        }
        "on" => {
            if let Some(p) = flag("--port") {
                let p: u16 = p.parse().map_err(|_| format!("端口不对：{p}"))?;
                web::check_port(p)?;
                let mut c = web::load(dir);
                c.port = p;
                web::save(dir, &c)?;
            }
            if pw_stdin {
                stdin_password(dir)?;
            } else if !web::load(dir).has_password() {
                if !interactive {
                    return Err("还没有设访问密码：在终端里运行，或加 --password-stdin 从标准输入读密码".into());
                }
                prompt_password(dir)?;
            }
            let mut c = web::load(dir);
            c.enabled = true;
            web::save(dir, &c)?;
            print_web_status(dir);
            Ok(())
        }
        "off" => {
            let mut c = web::load(dir);
            c.enabled = false;
            web::save(dir, &c)?;
            println!("Web 端已关闭");
            Ok(())
        }
        "password" => {
            if pw_stdin {
                stdin_password(dir)?;
            } else if interactive {
                prompt_password(dir)?;
            } else {
                return Err("在终端里运行，或加 --password-stdin 从标准输入读密码".into());
            }
            println!("访问密码已修改，已登录的浏览器需要重新登录");
            Ok(())
        }
        "port" => {
            let p = args.get(1).ok_or("用法：lemon-tvs web port <端口>")?;
            let p: u16 = p.parse().map_err(|_| format!("端口不对：{p}"))?;
            web::check_port(p)?;
            let mut c = web::load(dir);
            c.port = p;
            web::save(dir, &c)?;
            println!("Web 端端口改为 {p}");
            Ok(())
        }
        other => Err(format!("未知子命令：{other}（可用 on / off / password / port）")),
    }
}

fn install_service() {
    let r = if service::is_root() {
        service::install().map(|u| format!("已装成系统服务（以用户 {u} 运行），开机自动启动"))
    } else {
        // 用 sudo 重新运行自己（终端里输入密码）
        match std::env::current_exe() {
            Ok(exe) => match std::process::Command::new("sudo").arg(exe).arg("install-service").status() {
                Ok(s) if s.success() => Ok(String::new()),
                Ok(_) => Err("没有装成（见上面的提示）".to_string()),
                Err(e) => Err(format!("运行 sudo 失败：{e}")),
            },
            Err(e) => Err(e.to_string()),
        }
    };
    match r {
        Ok(m) if !m.is_empty() => println!("{m}"),
        Ok(_) => {}
        Err(e) => println!("{e}"),
    }
}

fn uninstall_service() {
    if !confirm("卸载系统服务？（停止服务、删除 /opt/lemon-tvs；数据目录保留）") {
        return;
    }
    let r = if service::is_root() {
        service::uninstall()
    } else {
        match std::env::current_exe() {
            Ok(exe) => match std::process::Command::new("sudo").arg(exe).arg("uninstall-service").status() {
                Ok(s) if s.success() => Ok(()),
                Ok(_) => Err("没有卸载（见上面的提示）".to_string()),
                Err(e) => Err(format!("运行 sudo 失败：{e}")),
            },
            Err(e) => Err(e.to_string()),
        }
    };
    match r {
        Ok(()) => println!("已卸载系统服务"),
        Err(e) => println!("{e}"),
    }
}

/// 检查更新；装了新版本的替换程序时返回 true（菜单随即退出，替换程序等菜单退出后安装）
fn check_update(core: &'static Core) -> bool {
    println!("正在检查更新…");
    let v = match core.call("update.check", &json!({})) {
        Ok(v) => v,
        Err(e) => {
            println!("{e}");
            return false;
        }
    };
    if let Some(e) = v["error"].as_str() {
        println!("检查失败：{e}");
        return false;
    }
    if v["available"].as_bool() != Some(true) {
        println!("已是最新版本 {}", v["current"].as_str().unwrap_or(""));
        return false;
    }
    println!("发现新版本 {}（当前 {}）", v["latest"].as_str().unwrap_or(""), v["current"].as_str().unwrap_or(""));
    let notes = v["notes"].as_str().unwrap_or("").trim();
    if !notes.is_empty() {
        println!("\n{notes}\n");
    }
    if v["can_install"].as_bool() != Some(true) {
        println!("不能在线更新：{}", v["reason"].as_str().unwrap_or(""));
        println!("下载页：{}", v["release_url"].as_str().unwrap_or(""));
        return false;
    }
    if !confirm("下载并安装？") {
        return false;
    }
    if let Err(e) = core.call("update.download", &json!({})) {
        println!("{e}");
        return false;
    }
    loop {
        let v = core.call("update.status", &json!({})).unwrap_or_default();
        let d = &v["download"];
        match d["state"].as_str().unwrap_or("") {
            "downloading" => {
                let (done, total) = (d["done"].as_u64().unwrap_or(0), d["total"].as_u64().unwrap_or(0));
                print!("\r下载中 {:.1} / {:.1} MB", done as f64 / 1e6, total as f64 / 1e6);
                let _ = std::io::stdout().flush();
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            "ready" => {
                println!("\r已下载并校验                         ");
                break;
            }
            _ => {
                println!("\n下载失败：{}", d["error"].as_str().unwrap_or("未知原因"));
                return false;
            }
        }
    }
    match core.call("update.install", &json!({"relaunch": false})) {
        Ok(v) if v["action"] == "manual" => {
            println!("{}\n\n  {}", v["message"].as_str().unwrap_or(""), v["command"].as_str().unwrap_or(""));
            false
        }
        Ok(v) => {
            println!("退出菜单后安装 {}，日志见数据目录下 logs/update.log", v["version"].as_str().unwrap_or(""));
            if service::installed() {
                println!("系统服务会在安装完成后自动用新版本重新启动");
            }
            true
        }
        Err(e) => {
            println!("{e}");
            false
        }
    }
}

pub fn run(core: &'static Core) {
    let dir = core.data_dir.clone();
    let linux_service = service::supported().is_ok();
    loop {
        println!();
        println!("柠檬影视库 {}", lemon_tvs_core::VERSION);
        println!("数据目录：{}", dir.display());
        let (installed, active) = (linux_service && service::installed(), linux_service && service::active());
        if linux_service {
            println!(
                "系统服务：{}",
                match (installed, active) {
                    (false, _) => "未安装",
                    (true, true) => "已安装，运行中",
                    (true, false) => "已安装，没有运行",
                }
            );
        }
        print_web_status(&dir);
        if service::is_root() && std::env::var("SUDO_USER").is_ok_and(|u| !u.is_empty() && u != "root") {
            println!("提示：用 sudo 运行时改的是 root 账号的设置；系统服务以你的账号运行，请不带 sudo 运行 lemon-tvs");
        }
        println!();

        let c = web::load(&dir);
        let mut items: Vec<(&str, String)> = vec![];
        if c.enabled {
            items.push(("web-off", "关闭 Web 端".into()));
        } else {
            items.push(("web-on", "开启 Web 端".into()));
        }
        items.push(("web-port", format!("修改 Web 端端口（当前 {}）", c.port)));
        if c.has_password() {
            items.push(("web-password", "修改访问密码".into()));
        }
        if !active {
            items.push(("serve", "前台运行（Ctrl+C 停止）".into()));
        }
        if linux_service {
            if installed {
                items.push(("uninstall", "卸载系统服务".into()));
            } else {
                items.push(("install", "装成开机自启的系统服务（需要 sudo）".into()));
            }
        }
        items.push(("update", "检查更新".into()));
        for (i, (_, t)) in items.iter().enumerate() {
            println!("  {}. {t}", i + 1);
        }
        println!("  0. 退出");
        let Some(line) = read_line("选择：") else { return };
        let Ok(n) = line.trim().parse::<usize>() else { continue };
        if n == 0 {
            return;
        }
        let Some((k, _)) = items.get(n - 1) else { continue };
        println!();
        match *k {
            "web-on" => {
                if !c.has_password() {
                    if let Err(e) = prompt_password(&dir) {
                        println!("{e}");
                        continue;
                    }
                }
                let mut c = web::load(&dir);
                c.enabled = true;
                match web::save(&dir, &c) {
                    Ok(()) => println!("Web 端已开启"),
                    Err(e) => println!("{e}"),
                }
            }
            "web-off" => {
                let mut c = web::load(&dir);
                c.enabled = false;
                match web::save(&dir, &c) {
                    Ok(()) => println!("Web 端已关闭"),
                    Err(e) => println!("{e}"),
                }
            }
            "web-port" => {
                let Some(p) = read_line(&format!("新端口（1024～65535，回车保持 {}）：", c.port)) else { continue };
                if p.trim().is_empty() {
                    continue;
                }
                match p.trim().parse::<u16>().map_err(|_| format!("端口不对：{p}")).and_then(|p| web::check_port(p).map(|_| p)) {
                    Ok(p) => {
                        let mut c = web::load(&dir);
                        c.port = p;
                        match web::save(&dir, &c) {
                            Ok(()) => println!("端口改为 {p}"),
                            Err(e) => println!("{e}"),
                        }
                    }
                    Err(e) => println!("{e}"),
                }
            }
            "web-password" => match prompt_password(&dir) {
                Ok(()) => println!("访问密码已修改，已登录的浏览器需要重新登录"),
                Err(e) => println!("{e}"),
            },
            "serve" => web::serve(core),
            "install" => install_service(),
            "uninstall" => uninstall_service(),
            "update" => {
                if check_update(core) {
                    return;
                }
            }
            _ => {}
        }
    }
}
