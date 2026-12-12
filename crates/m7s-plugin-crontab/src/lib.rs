//! Recording plans (Monibuca v5 `plugin/crontab` subset).
//!
//! A plan is 168 bits: 7 weekdays × 24 hours, local time, `1` = record.
//! Plans are attached to stream paths; a scheduler ticks every 30 s and calls
//! the registered recorder when the current hour is enabled.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub struct Every {
    period: Duration,
    last: Instant,
}

impl Every {
    pub fn new(secs: u64) -> Self {
        Self {
            period: Duration::from_secs(secs.max(1)),
            last: Instant::now(),
        }
    }
    pub fn due(&mut self) -> bool {
        if self.last.elapsed() >= self.period {
            self.last = Instant::now();
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub id: u64,
    pub name: String,
    pub plan: String,
    pub enable: bool,
    pub created: i64,
    pub updated: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanStream {
    pub id: u64,
    pub plan_id: u64,
    pub stream_path: String,
    pub record_type: String,
    pub file_path: String,
    pub enable: bool,
}

/// Host recorder used by the plan scheduler.
pub trait Recorder: Send + Sync {
    fn start(&self, stream_path: &str, record_type: &str, file_path: &str) -> Option<u64>;
    fn stop(&self, id: u64) -> bool;
}

fn recorder() -> &'static Mutex<Option<Arc<dyn Recorder>>> {
    static REC: OnceLock<Mutex<Option<Arc<dyn Recorder>>>> = OnceLock::new();
    REC.get_or_init(|| Mutex::new(None))
}

pub fn set_recorder(rec: Arc<dyn Recorder>) {
    *recorder().lock().unwrap_or_else(|e| e.into_inner()) = Some(rec);
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    plans: HashMap<u64, Plan>,
    streams: HashMap<u64, PlanStream>,
    next_plan: u64,
    next_stream: u64,
}

fn store_path() -> std::path::PathBuf {
    if let Ok(value) = std::env::var("M7S_CRONTAB_FILE") {
        return std::path::PathBuf::from(value);
    }
    #[cfg(test)]
    {
        std::env::temp_dir().join(format!("m7s-crontab-{}.json", std::process::id()))
    }
    #[cfg(not(test))]
    {
        std::path::PathBuf::from("data/record_plans.json")
    }
}

/// Persist plans/streams to JSON next to the data directory.
pub fn persist() {
    let store = store().lock().unwrap_or_else(|e| e.into_inner());
    let path = store_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&*store) {
        let _ = std::fs::write(path, text);
    }
}

/// Restore plans/streams written by `persist`.
pub fn restore() {
    let Ok(text) = std::fs::read_to_string(store_path()) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<Store>(&text) else {
        log::warn!("invalid crontab plan file");
        return;
    };
    let mut store = store().lock().unwrap_or_else(|e| e.into_inner());
    for (id, plan) in saved.plans {
        store.plans.entry(id).or_insert(plan);
    }
    for (id, stream) in saved.streams {
        store.streams.entry(id).or_insert(stream);
    }
    store.next_plan = store.next_plan.max(saved.next_plan);
    store.next_stream = store.next_stream.max(saved.next_stream);
}
fn store() -> &'static Mutex<Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Validate and normalize a 168-bit plan string.
pub fn normalize_plan(plan: &str) -> Result<String, String> {
    let plan = plan.trim();
    if plan.len() != 168 {
        return Err("plan must be 168 characters (7 days × 24 hours)".to_string());
    }
    if !plan.chars().all(|c| c == '0' || c == '1') {
        return Err("plan may only contain 0/1".to_string());
    }
    Ok(plan.to_string())
}

/// Bit for the current local weekday/hour.
pub fn active_now(plan: &str, weekday: u32, hour: u32) -> bool {
    let index = (weekday as usize % 7) * 24 + (hour as usize % 24);
    plan.as_bytes().get(index) == Some(&b'1')
}

pub fn add_plan(name: &str, plan: &str, enable: bool) -> Result<Value, String> {
    let plan = normalize_plan(plan)?;
    if name.trim().is_empty() {
        return Err("name is required".to_string());
    }
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    if s.plans.values().any(|p| p.name == name) {
        return Err("plan name already exists".to_string());
    }
    s.next_plan += 1;
    let id = s.next_plan;
    let p = Plan {
        id,
        name: name.to_string(),
        plan,
        enable,
        created: now_ms(),
        updated: now_ms(),
    };
    s.plans.insert(id, p.clone());
    drop(s);
    persist();
    Ok(serde_json::to_value(p).unwrap_or_default())
}

pub fn list_plans(page: u64, size: u64) -> Value {
    let s = store().lock().unwrap_or_else(|e| e.into_inner());
    let mut plans: Vec<&Plan> = s.plans.values().collect();
    plans.sort_by_key(|p| p.id);
    let total = plans.len();
    let size = size.max(1) as usize;
    let start = ((page.max(1) - 1) as usize * size).min(total);
    let data: Vec<Value> = plans[start..total.min(start + size)]
        .iter()
        .map(|p| serde_json::to_value(*p).unwrap_or_default())
        .collect();
    json!({"code":0,"data":data,"totalCount":total,"pageNum":page.max(1),"pageSize":size})
}

pub fn update_plan(
    id: u64,
    name: Option<&str>,
    plan: Option<&str>,
    enable: Option<bool>,
) -> Result<Value, String> {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = s.plans.get_mut(&id) else {
        return Err("plan not found".to_string());
    };
    if let Some(name) = name {
        p.name = name.to_string();
    }
    if let Some(plan) = plan {
        p.plan = normalize_plan(plan)?;
    }
    if let Some(enable) = enable {
        p.enable = enable;
    }
    p.updated = now_ms();
    let value = serde_json::to_value(&*p).unwrap_or_default();
    drop(s);
    persist();
    Ok(value)
}

pub fn delete_plan(id: u64) -> bool {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let removed = s.plans.remove(&id).is_some();
    s.streams.retain(|_, v| v.plan_id != id);
    drop(s);
    persist();
    removed
}

pub fn add_stream(
    plan_id: u64,
    stream_path: &str,
    record_type: &str,
    file_path: &str,
    enable: bool,
) -> Result<Value, String> {
    if !matches!(record_type, "mp4" | "fmp4" | "flv" | "hls") {
        return Err("record_type must be mp4, fmp4, flv or hls".to_string());
    }
    if !stream_path.contains('/') {
        return Err("stream_path must be app/name".to_string());
    }
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    if !s.plans.contains_key(&plan_id) {
        return Err("plan not found".to_string());
    }
    s.next_stream += 1;
    let id = s.next_stream;
    let ps = PlanStream {
        id,
        plan_id,
        stream_path: stream_path.to_string(),
        record_type: record_type.to_string(),
        file_path: file_path.to_string(),
        enable,
    };
    s.streams.insert(id, ps.clone());
    drop(s);
    persist();
    Ok(serde_json::to_value(ps).unwrap_or_default())
}

pub fn list_streams() -> Value {
    let s = store().lock().unwrap_or_else(|e| e.into_inner());
    let mut data: Vec<&PlanStream> = s.streams.values().collect();
    data.sort_by_key(|p| p.id);
    json!({"code":0,"data":data})
}

pub fn delete_stream(id: u64) -> bool {
    let removed = store()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .streams
        .remove(&id)
        .is_some();
    persist();
    removed
}

/// Update a plan-stream binding in place.
pub fn update_stream(
    id: u64,
    plan_id: Option<u64>,
    stream_path: Option<&str>,
    record_type: Option<&str>,
    file_path: Option<&str>,
    enable: Option<bool>,
) -> Result<Value, String> {
    if let Some(record_type) = record_type
        && !matches!(record_type, "mp4" | "fmp4" | "flv" | "hls")
    {
        return Err("record_type must be mp4, fmp4, flv or hls".to_string());
    }
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(plan_id) = plan_id
        && !s.plans.contains_key(&plan_id)
    {
        return Err("plan not found".to_string());
    }
    let Some(ps) = s.streams.get_mut(&id) else {
        return Err("plan stream not found".to_string());
    };
    if let Some(plan_id) = plan_id {
        ps.plan_id = plan_id;
    }
    if let Some(stream_path) = stream_path {
        if !stream_path.contains('/') {
            return Err("stream_path must be app/name".to_string());
        }
        ps.stream_path = stream_path.to_string();
    }
    if let Some(record_type) = record_type {
        ps.record_type = record_type.to_string();
    }
    if let Some(file_path) = file_path {
        ps.file_path = file_path.to_string();
    }
    if let Some(enable) = enable {
        ps.enable = enable;
    }
    let value = serde_json::to_value(&*ps).unwrap_or_default();
    drop(s);
    persist();
    Ok(value)
}

/// Delete a binding by `streamPath` + `recordType`.
pub fn delete_stream_by_path(stream_path: &str, record_type: &str) -> bool {
    let mut s = store().lock().unwrap_or_else(|e| e.into_inner());
    let id = s
        .streams
        .iter()
        .find(|(_, ps)| ps.stream_path == stream_path && ps.record_type == record_type)
        .map(|(id, _)| *id);
    let removed = id.is_some_and(|id| s.streams.remove(&id).is_some());
    drop(s);
    persist();
    removed
}

/// Validate a plan string and report the next enabled slot.
pub fn validate_plan(plan: &str) -> Result<Value, String> {
    let plan = normalize_plan(plan)?;
    let now = local_time::now();
    let weekday = now.weekday;
    let hour = now.hour;
    let mut next = None;
    for step in 0..168u32 {
        let slot = (weekday * 24 + hour + step) % 168;
        if plan.as_bytes().get(slot as usize) == Some(&b'1') {
            next = Some(step);
            break;
        }
    }
    Ok(json!({
        "valid": true,
        "length": plan.len(),
        "nextInHours": next,
        "activeNow": active_now(&plan, weekday, hour),
    }))
}
/// One scheduler decision: `(plan_stream_id, active)`.
fn decisions(now: local_time::LocalTime) -> Vec<(u64, bool, PlanStream)> {
    let s = store().lock().unwrap_or_else(|e| e.into_inner());
    s.streams
        .values()
        .filter(|ps| ps.enable)
        .filter_map(|ps| {
            let plan = s.plans.get(&ps.plan_id)?;
            if !plan.enable {
                return None;
            }
            Some((
                ps.id,
                active_now(&plan.plan, now.weekday, now.hour),
                ps.clone(),
            ))
        })
        .collect()
}

/// Small local-time helper.
mod local_time {
    #[derive(Clone, Copy)]
    pub struct LocalTime {
        pub weekday: u32,
        pub hour: u32,
    }
    pub fn now() -> LocalTime {
        let offset = std::env::var("M7S_TZ_OFFSET_MINUTES")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(480);
        let now = time::OffsetDateTime::now_utc() + time::Duration::minutes(offset);
        LocalTime {
            weekday: now.weekday().number_days_from_monday() as u32,
            hour: now.hour() as u32,
        }
    }
}

/// Scheduler loop; keeps at most one recording job per plan stream.
type RetryState = (u32, i64, String);
type RetryMap = Mutex<HashMap<u64, RetryState>>;

fn retries() -> &'static RetryMap {
    static RETRIES: std::sync::OnceLock<RetryMap> = std::sync::OnceLock::new();
    RETRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Record a failed recording start for observability/backoff.
pub fn record_retry(stream_id: u64, error: &str) {
    let mut map = retries().lock().unwrap_or_else(|e| e.into_inner());
    let entry = map.entry(stream_id).or_insert((0, 0, String::new()));
    entry.0 = entry.0.saturating_add(1);
    entry.1 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    entry.2 = error.to_string();
}

/// Clear retry state after a successful start.
pub fn clear_retry(stream_id: u64) {
    retries()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&stream_id);
}

