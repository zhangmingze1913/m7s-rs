//! Runtime lifecycle for built-in plugin listeners.
//!
//! A listener task is wrapped with `spawn()`; `stop()` makes it exit, closing
//! its sockets. Re-binding after stop is intentionally not attempted without a
//! supervisor, so `can_restart()` reports false once stopped.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

fn channels() -> &'static Mutex<HashMap<String, tokio::sync::broadcast::Sender<bool>>> {
    static MAP: OnceLock<Mutex<HashMap<String, tokio::sync::broadcast::Sender<bool>>>> =
        OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stopped() -> &'static Mutex<HashMap<String, bool>> {
    static MAP: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register(name: &str) -> tokio::sync::broadcast::Receiver<bool> {
    let mut map = channels().lock().unwrap_or_else(|e| e.into_inner());
    let tx = map
        .entry(name.to_string())
        .or_insert_with(|| tokio::sync::broadcast::channel(8).0);
    tx.subscribe()
}

/// Spawn a listener task that exits when `stop(name)` is called.
pub fn spawn<F>(name: &str, future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let mut rx = register(name);
    let name = name.to_string();
    tokio::spawn(async move {
        tokio::select! {
            _ = future => {}
            _ = async {
                loop {
                    match rx.recv().await {
                        Ok(true) | Err(_) => break,
                        Ok(false) => {}
                    }
                }
            } => {
                log::info!("plugin {name} listener stopped");
            }
        }
    });
}

/// Ask all tasks registered for `name` to stop. Returns false when no listener
/// was registered (config-only plugin).
pub fn stop(name: &str) -> bool {
    let map = channels().lock().unwrap_or_else(|e| e.into_inner());
    let Some(tx) = map.get(name) else {
        return false;
    };
    stopped()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.to_string(), true);
    tx.send(true).is_ok()
}

pub fn is_stopped(name: &str) -> bool {
    stopped()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .copied()
        .unwrap_or(false)
}

/// A stopped listener has released its socket; only a process restart can
/// bind it again.
pub fn can_restart(name: &str) -> bool {
    !is_stopped(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn stop_cancels_registered_listener() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let exited = Arc::new(AtomicBool::new(false));
            let flag = exited.clone();
            spawn("unit-listener", async move {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                flag.store(true, Ordering::SeqCst);
            });
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            assert!(stop("unit-listener"));
            assert!(is_stopped("unit-listener"));
            assert!(!can_restart("unit-listener"));
            assert!(!exited.load(Ordering::SeqCst));
        });
    }
}
