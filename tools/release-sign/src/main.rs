//! 发布签名工具（.github/workflows/build.yml 的 release 作业用）。
//!
//!   release-sign sign <SHA256SUMS>     用环境变量 LEMON_TVS_RELEASE_SIGNING_KEY（32 字节 Ed25519 种子的 base64）签名，
//!                                      先核对私钥与内置公钥匹配，写出 <SHA256SUMS>.sig
//!   release-sign verify <SHA256SUMS>   用内置公钥验证 <SHA256SUMS>.sig，并检查清单格式
//!   release-sign pubkey                打印内置公钥
//!
//! 签名逻辑与内核共用同一份源码（core/src/update/sign.rs），不必编译整个内核。

#[path = "../../../core/src/update/sign.rs"]
#[allow(dead_code)]
mod sign;

use std::process::ExitCode;

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    let file = args.get(1).cloned();
    let sig_path = |f: &str| format!("{f}.sig");
    match cmd {
        "pubkey" => {
            println!("{}", sign::RELEASE_PUBLIC_KEY);
            Ok(())
        }
        "sign" => {
            let f = file.ok_or("缺少 SHA256SUMS 路径")?;
            let raw = std::env::var(sign::KEY_ENV).map_err(|_| format!("没有设置环境变量 {}", sign::KEY_ENV))?;
            let key = sign::parse_signing_key(&raw)?;
            if sign::public_key_of(&key) != sign::RELEASE_PUBLIC_KEY {
                return Err(format!("签名私钥与内置公钥不匹配（私钥对应的公钥是 {}，内置的是 {}）", sign::public_key_of(&key), sign::RELEASE_PUBLIC_KEY));
            }
            let sums = std::fs::read(&f).map_err(|e| format!("读取 {f} 失败：{e}"))?;
            sign::parse_sums(&sums)?;
            std::fs::write(sig_path(&f), sign::sign_sums(&key, &sums)).map_err(|e| format!("写入签名失败：{e}"))?;
            println!("已签名 {f} → {}", sig_path(&f));
            Ok(())
        }
        "verify" => {
            let f = file.ok_or("缺少 SHA256SUMS 路径")?;
            let sums = std::fs::read(&f).map_err(|e| format!("读取 {f} 失败：{e}"))?;
            let sig = std::fs::read(sig_path(&f)).map_err(|e| format!("读取 {} 失败：{e}", sig_path(&f)))?;
            sign::verify_sums(&sign::builtin_public_key(), &sums, &sig)?;
            let n = sign::parse_sums(&sums)?.len();
            println!("验签通过：{f}（{n} 个文件，公钥 {}）", sign::RELEASE_PUBLIC_KEY);
            Ok(())
        }
        _ => Err("用法：release-sign sign|verify <SHA256SUMS> | release-sign pubkey".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
