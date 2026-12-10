//! 自动更新测试：本地 HTTP 测试服务器模拟官网镜像与 GitHub。

use super::source::{self, Asset, Sources};
use super::*;
use ed25519_dalek::SigningKey;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
#[cfg(unix)]
use std::process::Command;
use std::time::Duration;

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

struct Server {
    base: String,
    routes: Routes,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let routes: Routes = Arc::new(Mutex::new(HashMap::new()));
        let hits = Arc::new(Mutex::new(vec![]));
        let (r, h) = (routes.clone(), hits.clone());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (r, h) = (r.clone(), h.clone());
                std::thread::spawn(move || {
                    let mut rd = BufReader::new(s.try_clone().unwrap());
                    let mut line = String::new();
                    if rd.read_line(&mut line).is_err() {
                        return;
                    }
                    loop {
                        let mut l = String::new();
                        if rd.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                            break;
                        }
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    h.lock().unwrap().push(path.clone());
                    let (code, body) = r.lock().unwrap().get(&path).cloned().unwrap_or((404, b"not found".to_vec()));
                    let mut w = s;
                    let _ = write!(w, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = w.write_all(&body);
                });
            }
        });
        Server { base, routes, hits }
    }
    fn set(&self, path: &str, code: u16, body: impl Into<Vec<u8>>) {
        self.routes.lock().unwrap().insert(path.to_string(), (code, body.into()));
    }
    fn hit(&self, path: &str) -> bool {
        self.hits.lock().unwrap().iter().any(|p| p == path)
    }
    fn sources(&self, portal: bool) -> Sources {
        Sources {
            portal: portal.then(|| format!("{}/portal/", self.base)),
            github_api: format!("{}/api/releases", self.base),
            github_download: format!("{}/gh/", self.base),
            github_page: format!("{}/page/", self.base),
        }
    }
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&[9u8; 32])
}

fn portal_json(ver: &str, files: &[&str]) -> String {
    let files: Vec<Value> = files.iter().map(|f| json!({"name": f, "size": 0})).collect();
    json!({"schema":1,"product":"LemonTVs","version":ver,"tag":format!("v{ver}"),"publishedAt":"2026-12-05T00:00:00Z","dir":format!("{ver}/"),"notes":"官网说明","files":files}).to_string()
}

fn github_json(base: &str, rels: &[(&str, bool, &[&str])]) -> String {
    let list: Vec<Value> = rels
        .iter()
        .map(|(v, pre, files)| {
            json!({"tag_name": format!("v{v}"), "draft": false, "prerelease": pre, "body": "GitHub 说明", "published_at": "2026-12-05T00:00:00Z",
                "html_url": format!("{base}/page/v{v}"),
                "assets": files.iter().map(|f| json!({"name": f, "size": 3, "browser_download_url": format!("{base}/gh/v{v}/{f}")})).collect::<Vec<_>>()})
        })
        .collect();
    Value::Array(list).to_string()
}

fn net_direct() {
    crate::net::set_proxy_mode(crate::net::ProxyMode::None);
}

#[test]
fn versions() {
    assert_eq!(source::compare("1.0.10", "1.0.9"), Ord::Greater);
    assert_eq!(source::compare("v1.0.9", "1.0.9"), Ord::Equal);
    assert_eq!(source::compare("1.0", "1.0.0"), Ord::Equal);
    assert_eq!(source::compare("1.0.1-beta", "1.0.0"), Ord::Less); // 预发布不算
    assert_eq!(source::compare("abc", "0.0.1"), Ord::Less);
}

