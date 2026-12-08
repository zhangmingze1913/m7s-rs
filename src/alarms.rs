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
    if list.len() > 10_000 {
        let keep = list.len() - 10_000;
        list.drain(..keep);
    }
    crate::events::publish("alarm", &format!("{} {} {}", a.code, a.severity, a.stream));
    Some(a)
}

pub fn list() -> Vec<Alarm> {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn clear() -> usize {
    let mut list = store().lock().unwrap_or_else(|e| e.into_inner());
    let n = list.len();
    list.clear();
    n
}
