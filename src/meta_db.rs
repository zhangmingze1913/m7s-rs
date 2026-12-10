//! Optional SQLite metadata store for streams/rooms.
#![allow(clippy::items_after_test_module)]

use rusqlite::{Connection, params};

pub type StreamRow = (String, String, String, u64, u64);
pub type RoomRow = (String, String, u64, bool);
/// id, stream_path, file_path, type, start_ms, end_ms, size
pub type RecordRow = (i64, String, String, String, u64, u64, u64);
pub type AlarmRow = (i64, u64, String, String, String, String);
pub type ProxyRow = (String, String);

pub type AlarmRuleRow = (i64, String, String, f64, i64, String);
pub type TenantRow = (String, String, i64, i64, i64);
pub struct MetaDb {
    conn: std::sync::Mutex<Connection>,
}

impl MetaDb {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        migrate(&conn)?;
        Ok(Self {
            conn: std::sync::Mutex::new(conn),
        })
    }
    pub fn schema_version(&self) -> i64 {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap_or(0)
    }

    pub fn upsert_stream(
        &self,
        key: &str,
        app: &str,
        name: &str,
        bytes: u64,
        subscribers: u64,
    ) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_streams(key,app,name,bytes,subscribers) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(key) DO UPDATE SET bytes=?4, subscribers=?5",
            params![key, app, name, bytes as i64, subscribers as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_streams(&self) -> Result<Vec<StreamRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT key,app,name,bytes,subscribers FROM m7s_streams ORDER BY key")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? as u64,
                    r.get::<_, i64>(4)? as u64,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn upsert_room(
        &self,
        name: &str,
        title: &str,
        created: u64,
        closed: bool,
    ) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_rooms(name,title,created,closed) VALUES(?1,?2,?3,?4)
             ON CONFLICT(name) DO UPDATE SET title=?2, closed=?4",
            params![name, title, created as i64, i64::from(closed)],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_rooms(&self) -> Result<Vec<RoomRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT name,title,created,closed FROM m7s_rooms ORDER BY name")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? as u64,
                    r.get::<_, i64>(3)? != 0,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }
}

static GLOBAL: std::sync::OnceLock<Option<std::sync::Arc<MetaDb>>> = std::sync::OnceLock::new();