#[test]
fn package_names() {
    assert_eq!(package_name(KIND_APP, "1.0.17", "aarch64"), "LemonTVs-1.0.17-macos-universal.dmg");
    assert_eq!(package_name(KIND_INSTALLER, "v1.0.17", "x86_64"), "LemonTVs-1.0.17-windows-x64-setup.exe");
    assert_eq!(package_name(KIND_PORTABLE, "1.0.17", "aarch64"), "LemonTVs-1.0.17-windows-arm64-portable.zip");
    assert_eq!(package_name(KIND_TARBALL, "1.0.17", "aarch64"), "LemonTVs-1.0.17-linux-aarch64.tar.gz");
    assert_eq!(package_name(KIND_HEADLESS, "1.0.17", "aarch64"), "lemon-tvs-1.0.17-linux-aarch64-headless.tar.gz");
    assert_eq!(package_name(KIND_DEB, "1.0.17", "x86_64"), "lemon-tvs_1.0.17_amd64.deb");
    assert_eq!(package_name(KIND_RPM, "1.0.17", "aarch64"), "lemon-tvs-1.0.17-1.aarch64.rpm");
    assert_eq!(package_name(KIND_DEB, "1.0.17", "riscv64"), "");
}

fn touch(p: &Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

#[test]
fn install_kind_detection() {
    let t = tmp("detect");
    let none = t.join("no-dpkg");
    // macOS：界面程序与命令行都能认出 .app
    let app = t.join("Apps/LemonTVs.app");
    touch(&app.join("Contents/MacOS/LemonTVs"));
    touch(&app.join("Contents/Helpers/lemon-tvs"));
    let i = detect(&app.join("Contents/MacOS/LemonTVs"), "macos", &none).unwrap();
    assert_eq!((i.kind.as_str(), i.target.clone()), (KIND_APP, app.clone()));
    assert_eq!(i.cli, app.join("Contents/Helpers/lemon-tvs"));
    assert_eq!(detect(&app.join("Contents/Helpers/lemon-tvs"), "macos", &none).unwrap().kind, KIND_APP);
    assert!(detect(&t.join("target/debug/LemonTVs"), "macos", &none).is_err()); // 开发版
    assert!(detect(Path::new("/Volumes/LemonTVs/LemonTVs.app/Contents/MacOS/LemonTVs"), "macos", &none).is_err());
    // Windows：有卸载程序 = 安装版，否则免安装
    let w = t.join("win");
    touch(&w.join("LemonTVs.exe"));
    touch(&w.join("lemon-tvs.exe"));
    assert_eq!(detect(&w.join("LemonTVs.exe"), "windows", &none).unwrap().kind, KIND_PORTABLE);
    touch(&w.join("unins000.exe"));
    let i = detect(&w.join("lemon-tvs.exe"), "windows", &none).unwrap();
    assert_eq!((i.kind.as_str(), i.relaunch.clone()), (KIND_INSTALLER, w.join("LemonTVs.exe")));
    assert!(detect(&t.join("dev/LemonTVs.exe"), "windows", &none).is_err());
    // Linux：/usr/bin 是包管理器装的；其他目录要有两个程序
    let dpkg = t.join("lemon-tvs.list");
    assert_eq!(detect(Path::new("/usr/bin/LemonTVs"), "linux", &none).unwrap().kind, KIND_RPM);
    touch(&dpkg);
    assert_eq!(detect(Path::new("/usr/bin/lemon-tvs"), "linux", &dpkg).unwrap().kind, KIND_DEB);
    let l = t.join("home/.local/bin");
    touch(&l.join("LemonTVs"));
    assert!(detect(&l.join("LemonTVs"), "linux", &none).is_err());
    touch(&l.join("lemon-tvs"));
    let i = detect(&l.join("LemonTVs"), "linux", &none).unwrap();
    assert_eq!((i.kind.as_str(), i.target.clone()), (KIND_TARBALL, l.clone()));
    // 无头版：只有 lemon-tvs；只有官方无头版程序才认，开发版与图形版里的命令行不认
    let h = t.join("opt/lemon-tvs");
    touch(&h.join("lemon-tvs"));
    assert!(detect_with(&h.join("lemon-tvs"), "linux", &none, false).is_err());
    let i = detect_with(&h.join("lemon-tvs"), "linux", &none, true).unwrap();
    assert_eq!((i.kind.as_str(), i.target.clone()), (KIND_HEADLESS, h.clone()));
    assert_eq!(detect_with(&l.join("lemon-tvs"), "linux", &none, true).unwrap().kind, KIND_TARBALL);
    assert_eq!(detect_with(Path::new("/usr/bin/lemon-tvs"), "linux", &dpkg, true).unwrap().kind, KIND_DEB);
    let _ = std::fs::remove_dir_all(t);
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ltv-update-{name}-{}", crate::util::random_hex(4)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn sources_combinations() {
    net_direct();
    let s = Server::start();
    let files = ["SHA256SUMS", "SHA256SUMS.sig", "a.dmg"];
    let src = s.sources(true);
    // 官网新
    s.set("/portal/current.json", 200, portal_json("1.0.20", &files));
    s.set("/api/releases", 200, github_json(&s.base, &[("1.0.19", false, &files)]));
    let r = source::fetch_latest(&src).unwrap().unwrap();
    assert_eq!((r.version.as_str(), r.source), ("1.0.20", "portal"));
    assert_eq!(r.asset("a.dmg").unwrap().url, format!("{}/portal/1.0.20/a.dmg", s.base));
    // GitHub 新（含预发布与非 v 标签的被忽略）
    s.set("/api/releases", 200, github_json(&s.base, &[("1.0.21", false, &files), ("1.0.30", true, &files)]));
    let r = source::fetch_latest(&src).unwrap().unwrap();
    assert_eq!((r.version.as_str(), r.source), ("1.0.21", "github"));
    // 一样新：用官网，备用地址是 GitHub 的同名文件，GitHub 独有的文件补上
    s.set("/api/releases", 200, github_json(&s.base, &[("1.0.20", false, &["a.dmg", "extra.zip"])]));
    let r = source::fetch_latest(&src).unwrap().unwrap();
    assert_eq!(r.source, "portal");
    assert_eq!(r.asset("a.dmg").unwrap().fallback.as_deref(), Some(format!("{}/gh/v1.0.20/a.dmg", s.base).as_str()));
    assert_eq!(r.asset("extra.zip").unwrap().url, format!("{}/gh/v1.0.20/extra.zip", s.base));
    assert_eq!(r.url, format!("{}/page/v1.0.20", s.base));
    // 官网 404：用 GitHub
    s.set("/portal/current.json", 404, "");
    assert_eq!(source::fetch_latest(&src).unwrap().unwrap().source, "github");
    // 官网出错：用 GitHub
    s.set("/portal/current.json", 500, "");
    assert_eq!(source::fetch_latest(&src).unwrap().unwrap().source, "github");
    // GitHub 出错：用官网
    s.set("/portal/current.json", 200, portal_json("1.0.20", &files));
    s.set("/api/releases", 500, "");
    assert_eq!(source::fetch_latest(&src).unwrap().unwrap().source, "portal");
    // 两边都失败、或官网没有而 GitHub 失败：报错（不能当成没有新版本）
    s.set("/portal/current.json", 404, "");
    assert!(source::fetch_latest(&src).is_err());
    s.set("/portal/current.json", 500, "");
    assert!(source::fetch_latest(&src).is_err());
    // 官网关掉：只查 GitHub
    s.set("/api/releases", 200, github_json(&s.base, &[("1.0.5", false, &files)]));
    s.set("/portal/current.json", 200, portal_json("1.0.99", &files));
    assert_eq!(source::fetch_latest(&s.sources(false)).unwrap().unwrap().version, "1.0.5");
    // 官网版本信息不对：报错并用 GitHub
    s.set("/portal/current.json", 200, r#"{"version":"1.0.99","dir":"../"}"#);
    assert_eq!(source::fetch_latest(&src).unwrap().unwrap().version, "1.0.5");
    // 官网的预发布当作没有
    s.set("/portal/current.json", 200, portal_json("1.1.0-beta", &files));
    assert_eq!(source::fetch_latest(&src).unwrap().unwrap().version, "1.0.5");
}

#[test]
fn portal_env() {
    // 只测解析规则，不改进程环境
    let s = Sources::from_env();
    assert!(s.portal.is_none() || s.portal.as_deref().unwrap().ends_with('/'));
}

/// 发布一个版本：安装包内容 pkg，清单与签名
fn publish(s: &Server, prefix: &str, ver: &str, pkg_name: &str, pkg: &[u8], k: &SigningKey) {
    let sums = format!("{}  {pkg_name}\n", hex(&Sha256::digest(pkg)));
    s.set(&format!("{prefix}{ver}/SHA256SUMS"), 200, sums.clone());
    s.set(&format!("{prefix}{ver}/SHA256SUMS.sig"), 200, sign::sign_sums(k, sums.as_bytes()));
    s.set(&format!("{prefix}{ver}/{pkg_name}"), 200, pkg.to_vec());
}

fn service(s: &Server, data: &Path, exe: &Path) -> Arc<Service> {
    let mut o = Options::new(data, "1.0.10");
    o.sources = s.sources(true);
    o.public_key = key().verifying_key().to_bytes();
    o.exe = Some(exe.to_path_buf());
    o.os = "linux".into();
    o.arch = "x86_64".into();
    o.dpkg_list = data.join("no-dpkg");
    Arc::new(Service::new(o))
}

fn assets(s: &Server, ver: &str, name: &str) -> (Asset, Asset, Asset) {
    let a = |n: &str| Asset { name: n.into(), size: 0, url: format!("{}/portal/{ver}/{n}", s.base), fallback: Some(format!("{}/gh/v{ver}/{n}", s.base)) };
    (a(name), a("SHA256SUMS"), a("SHA256SUMS.sig"))
}

#[test]
fn download_verify_and_fallback() {
    net_direct();
    let s = Server::start();
    let t = tmp("dl");
    let inst = t.join("app");
    touch(&inst.join("LemonTVs"));
    touch(&inst.join("lemon-tvs"));
    let svc = service(&s, &t.join("data"), &inst.join("LemonTVs"));
    let name = "LemonTVs-1.0.11-linux-x86_64.tar.gz";
    let pkg = b"package-bytes".to_vec();
    let no = AtomicBool::new(false);
    // 官网的安装包 404：改从 GitHub 下载同一个文件
    publish(&s, "/portal/", "1.0.11", name, &pkg, &key());
    publish(&s, "/gh/v", "1.0.11", name, &pkg, &key());
    s.set(&format!("/portal/1.0.11/{name}"), 404, "");
    let (p, sums, sig) = assets(&s, "1.0.11", name);
    assert_eq!(svc.fetch_package("1.0.11", &p, &sums, &sig, &no).unwrap(), pkg.len() as u64);
    assert!(s.hit(&format!("/gh/v1.0.11/{name}")));
    assert_eq!(std::fs::read(t.join("data/update").join(name)).unwrap(), pkg);
    assert!(svc.manifest().is_some());

    // 签名不对：拒绝，且不换 GitHub 再试
    let s2 = Server::start();
    let svc2 = service(&s2, &t.join("data2"), &inst.join("LemonTVs"));
    publish(&s2, "/portal/", "1.0.12", name, &pkg, &SigningKey::from_bytes(&[1u8; 32]));
    publish(&s2, "/gh/v", "1.0.12", name, &pkg, &key());
    let (p, sums, sig) = assets(&s2, "1.0.12", name);
    let e = svc2.fetch_package("1.0.12", &p, &sums, &sig, &no).unwrap_err();
    assert!(e.contains("签名无效"), "{e}");
    assert!(!s2.hit("/gh/v1.0.12/SHA256SUMS.sig"));
    assert!(!s2.hit(&format!("/portal/1.0.12/{name}")));

    // 哈希不符：拒绝并删除，不换另一边再试
    let s3 = Server::start();
    let svc3 = service(&s3, &t.join("data3"), &inst.join("LemonTVs"));
    publish(&s3, "/portal/", "1.0.13", name, &pkg, &key());
    s3.set(&format!("/portal/1.0.13/{name}"), 200, b"tampered".to_vec());
    publish(&s3, "/gh/v", "1.0.13", name, &pkg, &key());
    let (p, sums, sig) = assets(&s3, "1.0.13", name);
    let e = svc3.fetch_package("1.0.13", &p, &sums, &sig, &no).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    assert!(!s3.hit(&format!("/gh/v1.0.13/{name}")));
    assert!(!t.join("data3/update").join(name).exists());
    assert!(!t.join("data3/update").join(format!("{name}.part")).exists());

    // 清单里没有这个包：拒绝
    let (p, sums, sig) = assets(&s3, "1.0.13", "other.tar.gz");
    assert!(svc3.fetch_package("1.0.13", &p, &sums, &sig, &no).unwrap_err().contains("签名清单里没有"));

    // 取消
    let yes = AtomicBool::new(true);
    let (p, sums, sig) = assets(&s, "1.0.11", name);
    let svc4 = service(&s, &t.join("data4"), &inst.join("LemonTVs"));
    assert!(svc4.fetch_package("1.0.11", &p, &sums, &sig, &yes).unwrap_err().contains("取消"));
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn check_and_status() {
    net_direct();
    let s = Server::start();
    let t = tmp("status");
    let inst = t.join("app");
    touch(&inst.join("LemonTVs"));
    touch(&inst.join("lemon-tvs"));
    let svc = service(&s, &t.join("data"), &inst.join("LemonTVs"));
    assert_eq!(svc.info()["reason"], "还没有检查过更新");
    let name = "LemonTVs-1.0.11-linux-x86_64.tar.gz";
    s.set("/portal/current.json", 200, portal_json("1.0.11", &["SHA256SUMS", name]));
    s.set("/api/releases", 200, "[]");
    // 没有签名：不能在线安装
    let i = svc.check();
    assert_eq!(i["available"], true);
    assert_eq!(i["kind"], KIND_TARBALL);
    assert_eq!(i["can_install"], false);
    assert!(i["reason"].as_str().unwrap().contains("签名"));
    s.set("/portal/current.json", 200, portal_json("1.0.11", &["SHA256SUMS", "SHA256SUMS.sig", name]));
    let i = svc.check();
    assert_eq!(i["can_install"], true, "{i}");
    assert_eq!(i["asset"], name);
    assert_eq!(i["action"], "restart");
    // 同版本：已是最新
    s.set("/portal/current.json", 200, portal_json("1.0.10", &["SHA256SUMS", "SHA256SUMS.sig", name]));
    let i = svc.check();
    assert_eq!((i["available"].as_bool(), i["reason"].as_str()), (Some(false), Some("已是最新版本")));
    // 下载并安装（替换程序用假的启动函数）
    s.set("/portal/current.json", 200, portal_json("1.0.11", &["SHA256SUMS", "SHA256SUMS.sig", name]));
    publish(&s, "/portal/", "1.0.11", name, b"pkg", &key());
    svc.check();
    svc.download().unwrap();
    for _ in 0..100 {
        if svc.info()["download"]["state"] != "downloading" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(svc.info()["download"]["state"], "ready", "{}", svc.info());
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn install_spawns_helper() {
    net_direct();
    let s = Server::start();
    let t = tmp("install");
    let inst = t.join("app");
    touch(&inst.join("LemonTVs"));
    touch(&inst.join("lemon-tvs"));
    let data = t.join("data");
    let mut o = Options::new(&data, "1.0.10");
    o.sources = s.sources(false);
    o.public_key = key().verifying_key().to_bytes();
    o.exe = Some(inst.join("LemonTVs"));
    o.os = "linux".into();
    o.arch = "x86_64".into();
    o.dpkg_list = data.join("no-dpkg");
    let got: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let g = got.clone();
    o.spawn = Some(Arc::new(move |exe: &Path, args: &[String]| {
        assert!(exe.is_file());
        *g.lock().unwrap() = args.to_vec();
        Ok(())
    }));
    let svc = Service::new(o);
    assert!(svc.install(true).unwrap_err().contains("还没有下载"));
    let name = "LemonTVs-1.0.11-linux-x86_64.tar.gz";
    std::fs::create_dir_all(data.join("update")).unwrap();
    std::fs::write(data.join("update").join(name), b"pkg").unwrap();
    let m = Manifest { name: name.into(), version: "1.0.11".into(), sha256: hex(&Sha256::digest(b"pkg")), size: 3 };
    std::fs::write(data.join("update").join(MANIFEST), serde_json::to_vec(&m).unwrap()).unwrap();
    let r = svc.install(true).unwrap();
    assert_eq!(r["action"], "quit");
    let args = got.lock().unwrap().clone();
    assert_eq!(args[0], "update-helper");
    let h = helper::parse_args(&args[1..]).unwrap();
    assert_eq!((h.kind.as_str(), h.version.as_str(), h.from.as_str()), (KIND_TARBALL, "1.0.11", "1.0.10"));
    let rl = h.relaunch.clone().unwrap();
    assert!(rl.ends_with("app/LemonTVs") && !rl.to_string_lossy().starts_with(r"\\?\"), "{}", rl.display());
    // 安装包被改过：拒绝并删除
    std::fs::write(data.join("update").join(name), b"evil").unwrap();
    let svc2 = {
        let mut o = Options::new(&data, "1.0.10");
        o.exe = Some(inst.join("LemonTVs"));
        o.os = "linux".into();
        o.arch = "x86_64".into();
        o.dpkg_list = data.join("no-dpkg");
        Service::new(o)
    };
    assert!(svc2.install(true).unwrap_err().contains("损坏或被改动"));
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn startup_reads_last_result() {
    let t = tmp("last");
    let up = t.join("update");
    std::fs::create_dir_all(up.join("helper-abcd")).unwrap();
    std::fs::write(up.join("x.part"), b"").unwrap();
    let r = UpdateResult { ok: false, from: "1.0.10".into(), to: "1.0.11".into(), at: "now".into(), message: "挂载 DMG 失败".into() };
    std::fs::write(up.join(RESULT), serde_json::to_vec(&r).unwrap()).unwrap();
    let mut o = Options::new(&t, "1.0.10");
    o.exe = Some(t.join("nowhere/LemonTVs"));
    let svc = Service::new(o);
    assert_eq!(svc.info()["last_result"]["message"], "挂载 DMG 失败");
    assert!(!up.join("helper-abcd").exists() && !up.join("x.part").exists());
    assert!(svc.dismiss()["last_result"].is_null());
    assert!(!up.join(RESULT).exists());
    let _ = std::fs::remove_dir_all(t);
}

#[test]
fn designated_requirement_parsing() {
    let out = "Executable=/x\n# designated => identifier \"cn.lemonit.lemontvs\" and certificate leaf = H\"abc\"\n";
    assert_eq!(helper::parse_designated_requirement(out).unwrap(), "identifier \"cn.lemonit.lemontvs\" and certificate leaf = H\"abc\"");
    assert!(helper::parse_designated_requirement("nothing").is_none());
}

/// 在临时目录里打一个 tar.gz，验证替换安装目录、版本不符时保留原程序
#[cfg(unix)]
#[test]
fn helper_replaces_tarball() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp("tarball");
    let mk = |dir: &Path, ver: &str| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("LemonTVs"), format!("ui {ver}")).unwrap();
        let cli = dir.join("lemon-tvs");
        std::fs::write(&cli, format!("#!/bin/sh\necho LemonTVs {ver}\n")).unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let target = t.join("bin");
    mk(&target, "1.0.10");
    std::fs::write(target.join("other"), b"keep").unwrap();
    let src = t.join("src/LemonTVs-1.0.11-linux-x86_64");
    mk(&src, "1.0.11");
    let pkg = t.join("pkg.tar.gz");
    assert!(Command::new("tar").arg("-czf").arg(&pkg).arg("-C").arg(t.join("src")).arg("LemonTVs-1.0.11-linux-x86_64").status().unwrap().success());
    let h = helper::Helper {
        data: t.join("data"),
        kind: KIND_TARBALL.into(),
        package: pkg.clone(),
        sha256: sha256_file(&pkg).unwrap().0,
        version: "1.0.11".into(),
        from: "1.0.10".into(),
        target: target.clone(),
        relaunch: None,
        pids: vec![],
    };
    // 版本号不对：保留原程序
    let bad = helper::Helper { version: "1.0.12".into(), ..h.clone() };
    assert!(bad.install().unwrap_err().contains("版本"));
    assert_eq!(std::fs::read_to_string(target.join("LemonTVs")).unwrap(), "ui 1.0.10");
    // 哈希不对：拒绝
    let bad = helper::Helper { sha256: "0".repeat(64), ..h.clone() };
    assert!(bad.install().is_err());
    // 降级：拒绝
    let bad = helper::Helper { from: "1.0.11".into(), ..h.clone() };
    assert!(bad.install().unwrap_err().contains("降级"));
    // 正常：替换两个程序，目录里其他文件不动，临时目录清掉
    h.run(false).unwrap();
    assert_eq!(std::fs::read_to_string(target.join("LemonTVs")).unwrap(), "ui 1.0.11");
    helper::check_cli_version(&target.join("lemon-tvs"), "1.0.11").unwrap();
    assert_eq!(std::fs::read(target.join("other")).unwrap(), b"keep");
    assert!(std::fs::read_dir(&target).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(STAGE_PREFIX)));
    let last: UpdateResult = serde_json::from_slice(&std::fs::read(t.join("data/update").join(RESULT)).unwrap()).unwrap();
    assert!(last.ok);
    assert!(t.join("data/logs/update.log").is_file());
    let _ = std::fs::remove_dir_all(t);
}

/// 免安装 zip：整个目录换掉
#[cfg(unix)]
#[test]
fn helper_replaces_portable_dir() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp("portable");
    let target = t.join("apps/LemonTVs-1.0.10-windows-x64");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(target.join("LemonTVs.exe"), b"old").unwrap();
    let src = t.join("src/LemonTVs-1.0.11-windows-x64");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("LemonTVs.exe"), b"new").unwrap();
    std::fs::write(src.join("lemon_tvs_core.dll"), b"dll").unwrap();
    std::fs::write(src.join("lemon-tvs.exe"), "#!/bin/sh\necho LemonTVs 1.0.11\n").unwrap();
    std::fs::set_permissions(src.join("lemon-tvs.exe"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let pkg = t.join("pkg.zip");
    // bsdtar（macOS）与 zip（Linux）都能打 zip
    let ok = Command::new("zip").current_dir(t.join("src")).arg("-qr").arg(&pkg).arg("LemonTVs-1.0.11-windows-x64").status().is_ok_and(|s| s.success())
        || Command::new("tar").current_dir(t.join("src")).arg("-a").arg("-cf").arg(&pkg).arg("LemonTVs-1.0.11-windows-x64").status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("没有 zip 工具，跳过");
        return;
    }
    let h = helper::Helper {
        data: t.join("data"),
        kind: KIND_PORTABLE.into(),
        package: pkg.clone(),
        sha256: sha256_file(&pkg).unwrap().0,
        version: "1.0.11".into(),
        from: "1.0.10".into(),
        target: target.clone(),
        relaunch: None,
        pids: vec![],
    };
    if let Err(e) = h.install() {
        if e.contains("解压安装包失败") {
            eprintln!("系统 tar 解不了 zip，跳过：{e}");
            return;
        }
        panic!("{e}");
    }
    assert_eq!(std::fs::read(target.join("LemonTVs.exe")).unwrap(), b"new");
    assert!(std::fs::read_dir(t.join("apps")).unwrap().count() == 1);
    let _ = std::fs::remove_dir_all(t);
}
