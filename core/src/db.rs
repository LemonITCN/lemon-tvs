//! 本机 SQLite：资源索引、频道、搜索历史、设置、转存记录。凭据 AES-256-GCM 加密，密钥单独放数据目录。

use crate::util::now_iso;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Mutex;

/// 默认搜索频道（取自 fish2018/pansou 的推荐配置，MIT；按 docs/research-sources.md 的实测去掉了已死 / 停更 / 无链接的）
pub const DEFAULT_CHANNELS: &[&str] = &[
    "tgsearchers7", "Aliyun_4K_Movies", "yunpanx", "yp123pan", "yunpanxunlei", "peccxinpd", "gotopan",
    "PanjClub", "baicaoZY", "MCPH03", "bdwpzhpd", "shareAliyun", "Quark_Movies", "XiangxiuNBB", "ucquark",
    "xx123pan", "zyfb123", "vip115hot", "yunpan139", "yunpanuc", "yydf_hzl", "leoziyuan", "yoyokuakeduanju",
    "TG654TG", "QukanMovie", "yeqingjie_GJG666", "Baidu_netdisk", "D_wusun", "FLMdongtianfudi",
    "KaiPanshare", "rjyxfx", "newproductsourcing", "QuarkFree", "kkdj001", "jxwpzy", "kuakedongman",
    "xiangnikanj", "solidsexydoll", "guoman4K", "kduanju", "SharePanFilms", "dzsgx", "BooksRealm",
    "douerpan", "Netdisk_Movies", "jzmm_123pan", "wpan8", "mqte5", "regengguangya", "yy80986098",
    "pan_guangya", "guangyapan_episode", "guangya_hdhive", "guangyapindao", "quark_res", "tgbokee",
    "ucshare", "WFYSFX03", "fcij5", "xvth5", "xuexiziliaobaibaoku", "phzvip", "jdbigdiscount", "youxigs",
    "zhoulanziyuan", "seedhub_pro", "jnjy_5", "xxziliao", "wpzyk", "jpnd5", "XunLeiPinDao", "WPpindao",
    "kuyupan", "djya5", "zh_vip", "guangyaya2026", "alyp_17362", "rbzhwpzy", "Panzi88com",
    "PikPakShareChannel", "tgsearchers3", "pikpakpan",
];

