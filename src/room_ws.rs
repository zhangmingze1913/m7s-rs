//! Room WebSocket channel (Monibuca v5 `plugin/room` subset).
//!
//! `GET /room/{roomId}/{userId}` upgrades to WebSocket; a random room token is
//! issued as `room:user:uuid`, users receive `joined`/`userjoin`/`msg`/
//! `userleave` events, `ping`→`pong` is supported. Private rooms use
//! `M7S_ROOM_PASSWORDS=room=password,...`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde_json::{Value, json};
use tokio::sync::broadcast;

struct Room {
    tx: broadcast::Sender<String>,
    users: HashMap<String, String>,
}

fn rooms() -> &'static Mutex<HashMap<String, Room>> {
    static ROOMS: OnceLock<Mutex<HashMap<String, Room>>> = OnceLock::new();
    ROOMS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_token() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed).to_string()
}

fn password_ok(room: &str, password: &str) -> bool {
    let Ok(cfg) = std::env::var("M7S_ROOM_PASSWORDS") else {
        return true;
    };
    for entry in cfg.split(',') {
        if let Some((name, pass)) = entry.split_once('=')
            && name.trim() == room
        {
            return pass.trim() == password;
        }
    }
    true
}

fn room_size() -> Option<usize> {
    std::env::var("M7S_ROOM_SIZE")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v > 0)
}

/// Optional external identity verification (`Verify.URL` in Monibuca).
/// Returns true when unset; otherwise performs a GET and requires HTTP 200.
pub async fn verify_remote() -> bool {
    let Ok(url) = std::env::var("M7S_ROOM_VERIFY_URL") else {
        return true;
    };
    if url.is_empty() {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = format!("/{path}");
    let Ok(mut socket) = tokio::net::TcpStream::connect(host).await else {
        return false;
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    if socket.write_all(req.as_bytes()).await.is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if socket.read_to_end(&mut buf).await.is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&buf);
    text.starts_with("HTTP/1.1 200") || text.starts_with("HTTP/1.0 200")
}

/// Join a room and return `(token, user_list, broadcast_receiver)`.
pub fn join(
    room: &str,
    user: &str,
) -> Result<(String, Vec<String>, broadcast::Receiver<String>), String> {
    let mut map = rooms().lock().unwrap_or_else(|e| e.into_inner());
    let room_state = map.entry(room.to_string()).or_insert_with(|| Room {
        tx: broadcast::channel(256).0,
        users: HashMap::new(),
    });
    if room_state.users.contains_key(user) {
        return Err("user exist".to_string());
    }
    if let Some(max) = room_size()
        && room_state.users.len() >= max
    {
        return Err("room full".to_string());
    }
    let token = format!("{room}:{user}:{}", next_token());
    room_state.users.insert(user.to_string(), token.clone());
    let users: Vec<String> = room_state.users.keys().cloned().collect();
    let _ = room_state.tx.send(
        json!({"event":"userjoin","userId":user,"data":{"userId":user,"userList":users}})
            .to_string(),
    );
    let rx = room_state.tx.subscribe();
    Ok((token, users, rx))
}

pub fn leave(room: &str, user: &str) {
    let mut map = rooms().lock().unwrap_or_else(|e| e.into_inner());
    let Some(state) = map.get_mut(room) else {
        return;
    };
    state.users.remove(user);
    let _ = state
        .tx
        .send(json!({"event":"userleave","userId":user}).to_string());
    if state.users.is_empty() {
        map.remove(room);
    }
}

pub fn send(room: &str, user: &str, message: &str) {
    let map = rooms().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = map.get(room) {
        let _ = state
            .tx
            .send(json!({"event":"msg","userId":user,"data":message}).to_string());
    }
}

pub fn validate(room: &str, user: &str, password: &str) -> Result<(), (u16, String)> {
    if !password_ok(room, password) {
        return Err((403, "password wrong".to_string()));
    }
    if user.is_empty() {
        return Err((400, "userId required".to_string()));
    }
    Ok(())
}

pub fn users(room: &str) -> Value {
    let map = rooms().lock().unwrap_or_else(|e| e.into_inner());
    match map.get(room) {
        Some(state) => json!({"room":room,"users":state.users.keys().cloned().collect::<Vec<_>>()}),
        None => json!({"room":room,"users":[]}),
    }
}

pub fn rooms_json() -> Value {
    let map = rooms().lock().unwrap_or_else(|e| e.into_inner());
    let rooms: Vec<Value> = map
        .iter()
        .map(|(name, state)| {
            json!({"room":name,"users":state.users.keys().cloned().collect::<Vec<_>>()})
        })
        .collect();
    json!({"rooms":rooms,"count":rooms.len()})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn join_send_leave() {
        let (token, users, mut rx) = join("unit-room", "u1").unwrap();
        assert!(token.starts_with("unit-room:u1:"));
        assert!(users.contains(&"u1".to_string()));
        let (_, _, mut rx2) = join("unit-room", "u2").unwrap();
        while let Ok(ev) = rx.try_recv() {
            if ev.contains("userjoin") && ev.contains("u2") {
                break;
            }
        }
        send("unit-room", "u2", "hello");
        let ev = rx2.try_recv().unwrap();
        assert!(ev.contains("hello"), "{ev}");
        leave("unit-room", "u1");
        leave("unit-room", "u2");
    }

    #[test]
    fn password_config() {
        let _guard = env_guard();
        unsafe {
            std::env::set_var("M7S_ROOM_PASSWORDS", "secret=pass123");
        }
        assert!(password_ok("secret", "pass123"));
        assert!(!password_ok("secret", "bad"));
        assert!(password_ok("other", ""));
        unsafe {
            std::env::remove_var("M7S_ROOM_PASSWORDS");
        }
    }

    #[test]
    fn room_size_limit() {
        let _guard = env_guard();
        unsafe {
            std::env::set_var("M7S_ROOM_SIZE", "1");
        }
        assert!(join("size-room", "a").is_ok());
        assert!(join("size-room", "b").is_err());
        leave("size-room", "a");
        unsafe {
            std::env::remove_var("M7S_ROOM_SIZE");
        }
    }

    #[test]
    fn remote_verify_status() {
        let _guard = env_guard();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let listener =
            rt.block_on(async { tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap() });
        let addr = listener.local_addr().unwrap();
        unsafe {
            std::env::set_var("M7S_ROOM_VERIFY_URL", format!("http://{addr}/verify"));
        }
        let server = std::thread::spawn(move || {
            rt.block_on(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                for status in ["403 Forbidden", "200 OK"] {
                    let (mut s, _) = listener.accept().await.unwrap();
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf).await;
                    let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n");
                    let _ = s.write_all(resp.as_bytes()).await;
                }
            });
        });
        let rt2 = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(!rt2.block_on(verify_remote()));
        assert!(rt2.block_on(verify_remote()));
        server.join().unwrap();
        unsafe {
            std::env::remove_var("M7S_ROOM_VERIFY_URL");
        }
    }
}
