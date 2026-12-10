//! lemon-tvs 命令行：MCP 服务（stdio / HTTP）、常用操作与无头版（Web 端、交互菜单、系统服务，docs/web.md）。
//! 与图形界面共用同一个数据目录。

mod menu;
mod service;
mod web;

use serde_json::{json, Value};
use std::io::IsTerminal;
use std::process::ExitCode;

const HELP: &str = "柠檬影视库命令行

用法：lemon-tvs [--data-dir 目录] <命令> [参数]
      在终端里不带参数运行进入交互菜单

无头版（树莓派、NAS、服务器）：
  serve                       前台常驻运行：Web 端、MCP HTTP、每天检查更新（系统服务运行的就是它）
  web                         显示 Web 端状态与访问地址
  web on [--port 端口] [--password-stdin]
                              开启 Web 端（还没有访问密码时先设置）
  web off                     关闭 Web 端
  web password [--password-stdin]
                              修改访问密码
  web port <端口>              修改 Web 端端口（默认 17320）
  install-service             装成开机自启的系统服务（Linux systemd，需要 sudo）
  uninstall-service           卸载系统服务（数据目录保留）

命令：
  mcp                         以 stdio 方式运行 MCP 服务（给 AI 客户端用）
  mcp-http [--port 端口]       在 127.0.0.1 上运行 HTTP MCP 服务（前台运行，Ctrl+C 停止）
  mcp-config                  打印 MCP 客户端配置示例
  search <关键词> [--provider quark,baidu] [--limit N] [--json]
  link <资源ID>                获取链接（配置了自己网盘时会转存再分享）
  check <资源ID>               检测链接有效性
  parse <文字>                 从文字中识别网盘分享链接
  channels                    列出频道
  channels add|remove|enable|disable <频道>
  update [check]              检查新版本（官网与 GitHub）
  update status               显示更新状态（不联网）
  update download             下载并校验新版本的安装包
  update install              安装已下载的新版本（替换程序会等本命令退出后安装）
  call <方法> [JSON 参数]       直接调用内核方法（见 docs/api.md）
  version                     显示版本
