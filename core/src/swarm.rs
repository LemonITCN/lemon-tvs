//! 磁力判活：向公共 UDP Tracker 查做种 / 下载人数（BEP 15 scrape，一次最多 70 个 info hash）。
//!
//! 几个 Tracker 并发查，同一个 hash 取各家最大值。规则：
//! - 有 Tracker 回答且做种 > 0 → VALID
//! - 有 Tracker 回答但都是 0 人做种 → INVALID（界面显示「无人做种」）
//! - 一家都没回答（网络不通 / UDP 被封）→ UNKNOWN，照样给用户
//!
//! UDP 不走用户设置的 HTTP / SOCKS 代理。

use std::collections::HashMap;
use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::time::Duration;

pub const TRACKERS: &[&str] = &[
    "tracker.opentrackr.org:1337",
    "open.stealth.si:80",
    "tracker.torrent.eu.org:451",
    "explodie.org:6969",
    "open.demonii.com:1337",
    "tracker.qu.ax:6969",
];

const PROTOCOL_ID: u64 = 0x41727101980;
const BATCH: usize = 70;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Swarm {
    pub seeders: i64,
    pub leechers: i64,
}

/// share_id（40 位十六进制或 32 位 Base32）→ 20 字节 info hash
pub fn info_hash(share_id: &str) -> Option<[u8; 20]> {
    let s = share_id.trim();
    let mut out = [0u8; 20];
    if s.len() == 40 {
        for i in 0..20 {
            out[i] = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
        }
        return Some(out);
    }
    if s.len() == 32 {
        let mut bits: u64 = 0;
        let mut n = 0;
        let mut k = 0;
        for c in s.to_ascii_uppercase().bytes() {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'2'..=b'7' => c - b'2' + 26,
                _ => return None,
            } as u64;
            bits = (bits << 5) | v;
            n += 5;
            if n >= 8 {
                n -= 8;
                out[k] = (bits >> n) as u8;
                k += 1;
                bits &= (1 << n) - 1;
            }
        }
        return (k == 20).then_some(out);
    }
    None
}

fn tid() -> u32 {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    u32::from_be_bytes(b)
}

/// 发一个包等回包（校验 action 与 transaction id），失败重试一次
fn roundtrip(sock: &UdpSocket, req: &[u8], action: u32, id: u32) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 8 + 12 * BATCH + 64];
    for _ in 0..2 {
        sock.send(req).ok()?;
        loop {
            match sock.recv(&mut buf) {
                Ok(n) if n >= 8 => {
                    let a = u32::from_be_bytes(buf[0..4].try_into().ok()?);
                    let t = u32::from_be_bytes(buf[4..8].try_into().ok()?);
                    if t != id {
                        continue;
                    }
                    if a != action {
                        return None;
                    }
                    return Some(buf[..n].to_vec());
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }
    None
}

/// 查一个 Tracker；返回与 hashes 同序的结果（这家不通就是 None）
fn scrape_one(tracker: &str, hashes: &[[u8; 20]]) -> Option<Vec<Swarm>> {
    let addr = tracker.to_socket_addrs().ok()?.find(|a| a.is_ipv4())?;
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect(addr).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(2500))).ok()?;
    let id = tid();
    let mut req = Vec::with_capacity(16);
    req.extend_from_slice(&PROTOCOL_ID.to_be_bytes());
    req.extend_from_slice(&0u32.to_be_bytes());
    req.extend_from_slice(&id.to_be_bytes());
    let resp = roundtrip(&sock, &req, 0, id)?;
    if resp.len() < 16 {
        return None;
    }
    let conn = &resp[8..16];
    let mut out = Vec::with_capacity(hashes.len());
    for chunk in hashes.chunks(BATCH) {
        let id = tid();
        let mut req = Vec::with_capacity(16 + 20 * chunk.len());
        req.extend_from_slice(conn);
        req.extend_from_slice(&2u32.to_be_bytes());
        req.extend_from_slice(&id.to_be_bytes());
        for h in chunk {
            req.extend_from_slice(h);
        }
        let resp = roundtrip(&sock, &req, 2, id)?;
        if resp.len() < 8 + 12 * chunk.len() {
            return None;
        }
        for i in 0..chunk.len() {
            let o = 8 + 12 * i;
            let n = |k: usize| u32::from_be_bytes(resp[o + k..o + k + 4].try_into().unwrap()) as i64;
            out.push(Swarm { seeders: n(0), leechers: n(8) });
        }
    }
    Some(out)
}

