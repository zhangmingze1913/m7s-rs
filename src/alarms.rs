//! Persistent-in-process alarm store and arming state (Monibuca v5 alarm surface).

use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct Alarm {
    pub id: u64,
    pub time: u64,
    pub code: String,
    pub severity: String,
    pub message: String,
    pub stream: String,
}

static ALARMS: OnceLock<Mutex<Vec<Alarm>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static ARMED: AtomicBool = AtomicBool::new(true);
static STREAMS: OnceLock<std::sync::Arc<crate::stream::StreamManager>> = OnceLock::new();

fn store() -> &'static Mutex<Vec<Alarm>> {
    ALARMS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn arm(enabled: bool) {
    ARMED.store(enabled, Ordering::Relaxed);
}

pub fn armed() -> bool {
    ARMED.load(Ordering::Relaxed)
}

pub fn add(code: &str, severity: &str, message: &str, stream: &str) -> Option<Alarm> {
    if !armed() {
        return None;
    }
    let a = Alarm {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        time: crate::time::now_ms() as u64,
        code: code.to_string(),
        severity: severity.to_string(),
        message: message.to_string(),
        stream: stream.to_string(),
    };
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    list.push(a.clone());
    if let Some(db) = crate::meta_db::global() {
        let _ = db.insert_alarm(a.time, &a.code, &a.severity, &a.message, &a.stream);
    }
    if list.len() > 10_000 {
        let keep = list.len() - 10_000;
        list.drain(..keep);
    }
    crate::events::publish("alarm", &format!("{} {} {}", a.code, a.severity, a.stream));
    Some(a)
}

pub fn list() -> Vec<Alarm> {
    if let Some(db) = crate::meta_db::global() {
        if let Ok(rows) = db.list_alarms() {
            return rows
                .into_iter()
                .map(|(id, time, code, severity, message, stream)| Alarm {
                    id: id as u64,
                    time,
                    code,
                    severity,
                    message,
                    stream,
                })
                .collect();
        }
    }
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn clear() -> usize {
    if let Some(db) = crate::meta_db::global() {
        let _ = db.clear_alarms();
    }
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    let n = list.len();
    list.clear();
    n
}

#[derive(Debug, Clone, Serialize)]
pub struct AlarmRule {
    pub id: u64,
    pub stream: String,
    pub metric: String,
    pub threshold: f64,
    pub duration_secs: u64,
    pub severity: String,
}

struct RuleState {
    rule: AlarmRule,
    prev_bytes: u64,
    prev_time: u64,
    low_since: Option<u64>,
    triggered: bool,
}

static RULES: OnceLock<Mutex<Vec<RuleState>>> = OnceLock::new();
static NEXT_RULE_ID: AtomicU64 = AtomicU64::new(1);

fn rules() -> &'static Mutex<Vec<RuleState>> {
    RULES.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn list_rules() -> Vec<AlarmRule> {
    rules()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|s| s.rule.clone())
        .collect()
}

pub fn add_rule(
    stream: &str,
    metric: &str,
    threshold: f64,
    duration_secs: u64,
    severity: &str,
) -> AlarmRule {
    let mut rule = AlarmRule {
        id: NEXT_RULE_ID.fetch_add(1, Ordering::Relaxed),
        stream: stream.to_string(),
        metric: metric.to_string(),
        threshold,
        duration_secs: duration_secs.max(1),
        severity: severity.to_string(),
    };
    if let Some(db) = crate::meta_db::global() {
        if let Ok(id) =
            db.insert_alarm_rule(stream, metric, threshold, duration_secs.max(1), severity)
        {
            rule.id = id as u64;
        }
    }
    rules()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(RuleState {
            rule: rule.clone(),
            prev_bytes: 0,
            prev_time: 0,
            low_since: None,
            triggered: false,
        });
    rule
}

pub fn delete_rule(id: u64) -> bool {
    let mut list = rules().lock().unwrap_or_else(|e| e.into_inner());
    let before = list.len();
    list.retain(|s| s.rule.id != id);
    if let Some(db) = crate::meta_db::global() {
        let _ = db.delete_alarm_rule(id as i64);
    }
    list.len() != before
}

