//! lemon-tvs 命令行：MCP 服务（stdio / HTTP）与常用操作。与图形界面共用同一个数据目录。

use serde_json::{json, Value};
use std::process::ExitCode;

const HELP: &str = "柠檬影视库命令行

用法：lemon-tvs [--data-dir 目录] <命令> [参数]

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
    if cmd.is_empty() || cmd == "help" || cmd == "-h" || cmd == "--help" {
        print!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if cmd == "version" || cmd == "--version" || cmd == "-V" {
        println!("LemonTVs {}", lemon_tvs_core::VERSION);
        return ExitCode::SUCCESS;
    }
    let core = match lemon_tvs_core::init(data_dir.as_deref().map(std::path::Path::new)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("初始化失败：{e}");
            return ExitCode::FAILURE;
        }
    };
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