";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut data_dir: Option<String> = None;
    if let Some(i) = args.iter().position(|a| a == "--data-dir") {
        if i + 1 < args.len() {
            data_dir = Some(args[i + 1].clone());
            args.drain(i..=i + 1);
        }
    }
    let cmd = args.first().cloned().unwrap_or_default();
    let menu = cmd.is_empty() && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if (cmd.is_empty() && !menu) || cmd == "help" || cmd == "-h" || cmd == "--help" {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    // 替换程序（由 update.install 拷到数据目录后启动），不打开数据库
    if cmd == "update-helper" {
        return match lemon_tvs_core::update::helper::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if cmd == "version" || cmd == "--version" || cmd == "-V" {
        println!("LemonTVs {}", lemon_tvs_core::VERSION);
        return ExitCode::SUCCESS;
    }
    // 系统服务的安装与卸载以 root 运行，不打开（root 的）数据库
    if cmd == "install-service" || cmd == "uninstall-service" {
        let r = if cmd == "install-service" {
            service::install().map(|u| {
                println!("已装成系统服务 {}（以用户 {u} 运行），开机自动启动", service::NAME);
                println!("程序在 {}，命令 lemon-tvs 已指向它", service::installed_exe().display());
                println!("用 {u} 账号运行 lemon-tvs 进菜单开启 Web 端；查看日志：journalctl -u {} -f", service::NAME);
            })
        } else {
            service::uninstall().map(|_| println!("已卸载系统服务（数据目录保留）"))
        };
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let core = match lemon_tvs_core::init(data_dir.as_deref().map(std::path::Path::new)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("初始化失败：{e}");
            return ExitCode::FAILURE;
        }
    };
    if menu {
        menu::run(core);
        return ExitCode::SUCCESS;
    }
    let rest = &args[1..];
    let flag = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned();
    let has = |name: &str| rest.iter().any(|a| a == name);
    let positional: Vec<&String> = {
        let mut v = vec![];
        let mut skip = false;
        for a in rest {
            if skip {
                skip = false;
                continue;
            }
            if a == "--provider" || a == "--limit" || a == "--port" {
                skip = true;
                continue;
            }
            if a.starts_with("--") {
                continue;
            }
            v.push(a);
        }
        v
    };
    let print = |r: Result<Value, String>| -> ExitCode {
        match r {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        }
    };
    match cmd.as_str() {
        "serve" => web::serve(core),
        "web" => match menu::web_cmd(core, rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        "mcp" => {
            lemon_tvs_core::mcp::run_stdio(core);
            ExitCode::SUCCESS
        }
        "mcp-http" => {
            let port: Option<u16> = flag("--port").and_then(|p| p.parse().ok());
            match core.call("mcp.start", &json!({"port": port})) {
                Ok(st) => {
                    eprintln!("MCP 服务：{}", st["url"].as_str().unwrap_or(""));
                    eprintln!("令牌：{}", st["token"].as_str().unwrap_or(""));
                    loop {
                        std::thread::sleep(std::time::Duration::from_secs(3600));
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "mcp-config" => {
            let st = core.mcp_status();
            let cfg = json!({"mcpServers": {"lemon-tvs": {"command": st["stdio_command"], "args": ["mcp"]}}});
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap());
            ExitCode::SUCCESS
        }
        "search" => {
            let q = positional.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
            let limit = flag("--limit").and_then(|v| v.parse::<u64>().ok());
            let r = core.call("search", &json!({"query": q, "providers": flag("--provider").unwrap_or_default(), "limit": limit}));
            if has("--json") {
                return print(r);
            }
            match r {
                Ok(v) => {
                    for item in v["items"].as_array().into_iter().flatten() {
                        let pwd = item["password"].as_str().unwrap_or("");
                        println!(
                            "[{}] {}\n    {}{}\n    id={}  来源={}  {}",
                            item["provider"].as_str().unwrap_or(""),
                            item["title"].as_str().unwrap_or(""),
                            item["url"].as_str().unwrap_or(""),
                            if pwd.is_empty() { String::new() } else { format!("  提取码 {pwd}") },
                            item["id"].as_str().unwrap_or(""),
                            item["source"].as_str().unwrap_or(""),
                            item["updated_at"].as_str().unwrap_or("").get(..10).unwrap_or(""),
                        );
                    }
                    for s in v["sources"].as_array().into_iter().flatten() {
                        if let Some(e) = s["error"].as_str() {
                            eprintln!("来源 {} 不可用：{e}", s["source"].as_str().unwrap_or(""));
                        }
                    }
                    eprintln!("共 {} 条", v["total"]);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        "link" => print(positional.first().ok_or("缺少资源 ID".to_string()).and_then(|id| core.call("link.get", &json!({"id": id, "wait": true})))),
        "check" => print(positional.first().ok_or("缺少资源 ID".to_string()).and_then(|id| core.call("resource.check", &json!({"id": id})))),
        "parse" => {
            let text = positional.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
            print(core.call("link.parse", &json!({"text": text})))
        }
        "channels" => {
            let sub = positional.first().map(|s| s.as_str()).unwrap_or("");
            let id = positional.get(1).map(|s| s.as_str()).unwrap_or("");
            let r = match sub {
                "" | "list" => core.call("channels.list", &json!({})),
                "add" => core.call("channels.add", &json!({"id": id})),
                "remove" => core.call("channels.remove", &json!({"id": id})),
                "enable" => core.call("channels.set_enabled", &json!({"id": id, "enabled": true})),
                "disable" => core.call("channels.set_enabled", &json!({"id": id, "enabled": false})),
                _ => Err(format!("未知子命令：{sub}")),
            };
            print(r)
        }
        "update" => {
            let sub = positional.first().map(|s| s.as_str()).unwrap_or("check");
            match sub {
                "check" => {
                    let r = core.call("update.check", &json!({}));
                    if let Ok(v) = &r {
                        if let Some(e) = v["error"].as_str() {
                            eprintln!("{e}");
                            return ExitCode::FAILURE;
                        }
                        if has("--json") {
                            return print(r);
                        }
                        if v["available"].as_bool() == Some(true) {
                            println!("有新版本 {}（当前 {}）", v["latest"].as_str().unwrap_or(""), v["current"].as_str().unwrap_or(""));
                            let notes = v["notes"].as_str().unwrap_or("").trim();
                            if !notes.is_empty() {
                                println!("\n{notes}\n");
                            }
                            if v["can_install"].as_bool() == Some(true) {
                                println!("运行 lemon-tvs update download 下载，再运行 lemon-tvs update install 安装");
                            } else {
                                println!("不能在线更新：{}", v["reason"].as_str().unwrap_or(""));
                                println!("下载页：{}", v["release_url"].as_str().unwrap_or(""));
                            }
                        } else {
                            println!("已是最新版本 {}", v["current"].as_str().unwrap_or(""));
                        }
                        return ExitCode::SUCCESS;
                    }
                    print(r)
                }
                "status" => print(core.call("update.status", &json!({}))),
                "download" => {
                    if let Err(e) = core.call("update.download", &json!({})) {
                        eprintln!("{e}");
                        return ExitCode::FAILURE;
                    }
                    loop {
                        let v = core.call("update.status", &json!({})).unwrap_or_default();
                        let d = &v["download"];
                        match d["state"].as_str().unwrap_or("") {
                            "downloading" => {
                                eprint!("\r下载 {}：{} / {} 字节", d["name"].as_str().unwrap_or(""), d["done"], d["total"]);
                                std::thread::sleep(std::time::Duration::from_millis(500));
                            }
                            "ready" => {
                                eprintln!("\r已下载并校验 {}", d["name"].as_str().unwrap_or(""));
                                return ExitCode::SUCCESS;
                            }
                            _ => {
                                eprintln!("\n下载失败：{}", d["error"].as_str().unwrap_or("未知原因"));
                                return ExitCode::FAILURE;
                            }
                        }
                    }
                }
                "install" => match core.call("update.install", &json!({"relaunch": false})) {
                    Ok(v) if v["action"] == "manual" => {
                        println!("{}\n\n  {}", v["message"].as_str().unwrap_or(""), v["command"].as_str().unwrap_or(""));
                        ExitCode::SUCCESS
                    }
                    Ok(v) => {
                        println!("替换程序已启动，正在安装 {}，日志见数据目录下 logs/update.log", v["version"].as_str().unwrap_or(""));
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        ExitCode::FAILURE
                    }
                },
                _ => {
                    eprintln!("未知子命令：{sub}");
                    ExitCode::FAILURE
                }
            }
        }
        "call" => {
            let method = positional.first().map(|s| s.as_str()).unwrap_or("");
            let params: Value = match positional.get(1) {
                Some(s) => match serde_json::from_str(s) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("参数不是合法 JSON：{e}");
                        return ExitCode::FAILURE;
                    }
                },
                None => json!({}),
            };
            print(core.call(method, &params))
        }
        other => {
            eprintln!("未知命令：{other}\n\n{HELP}");
            ExitCode::FAILURE
        }
    }
}
