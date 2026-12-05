//! 把 assets/icon 下界面要用的图片编进程序（标志、关于页图标）。图标是另一边生成的：缺文件时打警告继续，运行时改用系统图标。

use std::fmt::Write;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..").join("assets").join("icon");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut out = String::new();
    for (name, rel) in [("MARK_64", "mark-64.png"), ("MARK_128", "mark-128.png"), ("APP_128", "png/128.png")] {
        let p = root.join(rel);
        println!("cargo:rerun-if-changed={}", p.display());
        if p.is_file() {
            let abs = p.canonicalize().unwrap();
            writeln!(out, "pub const {name}: Option<&[u8]> = Some(include_bytes!({:?}));", abs.to_string_lossy()).unwrap();
        } else {
            println!("cargo:warning=缺少图标 assets/icon/{rel}，界面里改用系统图标");
            writeln!(out, "pub const {name}: Option<&[u8]> = None;").unwrap();
        }
    }
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("assets.rs");
    std::fs::write(dest, out).unwrap();
}