/// Load persisted alarm rules from SQLite at startup.
pub fn restore() {
    let Some(db) = crate::meta_db::global() else {
        return;
    };
    let Ok(rows) = db.list_alarm_rules() else {
        return;
    };
    let mut list = rules().lock().unwrap_or_else(|e| e.into_inner());
    for (id, stream, metric, threshold, duration, severity) in rows {
        if list.iter().any(|s| s.rule.id == id as u64) {
            continue;
        }
        list.push(RuleState {
            rule: AlarmRule {
                id: id as u64,
                stream,
                metric,
                threshold,
                duration_secs: duration.max(1) as u64,
                severity,
            },
            prev_bytes: 0,
            prev_time: 0,
            low_since: None,
            triggered: false,
        });
    }
}

/// Spawn a 1s alarm-rule evaluator. Rules are in-memory and process-local.
pub fn spawn_rules(streams: std::sync::Arc<crate::stream::StreamManager>) {
    let _ = STREAMS.set(streams.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            tick.tick().await;
            evaluate(&streams);
        }
    });
}

fn evaluate(streams: &std::sync::Arc<crate::stream::StreamManager>) {
    let now = crate::time::now_ms() as u64;
    let list = streams.list();
    let mut guard = rules().lock().unwrap_or_else(|e| e.into_inner());
    for state in guard.iter_mut() {
        let entry = list
            .iter()
            .find(|s| s["key"].as_str() == Some(state.rule.stream.as_str()));
        let value = if state.rule.metric == "online" {
            if entry.is_some() { 1.0 } else { 0.0 }
        } else {
            let Some(entry) = entry else {
                continue;
            };
            match state.rule.metric.as_str() {
                "rss_mb" => crate::proc_stats::rss_mb().unwrap_or(0.0),
                "cpu_percent" => crate::proc_stats::cpu_percent().unwrap_or(0.0),
                "subscribers" => entry["subscribers"].as_u64().unwrap_or(0) as f64,
                _ => {
                    let bytes = entry["bytes"].as_u64().unwrap_or(0);
                    if state.prev_time == 0 || now <= state.prev_time {
                        state.prev_bytes = bytes;
                        state.prev_time = now;
                        continue;
                    }
                    let secs = (now - state.prev_time).max(1000) as f64 / 1000.0;
                    let delta = bytes.saturating_sub(state.prev_bytes) as f64;
                    state.prev_bytes = bytes;
                    state.prev_time = now;
                    delta * 8.0 / 1000.0 / secs
                }
            }
        };
        if value < state.rule.threshold {
            let since = *state.low_since.get_or_insert(now);
            if !state.triggered && now.saturating_sub(since) >= state.rule.duration_secs * 1000 {
                state.triggered = true;
                add(
                    "low_threshold",
                    &state.rule.severity,
                    &format!(
                        "{} {} {:.2} < {:.2}",
                        state.rule.stream, state.rule.metric, value, state.rule.threshold
                    ),
                    &state.rule.stream,
                );
                if std::env::var("M7S_EVENT_RECORD_ON_ALARM").as_deref() == Ok("1") {
                    if let Some((app, name)) = state.rule.stream.split_once('/') {
                        let pre = std::env::var("M7S_EVENT_RECORD_PRE")
                            .ok()
                            .and_then(|v| v.parse::<u32>().ok())
                            .unwrap_or(5);
                        let post = std::env::var("M7S_EVENT_RECORD_POST")
                            .ok()
                            .and_then(|v| v.parse::<u32>().ok())
                            .unwrap_or(5);
                        let streams = streams.clone();
                        let (app, name) = (app.to_string(), name.to_string());
                        tokio::spawn(async move {
                            for attempt in 0..5 {
                                match crate::mp4::record_event(&streams, &app, &name, pre, post)
                                    .await
                                {
                                    Ok(_) => {
                                        log::info!("auto event recorded {app}/{name}");
                                        break;
                                    }
                                    Err(e) => {
                                        log::warn!("event record attempt {attempt} failed: {e}");
                                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                                    }
                                }
                            }
                        });
                    }
                }
            }
        } else {
            state.low_since = None;
            state.triggered = false;
        }
    }
}