/// 并发查所有 Tracker，每个 hash 取最大值；没有任何一家回答的 hash 不在结果里
pub fn scrape(hashes: &[[u8; 20]]) -> HashMap<[u8; 20], Swarm> {
    scrape_with(hashes.iter().map(|h| (*h, vec![])).collect())
}

/// 磁力链接里自带的 UDP Tracker（host:port，最多 8 个）
pub fn magnet_trackers(url: &str) -> Vec<String> {
    let Some(q) = url.split_once('?').map(|x| x.1) else { return vec![] };
    let mut out: Vec<String> = vec![];
    for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
        if k != "tr" {
            continue;
        }
        let Some(rest) = v.strip_prefix("udp://") else { continue };
        let hp = rest.split('/').next().unwrap_or("").to_ascii_lowercase();
        if hp.contains(':') && !out.contains(&hp) && !TRACKERS.contains(&hp.as_str()) {
            out.push(hp);
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// 每个 hash 除了公共 Tracker，再查它自带的 Tracker；同一个 Tracker 的 hash 合成一批
pub fn scrape_with(items: Vec<([u8; 20], Vec<String>)>) -> HashMap<[u8; 20], Swarm> {
    let mut per: HashMap<String, Vec<[u8; 20]>> = HashMap::new();
    for (h, extra) in &items {
        for t in TRACKERS.iter().map(|x| x.to_string()).chain(extra.iter().cloned()) {
            let v = per.entry(t).or_default();
            if !v.contains(h) {
                v.push(*h);
            }
        }
    }
    let jobs: Vec<(String, Vec<[u8; 20]>)> = per.into_iter().collect();
    let merged: Mutex<HashMap<[u8; 20], Swarm>> = Mutex::new(HashMap::new());
    if jobs.is_empty() {
        return HashMap::new();
    }
    crate::net::map_concurrent(&jobs, 24, |(t, hashes)| {
        let Some(res) = scrape_one(t, hashes) else {
            if std::env::var_os("LEMON_TVS_TRACE").is_some() {
                eprintln!("[trace] tracker {t} 无响应");
            }
            return;
        };
        let mut m = merged.lock().unwrap();
        for (h, s) in hashes.iter().zip(res) {
            let e = m.entry(*h).or_default();
            e.seeders = e.seeders.max(s.seeders);
            e.leechers = e.leechers.max(s.leechers);
        }
    });
    merged.into_inner().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        let a = info_hash("709b408d069e534e7ecf28774d0426c1b7711c1f").unwrap();
        let b = info_hash("OCNUBDIGTZJU47WPFB3U2BBGYG3XCHA7").unwrap();
        assert_eq!(a, b);
        assert!(info_hash("xyz").is_none());
    }

    // cargo test -p lemon-tvs-core swarm -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_scrape() {
        let h = [
            info_hash("242133add8253892018c2e27410e18def574bc95").unwrap(),
            info_hash("f2a6b4c990a36933525cff28ea4ef2f0fb4996cb").unwrap(),
            info_hash("0123456789abcdef0123456789abcdef01234567").unwrap(),
        ];
        for t in TRACKERS {
            println!("{t}: {:?}", scrape_one(t, &h));
        }
        let m = scrape(&h);
        println!("{m:?}");
        assert!(!m.is_empty());
    }
}