pub struct Db {
    conn: Mutex<Connection>,
    key: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resource {
    pub id: String,
    pub title: String,
    pub note: String,
    pub url: String,
    pub password: String,
    pub provider: String,
    pub share_id: String,
    /// local 或 tg:<频道>
    pub source: String,
    pub source_url: String,
    pub discovered_at: String,
    pub updated_at: String,
    /// UNKNOWN / VALID / INVALID
    pub health_status: String,
    pub health_checked_at: Option<String>,
    /// 文件大小（来源网站给的，如「1.75 GB」；网盘一般为空）
    #[serde(default)]
    pub size: String,
    /// 磁力的做种 / 下载中人数（向公共 Tracker 查到的；没查过为 null）
    #[serde(default)]
    pub seeders: Option<i64>,
    #[serde(default)]
    pub leechers: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct Candidate {
    pub title: String,
    pub note: String,
    pub url: String,
    pub password: String,
    pub provider: String,
    pub share_id: String,
    pub source: String,
    pub source_url: String,
    pub discovered_at: String,
    pub size: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub last_synced: Option<String>,
    pub last_error: Option<String>,
    pub resource_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Delivery {
    pub id: String,
    pub resource_id: String,
    /// RUNNING / READY / FAILED / PENDING（结果不确定，不会自动重试）
    pub status: String,
    pub url: Option<String>,
    pub password: Option<String>,
    pub message: Option<String>,
    pub created_at: String,
}

pub fn resource_id(provider: &str, share_id: &str) -> String {
    let h = Sha256::digest(format!("{provider}:{share_id}").as_bytes());
    h.iter().map(|b| format!("{b:02x}")).collect::<String>()[..26].to_string()
}

fn row_resource(r: &Row) -> rusqlite::Result<Resource> {
    Ok(Resource {
        id: r.get("id")?,
        title: r.get("title")?,
        note: r.get("note")?,
        url: r.get("url")?,
        password: r.get("password")?,
        provider: r.get("provider")?,
        share_id: r.get("share_id")?,
        source: r.get("source")?,
        source_url: r.get("source_url")?,
        discovered_at: r.get("discovered_at")?,
        updated_at: r.get("updated_at")?,
        health_status: r.get("health_status")?,
        health_checked_at: r.get("health_checked_at")?,
        size: r.get("size")?,
        seeders: r.get("seeders")?,
        leechers: r.get("leechers")?,
    })
}

fn row_delivery(r: &Row) -> rusqlite::Result<Delivery> {
    Ok(Delivery {
        id: r.get("id")?,
        resource_id: r.get("resource_id")?,
        status: r.get("status")?,
        url: r.get("url")?,
        password: r.get("password")?,
        message: r.get("message")?,
        created_at: r.get("created_at")?,
    })
}

fn e(err: rusqlite::Error) -> String {
    format!("本地数据库错误：{err}")
}

impl Db {
    pub fn open(dir: &Path) -> Result<Db, String> {
        std::fs::create_dir_all(dir).map_err(|x| format!("无法创建数据目录 {}：{x}", dir.display()))?;
        let key_file = dir.join("secret.key");
        let key = match std::fs::read(&key_file) {
            Ok(k) if k.len() == 32 => {
                let mut a = [0u8; 32];
                a.copy_from_slice(&k);
                a
            }
            _ => {
                let mut a = [0u8; 32];
                getrandom::fill(&mut a).map_err(|x| x.to_string())?;
                write_private(&key_file, &a)?;
                a
            }
        };
        let conn = Connection::open(dir.join("lemon-tvs.sqlite")).map_err(e)?;
        conn.busy_timeout(std::time::Duration::from_secs(5)).map_err(e)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS resources(id TEXT PRIMARY KEY,title TEXT NOT NULL,note TEXT NOT NULL,url TEXT NOT NULL,password TEXT NOT NULL DEFAULT '',provider TEXT NOT NULL,share_id TEXT NOT NULL,source TEXT NOT NULL,source_url TEXT NOT NULL DEFAULT '',discovered_at TEXT NOT NULL,updated_at TEXT NOT NULL,health_status TEXT NOT NULL DEFAULT 'UNKNOWN',health_checked_at TEXT,UNIQUE(provider,share_id));
            CREATE INDEX IF NOT EXISTS idx_resources_updated ON resources(updated_at DESC);
            CREATE TABLE IF NOT EXISTS channels(id TEXT PRIMARY KEY,name TEXT NOT NULL,enabled INTEGER NOT NULL DEFAULT 1,last_synced TEXT,last_error TEXT,resource_count INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS searches(keyword TEXT PRIMARY KEY,count INTEGER NOT NULL DEFAULT 1,last_searched TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS deliveries(id TEXT PRIMARY KEY,resource_id TEXT NOT NULL,status TEXT NOT NULL,url TEXT,password TEXT,message TEXT,created_at TEXT NOT NULL);",
        )
        .map_err(e)?;
        // 2026-12：下载类资源（磁力 / ED2K）的大小与做种人数
        for col in ["size TEXT NOT NULL DEFAULT ''", "seeders INTEGER", "leechers INTEGER"] {
            let name = col.split(' ').next().unwrap();
            let has: bool = conn
                .prepare("SELECT 1 FROM pragma_table_info('resources') WHERE name=?1")
                .and_then(|mut st| st.exists(params![name]))
                .unwrap_or(false);
            if !has {
                conn.execute(&format!("ALTER TABLE resources ADD COLUMN {col}"), []).map_err(e)?;
            }
        }
        let db = Db { conn: Mutex::new(conn), key };
        // 2026-12：默认频道从 8 个扩到 100 多个，老用户升级时补上新增的（用户删过的不会再加回来：只补一次）
        if db.get_setting("initialized").is_some() && db.get_setting("channels_v2").is_none() {
            {
                let c = db.conn.lock().unwrap();
                for id in DEFAULT_CHANNELS {
                    let _ = c.execute("INSERT OR IGNORE INTO channels(id,name) VALUES(?1,?1)", params![id]);
                }
            }
            db.set_setting("channels_v2", &Value::Bool(true))?;
        }
        // 2026-12：按实测去掉已死、停更、只发广告的默认频道，补上新的（只做一次）
        if db.get_setting("initialized").is_some() && db.get_setting("channels_v3").is_none() {
            {
                let c = db.conn.lock().unwrap();
                for id in ["CBduanju", "Channel_Shares_115", "Lsp115", "MCPH02", "PikPak_Share_Channel", "Q66Share", "a123fxme", "baidyunpan", "cilidianying", "ciliziyuanku", "dianying4k", "gimy100", "gimy115iso", "gokuapan", "movielover8888_film3", "pxyunpanxunlei", "regeng115", "regeng123", "taoxgzy", "tianyifc", "ucwpzy", "wp123zy", "xxzlzn", "yingshifenxiang123", "yunpan189", "yunpanNB", "yunpanquark", "yunpans", "zdqxm"] {
                    let _ = c.execute("DELETE FROM channels WHERE id=?1", params![id]);
                }
                for id in DEFAULT_CHANNELS {
                    let _ = c.execute("INSERT OR IGNORE INTO channels(id,name) VALUES(?1,?1)", params![id]);
                }
            }
            db.set_setting("channels_v3", &Value::Bool(true))?;
        }
        if db.get_setting("initialized").is_none() {
            {
                let c = db.conn.lock().unwrap();
                for id in DEFAULT_CHANNELS {
                    c.execute("INSERT OR IGNORE INTO channels(id,name) VALUES(?1,?1)", params![id]).map_err(e)?;
                }
            }
            db.set_setting("initialized", &Value::Bool(true))?;
            db.set_setting("channels_v2", &Value::Bool(true))?;
            db.set_setting("channels_v3", &Value::Bool(true))?;
        }
        Ok(db)
    }

    /// 进程启动时调用：上次没确认结果的转存不会自动重新提交
    pub fn mark_interrupted_deliveries(&self) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute(
            "UPDATE deliveries SET status='PENDING',message='程序上次退出时任务尚未确认结果，请到网盘里查看；为避免重复转存，不会自动重新提交。' WHERE status='RUNNING' AND created_at < ?1",
            params![now_iso_minus_secs(150)],
        );
    }

    // ---------- 设置 ----------
    pub fn get_setting(&self, key: &str) -> Option<Value> {
        let c = self.conn.lock().unwrap();
        let s: Option<String> =
            c.query_row("SELECT value FROM settings WHERE key=?1", params![key], |r| r.get(0)).optional().ok().flatten();
        s.and_then(|s| serde_json::from_str(&s).ok())
    }
    pub fn set_setting(&self, key: &str, value: &Value) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO settings VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value.to_string()],
        )
        .map_err(e)?;
        Ok(())
    }
    pub fn delete_setting(&self, key: &str) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute("DELETE FROM settings WHERE key=?1", params![key]);
    }

    pub fn set_secret(&self, name: &str, value: &str) -> Result<(), String> {
        if value.is_empty() {
            self.delete_setting(&format!("secret:{name}"));
            return Ok(());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key).map_err(|x| x.to_string())?;
        let mut iv = [0u8; 12];
        getrandom::fill(&mut iv).map_err(|x| x.to_string())?;
        let body = cipher.encrypt(Nonce::from_slice(&iv), value.as_bytes()).map_err(|_| "加密失败".to_string())?;
        let mut all = iv.to_vec();
        all.extend(body);
        self.set_setting(&format!("secret:{name}"), &Value::String(base64::engine::general_purpose::STANDARD.encode(all)))
    }
    pub fn get_secret(&self, name: &str) -> String {
        let Some(Value::String(s)) = self.get_setting(&format!("secret:{name}")) else { return String::new() };
        let Ok(b) = base64::engine::general_purpose::STANDARD.decode(s) else { return String::new() };
        if b.len() < 13 {
            return String::new();
        }
        let Ok(cipher) = Aes256Gcm::new_from_slice(&self.key) else { return String::new() };
        cipher.decrypt(Nonce::from_slice(&b[..12]), &b[12..]).ok().and_then(|v| String::from_utf8(v).ok()).unwrap_or_default()
    }

    // ---------- 频道 ----------
    pub fn channels(&self, enabled_only: bool) -> Vec<Channel> {
        let c = self.conn.lock().unwrap();
        let sql = if enabled_only {
            "SELECT * FROM channels WHERE enabled=1 ORDER BY id COLLATE NOCASE"
        } else {
            "SELECT * FROM channels ORDER BY id COLLATE NOCASE"
        };
        let mut st = c.prepare(sql).unwrap();
        st.query_map([], |r| {
            Ok(Channel {
                id: r.get("id")?,
                name: r.get("name")?,
                enabled: r.get::<_, i64>("enabled")? != 0,
                last_synced: r.get("last_synced")?,
                last_error: r.get("last_error")?,
                resource_count: r.get("resource_count")?,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }
    pub fn add_channel(&self, id: &str, name: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO channels(id,name,enabled) VALUES(?1,?2,1) ON CONFLICT(id) DO UPDATE SET name=excluded.name,enabled=1",
            params![id, name],
        )
        .map_err(e)?;
        Ok(())
    }
    pub fn remove_channel(&self, id: &str) -> Result<bool, String> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute("DELETE FROM channels WHERE id=?1 COLLATE NOCASE", params![id]).map_err(e)? > 0)
    }
    pub fn set_channel_enabled(&self, id: &str, enabled: bool) -> Result<bool, String> {
        let c = self.conn.lock().unwrap();
        Ok(c.execute("UPDATE channels SET enabled=?2 WHERE id=?1 COLLATE NOCASE", params![id, enabled as i64]).map_err(e)? > 0)
    }
    pub fn channel_ok(&self, id: &str) {
        let c = self.conn.lock().unwrap();
        let src = format!("tg:{id}");
        let _ = c.execute(
            "UPDATE channels SET last_synced=?1,last_error=NULL,resource_count=(SELECT COUNT(*) FROM resources WHERE source=?2) WHERE id=?3",
            params![now_iso(), src, id],
        );
    }
    pub fn channel_error(&self, id: &str, msg: &str) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute("UPDATE channels SET last_error=?1 WHERE id=?2", params![msg, id]);
    }

    // ---------- 资源 ----------
    pub fn save_candidates(&self, list: &[Candidate]) -> Vec<Resource> {
        let mut c = self.conn.lock().unwrap();
        let tx = match c.transaction() {
            Ok(t) => t,
            Err(_) => return vec![],
        };
        let mut ids = Vec::with_capacity(list.len());
        for x in list {
            let id = resource_id(&x.provider, &x.share_id);
            let _ = tx.execute(
                "INSERT INTO resources(id,title,note,url,password,provider,share_id,source,source_url,discovered_at,updated_at,size)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10,?11)
                 ON CONFLICT(provider,share_id) DO UPDATE SET title=excluded.title,note=excluded.note,source=excluded.source,
                   source_url=excluded.source_url,
                   size=CASE WHEN excluded.size<>'' THEN excluded.size ELSE resources.size END,
                   password=CASE WHEN excluded.password<>'' THEN excluded.password ELSE resources.password END,
                   updated_at=CASE WHEN excluded.note<>resources.note OR excluded.url<>resources.url THEN excluded.updated_at ELSE resources.updated_at END,
                   url=excluded.url",
                params![id, x.title, x.note, x.url, x.password, x.provider, x.share_id, x.source, x.source_url, x.discovered_at, x.size],
            );
            ids.push(id);
        }
        let _ = tx.commit();
        drop(c);
        ids.iter().filter_map(|id| self.resource(id)).collect()
    }

    pub fn resource(&self, id: &str) -> Option<Resource> {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT * FROM resources WHERE id=?1", params![id], row_resource).optional().ok().flatten()
    }

    /// 本地索引搜索：每个词都要命中标题或说明；已确认失效的不返回
    pub fn search_local(&self, q: &str, limit: usize) -> Vec<Resource> {
        let terms: Vec<&str> = q.split_whitespace().take(8).collect();
        let mut sql = String::from("SELECT * FROM resources WHERE health_status NOT IN ('INVALID','LOCKED')");
        let mut values: Vec<String> = vec![];
        for t in &terms {
            sql.push_str(" AND (title LIKE ? ESCAPE '\\' OR note LIKE ? ESCAPE '\\')");
            let esc = t.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            let v = format!("%{esc}%");
            values.push(v.clone());
            values.push(v);
        }
        sql.push_str(" ORDER BY updated_at DESC LIMIT ?");
        values.push(limit.to_string());
        let c = self.conn.lock().unwrap();
        let mut st = match c.prepare(&sql) {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        st.query_map(rusqlite::params_from_iter(values.iter()), row_resource)
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn set_health(&self, id: &str, status: &str) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute(
            "UPDATE resources SET health_status=?1,health_checked_at=?2 WHERE id=?3",
            params![status, now_iso(), id],
        );
    }

    /// 写回磁力的做种人数和据此得出的状态
    pub fn set_swarm(&self, id: &str, status: &str, seeders: i64, leechers: i64) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute(
            "UPDATE resources SET health_status=?1,health_checked_at=?2,seeders=?3,leechers=?4 WHERE id=?5",
            params![status, now_iso(), seeders, leechers, id],
        );
    }

    pub fn index_stats(&self) -> Value {
        let c = self.conn.lock().unwrap();
        let total: i64 = c.query_row("SELECT COUNT(*) FROM resources", [], |r| r.get(0)).unwrap_or(0);
        let mut st = c.prepare("SELECT provider,COUNT(*) FROM resources GROUP BY provider ORDER BY 2 DESC").unwrap();
        let by: Vec<Value> = st
            .query_map([], |r| Ok(serde_json::json!({"provider": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?})))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        serde_json::json!({"total": total, "by_provider": by})
    }

    pub fn clear_index(&self) -> Result<i64, String> {
        let c = self.conn.lock().unwrap();
        let n = c.execute("DELETE FROM resources", []).map_err(e)?;
        let _ = c.execute("UPDATE channels SET resource_count=0", []);
        Ok(n as i64)
    }

    // ---------- 搜索历史 ----------
    pub fn record_search(&self, q: &str) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute(
            "INSERT INTO searches VALUES(?1,1,?2) ON CONFLICT(keyword) DO UPDATE SET count=count+1,last_searched=excluded.last_searched",
            params![q, now_iso()],
        );
    }
    pub fn history(&self, limit: usize) -> Vec<Value> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT keyword,count,last_searched FROM searches ORDER BY last_searched DESC LIMIT ?1").unwrap();
        st.query_map(params![limit as i64], |r| {
            Ok(serde_json::json!({"keyword": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)?, "last_searched": r.get::<_, String>(2)?}))
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }
    pub fn clear_history(&self, keyword: Option<&str>) {
        let c = self.conn.lock().unwrap();
        let _ = match keyword {
            Some(k) => c.execute("DELETE FROM searches WHERE keyword=?1", params![k]),
            None => c.execute("DELETE FROM searches", []),
        };
    }

    // ---------- 转存记录 ----------
    pub fn delivery(&self, id: &str) -> Option<Delivery> {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT * FROM deliveries WHERE id=?1", params![id], row_delivery).optional().ok().flatten()
    }
    /// 同一资源最近一次可复用的转存（成功 / 进行中 / 结果不确定）
    pub fn latest_delivery(&self, resource_id: &str) -> Option<Delivery> {
        let c = self.conn.lock().unwrap();
        c.query_row(
            "SELECT * FROM deliveries WHERE resource_id=?1 AND status IN ('READY','RUNNING','PENDING') ORDER BY created_at DESC LIMIT 1",
            params![resource_id],
            row_delivery,
        )
        .optional()
        .ok()
        .flatten()
    }
    pub fn insert_delivery(&self, d: &Delivery) -> Result<(), String> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO deliveries(id,resource_id,status,url,password,message,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![d.id, d.resource_id, d.status, d.url, d.password, d.message, d.created_at],
        )
        .map_err(e)?;
        Ok(())
    }
    pub fn finish_delivery(&self, id: &str, status: &str, url: Option<&str>, password: Option<&str>, message: &str) {
        let c = self.conn.lock().unwrap();
        let _ = c.execute(
            "UPDATE deliveries SET status=?2,url=?3,password=?4,message=?5 WHERE id=?1",
            params![id, status, url, password, message],
        );
    }
    pub fn deliveries(&self, limit: usize) -> Vec<Delivery> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT * FROM deliveries ORDER BY created_at DESC LIMIT ?1").unwrap();
        st.query_map(params![limit as i64], row_delivery).unwrap().filter_map(Result::ok).collect()
    }
}

fn now_iso_minus_secs(s: i64) -> String {
    let t = time::OffsetDateTime::now_utc() - time::Duration::seconds(s);
    crate::util::fmt_iso(t)
}

fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path).map_err(|x| x.to_string())?;
        f.write_all(data).map_err(|x| x.to_string())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, data).map_err(|x| x.to_string())
    }
}
