//! 发布签名：每个 Release 附带 SHA256SUMS（sha256sum 格式）与 SHA256SUMS.sig。
//! 签名 = Ed25519(私钥, SHA256SUMS 文件的原始字节)，.sig 文件内容是 64 字节签名的标准 base64（一行）。
//! 私钥只在 GitHub Secrets（LEMON_TVS_RELEASE_SIGNING_KEY，32 字节种子的 base64）与维护者本机；
//! 公钥编进程序，在线更新只接受用它验签通过的清单。不加签名域前缀，任何人都能用 openssl 手工核对。
//!
//! 这个文件只依赖 ed25519-dalek 与 base64：发布签名工具（tools/release-sign）直接 `#[path]` 引用它，不必编译整个内核。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use std::collections::BTreeMap;

/// 内置的发布签名公钥（base64）
pub const RELEASE_PUBLIC_KEY: &str = "tr42h0RyGmBkNn4GiMQbd83w+p9Uizolvh2pK9BpH14=";

pub const SUMS_NAME: &str = "SHA256SUMS";
pub const SIG_NAME: &str = "SHA256SUMS.sig";
/// 签名私钥所在的环境变量
pub const KEY_ENV: &str = "LEMON_TVS_RELEASE_SIGNING_KEY";

pub const BAD_SIGNATURE: &str = "发布签名无效：SHA256SUMS 不是 LemonTVs 官方签发的，拒绝更新";

pub fn public_key_bytes(b64: &str) -> Result<[u8; 32], String> {
    let b = B64.decode(b64.trim()).map_err(|_| "公钥不是合法的 base64".to_string())?;
    b.try_into().map_err(|_| "公钥应为 32 字节".to_string())
}

pub fn builtin_public_key() -> [u8; 32] {
    public_key_bytes(RELEASE_PUBLIC_KEY).expect("内置发布公钥格式错误")
}

/// 解析 32 字节种子的 base64
pub fn parse_signing_key(b64: &str) -> Result<SigningKey, String> {
    let seed = B64.decode(b64.trim()).map_err(|_| "签名私钥不是合法的 base64".to_string())?;
    let seed: [u8; 32] = seed.try_into().map_err(|v: Vec<u8>| format!("签名私钥应为 32 字节种子，实际 {} 字节", v.len()))?;
    Ok(SigningKey::from_bytes(&seed))
}

/// 私钥对应的公钥（base64）
pub fn public_key_of(key: &SigningKey) -> String {
    B64.encode(key.verifying_key().to_bytes())
}

/// 对 SHA256SUMS 内容签名，返回 .sig 文件内容（base64 + 换行）
pub fn sign_sums(key: &SigningKey, sums: &[u8]) -> String {
    format!("{}\n", B64.encode(key.sign(sums).to_bytes()))
}

/// 用公钥验证 SHA256SUMS 与 .sig 文件内容
pub fn verify_sums(public: &[u8; 32], sums: &[u8], sig_file: &[u8]) -> Result<(), String> {
    let bad = || BAD_SIGNATURE.to_string();
    let text = std::str::from_utf8(sig_file).map_err(|_| bad())?;
    let sig = B64.decode(text.trim()).map_err(|_| bad())?;
    let sig: [u8; 64] = sig.try_into().map_err(|_| bad())?;
    let vk = VerifyingKey::from_bytes(public).map_err(|_| bad())?;
    vk.verify_strict(sums, &Signature::from_bytes(&sig)).map_err(|_| bad())
}

/// 解析 sha256sum 格式的清单：每行「64 位十六进制  文件名」（文件名前可带 *）。
/// 文件名不能含路径分隔符；格式不对或同名重复直接报错。
pub fn parse_sums(sums: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let text = std::str::from_utf8(sums).map_err(|_| "SHA256SUMS 不是文本".to_string())?;
    let mut out = BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let b = line.as_bytes();
        if b.len() < 66 || b[64] != b' ' || !b[..64].iter().all(u8::is_ascii_hexdigit) {
            return Err(format!("SHA256SUMS 第 {n} 行格式不正确"));
        }
        let sum = line[..64].to_ascii_lowercase();
        let name = line[65..].trim_start_matches(' ');
        let name = name.strip_prefix('*').unwrap_or(name);
        if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
            return Err(format!("SHA256SUMS 第 {n} 行文件名不正确"));
        }
        if out.insert(name.to_string(), sum).is_some() {
            return Err(format!("SHA256SUMS 里 {name} 出现了两次"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify() {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let pubk = key.verifying_key().to_bytes();
        let sums = b"0000000000000000000000000000000000000000000000000000000000000000  a.dmg\n";
        let sig = sign_sums(&key, sums);
        assert!(sig.ends_with('\n') && sig.trim().len() == 88);
        verify_sums(&pubk, sums, sig.as_bytes()).unwrap();
        // 改一个字节就不通过
        let mut bad = sums.to_vec();
        bad[0] = b'1';
        assert!(verify_sums(&pubk, &bad, sig.as_bytes()).is_err());
        // 别的公钥不通过
        assert!(verify_sums(&builtin_public_key(), sums, sig.as_bytes()).is_err());
        assert!(verify_sums(&pubk, sums, b"not base64").is_err());
        let k2 = parse_signing_key(&B64.encode([7u8; 32])).unwrap();
        assert_eq!(public_key_of(&k2), B64.encode(pubk));
        assert!(parse_signing_key("AAAA").is_err());
    }

    #[test]
    fn sums_parsing() {
        let h = "ab".repeat(32);
        let m = parse_sums(format!("{h}  a.dmg\n{h} *b.zip\r\n\n").as_bytes()).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m["b.zip"], h);
        assert!(parse_sums(format!("{h}  ../x\n").as_bytes()).is_err());
        assert!(parse_sums(format!("{h}  a\n{h}  a\n").as_bytes()).is_err());
        assert!(parse_sums(b"xyz  a\n").is_err());
    }
}