/// Current retry counters.
pub fn retry_stats() -> serde_json::Value {
    let map = retries().lock().unwrap_or_else(|e| e.into_inner());
    let list: Vec<serde_json::Value> = map
        .iter()
        .map(|(id, (attempts, last, error))| {
            serde_json::json!({"streamId": id, "attempts": attempts, "lastAttempt": last, "error": error})
        })
        .collect();
    serde_json::json!({"code":0,"data":{"list":list,"count":list.len()}})
}

pub async fn scheduler_loop() {
    let mut tick = Every::new(30);
    let mut active: HashMap<u64, u64> = HashMap::new();
    loop {
        if tick.due() {
            let now = local_time::now();
            let plan = decisions(now);
            let rec = recorder().lock().unwrap_or_else(|e| e.into_inner()).clone();
            for (stream_id, should_record, ps) in plan {
                if should_record
                    && !active.contains_key(&stream_id)
                    && let Some(rec) = &rec
                    && let Some(job) = rec.start(&ps.stream_path, &ps.record_type, &ps.file_path)
                {
                    clear_retry(stream_id);
                    active.insert(stream_id, job);
                    log::info!("record plan start {} -> job {job}", ps.stream_path);
                } else if !should_record
                    && let (Some(job), Some(rec)) = (active.remove(&stream_id), &rec)
                {
                    rec.stop(job);
                    log::info!("record plan stop {} job {job}", ps.stream_path);
                } else if should_record && !active.contains_key(&stream_id) {
                    record_retry(stream_id, "start recording failed");
                    log::warn!("record plan start failed {}", ps.stream_path);
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_bits_and_validation() {
        assert!(normalize_plan(&"0".repeat(167)).is_err());
        let mut plan = "0".repeat(168);
        // Monday 12:00 => index 1*24+12
        plan.replace_range(36..37, "1");
        assert!(active_now(&plan, 1, 12));
        assert!(!active_now(&plan, 1, 13));
        assert!(!active_now(&plan, 2, 12));
    }

    #[test]
    fn add_and_list_plan() {
        let value = add_plan("test-plan", &"1".repeat(168), true).unwrap();
        assert!(value["id"].as_u64().unwrap() > 0);
        let listed = list_plans(1, 10);
        assert!(listed["totalCount"].as_u64().unwrap() >= 1);
        let id = value["id"].as_u64().unwrap();
        assert!(update_plan(id, None, None, Some(false)).is_ok());
        assert!(delete_plan(id));
    }

    #[test]
    fn persist_restore() {
        let path = std::env::temp_dir().join(format!("m7s_crontab_{}.json", std::process::id()));
        unsafe {
            std::env::set_var("M7S_CRONTAB_FILE", &path);
        }
        let value = add_plan("persist-plan", &"1".repeat(168), true).unwrap();
        let plan_id = value["id"].as_u64().unwrap();
        add_stream(plan_id, "live/persist", "mp4", "", true).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("persist-plan"));
        restore();
        let listed = list_plans(1, 100);
        assert!(
            listed["data"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["name"] == "persist-plan")
        );
        delete_plan(plan_id);
        unsafe {
            std::env::remove_var("M7S_CRONTAB_FILE");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn update_stream_and_validate_plan() {
        let plan = "1".repeat(168);
        let p = add_plan("apifox-update-plan", &plan, true).unwrap();
        let plan_id = p["id"].as_u64().unwrap();
        let ps = add_stream(plan_id, "live/apifox_a", "mp4", "", true).unwrap();
        let stream_id = ps["id"].as_u64().unwrap();
        let updated = update_stream(
            stream_id,
            None,
            Some("live/apifox_b"),
            Some("hls"),
            Some(""),
            Some(false),
        )
        .unwrap();
        assert_eq!(updated["stream_path"], "live/apifox_b");
        assert_eq!(updated["record_type"], "hls");
        let validated = validate_plan(&plan).unwrap();
        assert_eq!(validated["valid"], true);
        assert!(delete_stream_by_path("live/apifox_b", "hls"));
        delete_plan(plan_id);
    }

    #[test]
    fn retries_are_counted() {
        record_retry(77, "no stream");
        record_retry(77, "no stream");
        let stats = retry_stats();
        let entry = stats["data"]["list"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["streamId"] == 77)
            .unwrap();
        assert_eq!(entry["attempts"], 2);
        clear_retry(77);
        assert!(
            retry_stats()["data"]["list"]
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v["streamId"] != 77)
        );
    }

    #[test]
    fn stream_validation() {
        let plan = add_plan("stream-plan", &"0".repeat(168), true).unwrap();
        let plan_id = plan["id"].as_u64().unwrap();
        assert!(add_stream(plan_id, "live/cam", "mp4", "", true).is_ok());
        assert!(add_stream(plan_id, "bad", "mp4", "", true).is_err());
        assert!(add_stream(plan_id, "live/cam", "bogus", "", true).is_err());
        delete_plan(plan_id);
    }
}
