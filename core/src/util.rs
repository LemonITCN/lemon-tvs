use unicode_normalization::UnicodeNormalization;

pub fn fmt_iso(t: time::OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

pub fn now_iso() -> String {
    fmt_iso(time::OffsetDateTime::now_utc())
}

/// 解析 RFC 3339 时间，统一成 UTC 的 ISO 字符串；失败返回 None
pub fn parse_iso(s: &str) -> Option<String> {
    time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok().map(fmt_iso)
}

pub fn normalize(s: &str) -> String {
    s.nfkc().collect::<String>().to_lowercase()
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn uuid() -> String {
    let h = random_hex(16);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}