/// Open `M7S_META_DB` once; `None` when unset or open fails.
pub fn global() -> Option<&'static std::sync::Arc<MetaDb>> {
    GLOBAL
        .get_or_init(|| {
            let path = std::env::var("M7S_META_DB").ok()?;
            MetaDb::open(std::path::Path::new(&path))
                .ok()
                .map(std::sync::Arc::new)
        })
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_migrates_and_is_idempotent() {
        let path = std::env::temp_dir().join(format!("m7s-migrate-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = MetaDb::open(&path).unwrap();
        assert_eq!(db.schema_version(), 12);
        drop(db);
        let db = MetaDb::open(&path).unwrap();
        assert_eq!(db.schema_version(), 12);
        db.upsert_stream("live/m", "live", "m", 1, 1).unwrap();
        assert_eq!(db.list_streams().unwrap().len(), 1);
        db.upsert_onvif_status("http://cam", "online", 42).unwrap();
        assert_eq!(
            db.list_onvif_status().unwrap(),
            vec![("http://cam".to_string(), "online".to_string(), 42)]
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn sqlite_roundtrip() {
        let path = std::env::temp_dir().join(format!("m7s-meta-{}.db", std::process::id()));
        let db = MetaDb::open(&path).unwrap();
        db.upsert_stream("live/a", "live", "a", 100, 2).unwrap();
        db.upsert_stream("live/a", "live", "a", 200, 3).unwrap();
        let streams = db.list_streams().unwrap();
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].3, 200);
        assert_eq!(streams[0].4, 3);
        db.upsert_room("r", "Title", 1, false).unwrap();
        db.upsert_room("r", "Title", 1, true).unwrap();
        let rooms = db.list_rooms().unwrap();
        assert_eq!(rooms.len(), 1);
        assert!(rooms[0].3);
        let _ = std::fs::remove_file(path);
    }
}

fn migrate(conn: &Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if version < 1 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_streams (
                key TEXT PRIMARY KEY, app TEXT NOT NULL, name TEXT NOT NULL,
                bytes INTEGER NOT NULL DEFAULT 0, subscribers INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS m7s_rooms (
                name TEXT PRIMARY KEY, title TEXT NOT NULL, created INTEGER NOT NULL,
                closed INTEGER NOT NULL DEFAULT 0
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 1)
            .map_err(|e| e.to_string())?;
    }
    if version < 2 {
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_m7s_streams_subscribers
                 ON m7s_streams(subscribers);
             CREATE INDEX IF NOT EXISTS idx_m7s_rooms_closed
                 ON m7s_rooms(closed);",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 2)
            .map_err(|e| e.to_string())?;
    }
    if version < 3 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_kv (
                 key TEXT PRIMARY KEY, value TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 3)
            .map_err(|e| e.to_string())?;
    }
    if version < 4 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_records (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 stream_path TEXT NOT NULL,
                 file_path TEXT NOT NULL,
                 type TEXT NOT NULL,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL,
                 size INTEGER NOT NULL DEFAULT 0
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 4)
            .map_err(|e| e.to_string())?;
    }
    if version < 5 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_alarms (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 time_ms INTEGER NOT NULL,
                 code TEXT NOT NULL,
                 severity TEXT NOT NULL,
                 message TEXT NOT NULL,
                 stream TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 5)
            .map_err(|e| e.to_string())?;
    }
    if version < 6 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_proxies (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 url TEXT NOT NULL,
                 stream TEXT NOT NULL,
                 created_ms INTEGER NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 6)
            .map_err(|e| e.to_string())?;
    }
    if version < 7 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_onvif_devices (
                 endpoint TEXT PRIMARY KEY,
                 user TEXT NOT NULL DEFAULT '',
                 password TEXT NOT NULL DEFAULT ''
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 7)
            .map_err(|e| e.to_string())?;
    }
    if version < 8 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_push_proxies (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 url TEXT NOT NULL,
                 stream TEXT NOT NULL,
                 created_ms INTEGER NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 8)
            .map_err(|e| e.to_string())?;
    }
    if version < 9 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_alarm_rules (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 stream TEXT NOT NULL,
                 metric TEXT NOT NULL,
                 threshold REAL NOT NULL,
                 duration_secs INTEGER NOT NULL,
                 severity TEXT NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 9)
            .map_err(|e| e.to_string())?;
    }
    if version < 10 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_tenants (
                 name TEXT PRIMARY KEY,
                 token TEXT NOT NULL,
                 max_streams INTEGER NOT NULL,
                 max_viewers INTEGER NOT NULL,
                 created INTEGER NOT NULL
             );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 10)
            .map_err(|e| e.to_string())?;
    }
    if version < 11 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_aliases (
                alias TEXT PRIMARY KEY,
                stream_path TEXT NOT NULL
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 11)
            .map_err(|e| e.to_string())?;
    }
    if version < 12 {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS m7s_onvif_status (
                endpoint TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                last_seen INTEGER NOT NULL,
                updated INTEGER NOT NULL
            );",
        )
        .map_err(|e| e.to_string())?;
        conn.pragma_update(None, "user_version", 12)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl MetaDb {
    pub fn insert_record(
        &self,
        stream_path: &str,
        file_path: &str,
        kind: &str,
        start_ms: u64,
        end_ms: u64,
        size: u64,
    ) -> Result<i64, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_records(stream_path,file_path,type,start_ms,end_ms,size)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                stream_path,
                file_path,
                kind,
                start_ms as i64,
                end_ms as i64,
                size as i64
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(c.last_insert_rowid())
    }

    pub fn list_records(&self) -> Result<Vec<RecordRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT id,stream_path,file_path,type,start_ms,end_ms,size FROM m7s_records ORDER BY id DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)? as u64,
                    r.get::<_, i64>(5)? as u64,
                    r.get::<_, i64>(6)? as u64,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn delete_record(&self, id: i64) -> Result<Option<String>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let path: Option<String> = c
            .query_row("SELECT file_path FROM m7s_records WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .ok();
        c.execute("DELETE FROM m7s_records WHERE id=?1", [id])
            .map_err(|e| e.to_string())?;
        Ok(path)
    }
    pub fn get_record(&self, id: i64) -> Result<Option<RecordRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let row = c
            .query_row(
                "SELECT id,stream_path,file_path,type,start_ms,end_ms,size FROM m7s_records WHERE id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)? as u64,
                        r.get::<_, i64>(5)? as u64,
                        r.get::<_, i64>(6)? as u64,
                    ))
                },
            )
            .ok();
        Ok(row)
    }

    pub fn insert_alarm(
        &self,
        time_ms: u64,
        code: &str,
        severity: &str,
        message: &str,
        stream: &str,
    ) -> Result<i64, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_alarms(time_ms,code,severity,message,stream) VALUES(?1,?2,?3,?4,?5)",
            params![time_ms as i64, code, severity, message, stream],
        )
        .map_err(|e| e.to_string())?;
        Ok(c.last_insert_rowid())
    }

    pub fn list_alarms(&self) -> Result<Vec<AlarmRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT id,time_ms,code,severity,message,stream FROM m7s_alarms ORDER BY id DESC LIMIT 10000")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn clear_alarms(&self) -> Result<usize, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let n = c
            .execute("DELETE FROM m7s_alarms", [])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn insert_alarm_rule(
        &self,
        stream: &str,
        metric: &str,
        threshold: f64,
        duration_secs: u64,
        severity: &str,
    ) -> Result<i64, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_alarm_rules(stream,metric,threshold,duration_secs,severity) VALUES(?1,?2,?3,?4,?5)",
            params![stream, metric, threshold, duration_secs as i64, severity],
        )
        .map_err(|e| e.to_string())?;
        Ok(c.last_insert_rowid())
    }

    pub fn list_alarm_rules(&self) -> Result<Vec<AlarmRuleRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT id,stream,metric,threshold,duration_secs,severity FROM m7s_alarm_rules ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn delete_alarm_rule(&self, id: i64) -> Result<usize, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let n = c
            .execute("DELETE FROM m7s_alarm_rules WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn upsert_tenant(
        &self,
        name: &str,
        token: &str,
        max_streams: usize,
        max_viewers: usize,
        created: u64,
    ) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT OR REPLACE INTO m7s_tenants(name,token,max_streams,max_viewers,created) VALUES(?1,?2,?3,?4,?5)",
            params![name, token, max_streams as i64, max_viewers as i64, created as i64],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_tenant(&self, name: &str) -> Result<usize, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let n = c
            .execute("DELETE FROM m7s_tenants WHERE name=?1", params![name])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn list_tenants(&self) -> Result<Vec<TenantRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare(
                "SELECT name,token,max_streams,max_viewers,created FROM m7s_tenants ORDER BY name",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_alias(&self, alias: &str, stream_path: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_aliases(alias,stream_path) VALUES(?1,?2)
             ON CONFLICT(alias) DO UPDATE SET stream_path=excluded.stream_path",
            params![alias, stream_path],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_alias(&self, alias: &str) -> Result<usize, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let n = c
            .execute("DELETE FROM m7s_aliases WHERE alias=?1", params![alias])
            .map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn list_aliases(&self) -> Result<Vec<(String, String)>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT stream_path,alias FROM m7s_aliases ORDER BY alias")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_proxy(&self, url: &str, stream: &str) -> Result<i64, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_proxies(url,stream,created_ms) VALUES(?1,?2,?3)",
            params![url, stream, crate::time::now_ms()],
        )
        .map_err(|e| e.to_string())?;
        Ok(c.last_insert_rowid())
    }

    pub fn list_proxies(&self) -> Result<Vec<ProxyRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT url,stream FROM m7s_proxies ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn delete_proxy(&self, stream: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute("DELETE FROM m7s_proxies WHERE stream=?1", [stream])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_onvif(&self, endpoint: &str, user: &str, password: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_onvif_devices(endpoint,user,password) VALUES(?1,?2,?3)
             ON CONFLICT(endpoint) DO UPDATE SET user=?2, password=?3",
            params![endpoint, user, password],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_onvif(&self) -> Result<Vec<(String, String, String)>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT endpoint,user,password FROM m7s_onvif_devices ORDER BY endpoint")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn delete_onvif(&self, endpoint: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "DELETE FROM m7s_onvif_devices WHERE endpoint=?1",
            [endpoint],
        )
        .map_err(|e| e.to_string())?;
        c.execute("DELETE FROM m7s_onvif_status WHERE endpoint=?1", [endpoint])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_onvif_status(
        &self,
        endpoint: &str,
        status: &str,
        last_seen: u64,
    ) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_onvif_status(endpoint,status,last_seen,updated) VALUES(?1,?2,?3,?4)
             ON CONFLICT(endpoint) DO UPDATE SET status=?2, last_seen=?3, updated=?4",
            params![endpoint, status, last_seen as i64, crate::time::now_ms()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_onvif_status(&self) -> Result<Vec<(String, String, u64)>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT endpoint,status,last_seen FROM m7s_onvif_status ORDER BY endpoint")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? as u64,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn insert_push_proxy(&self, url: &str, stream: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_push_proxies(url,stream,created_ms) VALUES(?1,?2,?3)",
            params![url, stream, crate::time::now_ms()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_push_proxies(&self) -> Result<Vec<ProxyRow>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT url,stream FROM m7s_push_proxies ORDER BY id")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn delete_push_proxy(&self, stream: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute("DELETE FROM m7s_push_proxies WHERE stream=?1", [stream])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

impl m7s_sdk::MetaStore for MetaDb {
    fn put(&self, key: &str, value: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute(
            "INSERT INTO m7s_kv(key,value) VALUES(?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = c
            .prepare("SELECT value FROM m7s_kv WHERE key=?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![key]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            Ok(Some(row.get(0).map_err(|e| e.to_string())?))
        } else {
            Ok(None)
        }
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        let c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        c.execute("DELETE FROM m7s_kv WHERE key=?1", params![key])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}
