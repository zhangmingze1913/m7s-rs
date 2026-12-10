//! In-memory customer-service sessions, agents, FIFO queue and ratings.
//!
//! Mirrors the V6 `customer-service` HTTP surface; WebRTC/Room signaling is
//! handled by the existing WHIP/WHEP and live-room layers.

use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AgentState {
    Offline,
    #[allow(dead_code)]
    Online,
    Ready,
    Ringing,
    Busy,
}

impl AgentState {
    fn as_str(self) -> &'static str {
        match self {
            AgentState::Offline => "Offline",
            AgentState::Online => "Online",
            AgentState::Ready => "Ready",
            AgentState::Ringing => "Ringing",
            AgentState::Busy => "Busy",
        }
    }
}

#[derive(Clone)]
struct Agent {
    id: String,
    name: String,
    state: AgentState,
    session: Option<String>,
    calls: u64,
}

#[derive(Clone)]
struct Session {
    id: String,
    title: String,
    customer_id: String,
    customer_name: String,
    status: &'static str,
    agent_id: Option<String>,
    created_seq: u64,
    rating: Option<u8>,
    comment: Option<String>,
}

#[derive(Default)]
struct Service {
    agents: BTreeMap<String, Agent>,
    sessions: BTreeMap<String, Session>,
    queue: VecDeque<String>,
    rr: usize,
    seq: u64,
    ratings: Vec<u8>,
    max_queue: usize,
}

impl Service {
    fn new() -> Self {
        Self {
            max_queue: 200,
            ..Default::default()
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.seq += 1;
        format!("{prefix}_{:06}", self.seq)
    }

    fn pick_ready(&mut self) -> Option<String> {
        let ready: Vec<String> = self
            .agents
            .values()
            .filter(|a| a.state == AgentState::Ready)
            .map(|a| a.id.clone())
            .collect();
        if ready.is_empty() {
            return None;
        }
        let id = ready[self.rr % ready.len()].clone();
        self.rr = self.rr.wrapping_add(1);
        Some(id)
    }

    fn session_json(&self, s: &Session) -> Value {
        json!({
            "session_id": s.id,
            "title": s.title,
            "customer_id": s.customer_id,
            "customer_name": s.customer_name,
            "status": s.status,
            "agent_id": s.agent_id,
            "rating": s.rating,
            "comment": s.comment,
        })
    }

    fn agent_json(a: &Agent) -> Value {
        json!({
            "agent_id": a.id,
            "agent_name": a.name,
            "state": a.state.as_str(),
            "current_session": a.session,
            "calls": a.calls,
        })
    }

    fn assign_locked(&mut self, session_id: &str, agent_id: &str) -> Result<Value, (u16, String)> {
        let Some(agent) = self.agents.get(agent_id) else {
            return Err((404, "agent not found".to_string()));
        };
        if agent.state != AgentState::Ready {
            return Err((409, "agent is not Ready".to_string()));
        }
        let Some(session) = self.sessions.get_mut(session_id) else {
            return Err((404, "session not found".to_string()));
        };
        if session.status == "ended" {
            return Err((409, "session ended".to_string()));
        }
        session.agent_id = Some(agent_id.to_string());
        session.status = "waiting";
        let agent = self.agents.get_mut(agent_id).unwrap();
        agent.state = AgentState::Ringing;
        agent.session = Some(session_id.to_string());
        Ok(json!({"session_id": session_id, "agent_id": agent_id, "state": "Ringing"}))
    }

    fn accept_locked(&mut self, agent_id: &str) -> Result<Value, (u16, String)> {
        let Some(agent) = self.agents.get_mut(agent_id) else {
            return Err((404, "agent not found".to_string()));
        };
        if agent.state != AgentState::Ringing {
            return Err((409, "agent is not Ringing".to_string()));
        }
        let Some(sid) = agent.session.clone() else {
            return Err((409, "no incoming call".to_string()));
        };
        agent.state = AgentState::Busy;
        agent.calls += 1;
        if let Some(session) = self.sessions.get_mut(&sid) {
            session.status = "active";
        }
        Ok(json!({"session_id": sid, "agent_id": agent_id, "state": "Busy"}))
    }

    fn reject_locked(&mut self, agent_id: &str) -> Result<Value, (u16, String)> {
        let Some(agent) = self.agents.get_mut(agent_id) else {
            return Err((404, "agent not found".to_string()));
        };
        if agent.state != AgentState::Ringing {
            return Err((409, "agent is not Ringing".to_string()));
        }
        let sid = agent.session.take();
        agent.state = AgentState::Ready;
        if let Some(sid) = sid {
            if let Some(session) = self.sessions.get_mut(&sid) {
                session.agent_id = None;
                session.status = "waiting";
            }
            if !self.queue.contains(&sid) {
                self.queue.push_front(sid);
            }
        }
        Ok(json!({"agent_id": agent_id, "state": "Ready"}))
    }

    fn stats_json(&self) -> Value {
        let total = self.sessions.len();
        let waiting = self
            .sessions
            .values()
            .filter(|s| s.status == "waiting")
            .count();
        let active = self
            .sessions
            .values()
            .filter(|s| s.status == "active")
            .count();
        let ended = self
            .sessions
            .values()
            .filter(|s| s.status == "ended")
            .count();
        let ready = self
            .agents
            .values()
            .filter(|a| a.state == AgentState::Ready)
            .count();
        let busy = self
            .agents
            .values()
            .filter(|a| a.state == AgentState::Busy)
            .count();
        let avg = if self.ratings.is_empty() {
            0.0
        } else {
            self.ratings.iter().map(|r| *r as f64).sum::<f64>() / self.ratings.len() as f64
        };
        json!({
            "sessions": {"total": total, "waiting": waiting, "active": active, "ended": ended},
            "agents": {"total": self.agents.len(), "ready": ready, "busy": busy},
            "queue": {"length": self.queue.len()},
            "ratings": {"count": self.ratings.len(), "average": (avg * 100.0).round() / 100.0},
        })
    }
}

fn service() -> &'static Mutex<Service> {
    static SERVICE: OnceLock<Mutex<Service>> = OnceLock::new();
    SERVICE.get_or_init(|| Mutex::new(Service::new()))
}

fn events() -> &'static tokio::sync::broadcast::Sender<String> {
    static EVENTS: OnceLock<tokio::sync::broadcast::Sender<String>> = OnceLock::new();
    EVENTS.get_or_init(|| tokio::sync::broadcast::channel(256).0)
}

fn emit(event: Value) {
    let _ = events().send(event.to_string());
}

/// Subscribe to customer-service signaling events (WebSocket fan-out).
pub fn subscribe() -> tokio::sync::broadcast::Receiver<String> {
    events().subscribe()
}

fn event(kind: &str, session_id: &str, agent_id: &str) {
    emit(json!({"type":kind,"session_id":session_id,"agent_id":agent_id}));
}

fn lock() -> std::sync::MutexGuard<'static, Service> {
    service().lock().unwrap_or_else(|e| e.into_inner())
}

pub fn enabled() -> bool {
    std::env::var("M7S_CUSTOMER_SERVICE")
        .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
        .unwrap_or(true)
}

fn err(status: u16, message: &str) -> (u16, String) {
    (status, message.to_string())
}

pub fn create_session(body: &Value) -> Result<Value, (u16, String)> {
    let title = body["title"].as_str().unwrap_or("").trim();
    let customer_id = body["customer_id"].as_str().unwrap_or("").trim();
    if title.is_empty() || customer_id.is_empty() {
        return Err(err(400, "title and customer_id required"));
    }
    let mut s = lock();
    let id = s.next_id("cs");
    let session = Session {
        id: id.clone(),
        title: title.to_string(),
        customer_id: customer_id.to_string(),
        customer_name: body["customer_name"]
            .as_str()
            .unwrap_or(customer_id)
            .to_string(),
        status: "waiting",
        agent_id: None,
        created_seq: s.seq,
        rating: None,
        comment: None,
    };
    s.sessions.insert(id.clone(), session);
    Ok(json!({"session_id": id, "status": "waiting"}))
}

pub fn list_sessions() -> Value {
    let s = lock();
    let list: Vec<Value> = s.sessions.values().map(|x| s.session_json(x)).collect();
    json!({"sessions": list, "count": list.len()})
}

pub fn get_session(id: &str) -> Option<Value> {
    let s = lock();
    s.sessions.get(id).map(|x| s.session_json(x))
}

pub fn delete_session(id: &str) -> bool {
    let mut s = lock();
    let Some(mut session) = s.sessions.remove(id) else {
        return false;
    };
    session.status = "ended";
    s.queue.retain(|x| x != id);
    if let Some(aid) = session.agent_id {
        if let Some(agent) = s.agents.get_mut(&aid) {
            agent.session = None;
            if agent.state == AgentState::Busy || agent.state == AgentState::Ringing {
                agent.state = AgentState::Ready;
            }
        }
    }
    true
}

pub fn assign(id: &str, agent_id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let result = s.assign_locked(id, agent_id);
    drop(s);
    if result.is_ok() {
        event("agent_assignment", id, agent_id);
    }
    result
}

pub fn transfer(id: &str, agent_id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let Some(session) = s.sessions.get(id) else {
        return Err(err(404, "session not found"));
    };
    let old = session.agent_id.clone();
    if let Some(old) = old {
        if let Some(a) = s.agents.get_mut(&old) {
            a.session = None;
            a.state = AgentState::Ready;
        }
    }
    s.assign_locked(id, agent_id)?;
    if let Some(a) = s.agents.get_mut(agent_id) {
        a.state = AgentState::Busy;
    }
    if let Some(session) = s.sessions.get_mut(id) {
        session.status = "active";
    }
    drop(s);
    event("call_transferred", id, agent_id);
    Ok(json!({"session_id": id, "agent_id": agent_id, "status": "active"}))
}

pub fn rate(id: &str, rating: u8, comment: Option<&str>) -> Result<Value, (u16, String)> {
    if !(1..=5).contains(&rating) {
        return Err(err(400, "rating must be 1-5"));
    }
    let mut s = lock();
    let Some(session) = s.sessions.get_mut(id) else {
        return Err(err(404, "session not found"));
    };
    session.rating = Some(rating);
    session.comment = comment.map(|c| c.to_string());
    s.ratings.push(rating);
    drop(s);
    event("call_rated", id, "");
    Ok(json!({"session_id": id, "rating": rating}))
}

pub fn rating(id: &str) -> Option<Value> {
    let s = lock();
    s.sessions
        .get(id)
        .map(|x| json!({"session_id": x.id, "rating": x.rating, "comment": x.comment}))
}

pub fn register_agent(body: &Value) -> Result<Value, (u16, String)> {
    let id = body["agent_id"].as_str().unwrap_or("").trim();
    if id.is_empty() {
        return Err(err(400, "agent_id required"));
    }
    let name = body["agent_name"].as_str().unwrap_or(id).to_string();
    let mut s = lock();
    s.agents.insert(
        id.to_string(),
        Agent {
            id: id.to_string(),
            name,
            state: AgentState::Ready,
            session: None,
            calls: 0,
        },
    );
    Ok(json!({"agent_id": id, "state": "Ready"}))
}

pub fn offline(id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let Some(agent) = s.agents.get_mut(id) else {
        return Err(err(404, "agent not found"));
    };
    agent.state = AgentState::Offline;
    agent.session = None;
    Ok(json!({"agent_id": id, "state": "Offline"}))
}

pub fn available(id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let Some(agent) = s.agents.get_mut(id) else {
        return Err(err(404, "agent not found"));
    };
    agent.state = AgentState::Ready;
    agent.session = None;
    Ok(json!({"agent_id": id, "state": "Ready"}))
}

pub fn accept(id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let result = s.accept_locked(id);
    drop(s);
    if let Ok(v) = &result {
        event("call_accepted", v["session_id"].as_str().unwrap_or(""), id);
    }
    result
}

pub fn reject(id: &str) -> Result<Value, (u16, String)> {
    let mut s = lock();
    let result = s.reject_locked(id);
    drop(s);
    if result.is_ok() {
        event("call_rejected", "", id);
    }
    result
}

pub fn agents() -> Value {
    let s = lock();
    let list: Vec<Value> = s.agents.values().map(Service::agent_json).collect();
    json!({"agents": list, "count": list.len()})
}

pub fn available_agents() -> Value {
    let s = lock();
    let list: Vec<Value> = s
        .agents
        .values()
        .filter(|a| a.state == AgentState::Ready)
        .map(Service::agent_json)
        .collect();
    json!({"agents": list, "count": list.len()})
}

pub fn agent_stats() -> Value {
    let s = lock();
    json!({
        "total": s.agents.len(),
        "ready": s.agents.values().filter(|a| a.state == AgentState::Ready).count(),
        "ringing": s.agents.values().filter(|a| a.state == AgentState::Ringing).count(),
        "busy": s.agents.values().filter(|a| a.state == AgentState::Busy).count(),
        "offline": s.agents.values().filter(|a| a.state == AgentState::Offline).count(),
    })
}

pub fn queue_join(body: &Value) -> Result<Value, (u16, String)> {
    let visitor = body["visitor_id"].as_str().unwrap_or("").trim();
    if visitor.is_empty() {
        return Err(err(400, "visitor_id required"));
    }
    let mut s = lock();
    let id = s.next_id("cs");
    let session = Session {
        id: id.clone(),
        title: body["title"].as_str().unwrap_or("客服咨询").to_string(),
        customer_id: visitor.to_string(),
        customer_name: body["visitor_name"].as_str().unwrap_or(visitor).to_string(),
        status: "waiting",
        agent_id: None,
        created_seq: s.seq,
        rating: None,
        comment: None,
    };
    s.sessions.insert(id.clone(), session);
    if let Some(agent_id) = s.pick_ready() {
        s.assign_locked(&id, &agent_id)?;
        return Ok(json!({"result": "assigned", "session_id": id, "agent_id": agent_id}));
    }
    if s.queue.len() >= s.max_queue {
        s.sessions.remove(&id);
        return Err(err(429, "queue is full"));
    }
    s.queue.push_back(id.clone());
    Ok(json!({"result": "queued", "session_id": id, "position": s.queue.len()}))
}

pub fn queue_leave(visitor: &str) -> bool {
    let mut s = lock();
    if let Some(pos) = s.queue.iter().position(|x| x == visitor) {
        s.queue.remove(pos);
        return true;
    }
    false
}

pub fn queue_status() -> Value {
    let s = lock();
    json!({"length": s.queue.len(), "visitors": s.queue.iter().cloned().collect::<Vec<_>>()})
}

pub fn queue_position(visitor: &str) -> Option<usize> {
    let s = lock();
    s.queue.iter().position(|x| x == visitor).map(|p| p + 1)
}

pub fn stats() -> Value {
    lock().stats_json()
}

pub fn rating_stats() -> Value {
    let s = lock();
    let mut dist = [0usize; 6];
    for r in &s.ratings {
        dist[*r as usize] += 1;
    }
    json!({
        "count": s.ratings.len(),
        "average": if s.ratings.is_empty() { 0.0 } else { (s.ratings.iter().map(|r| *r as f64).sum::<f64>() / s.ratings.len() as f64 * 100.0).round() / 100.0 },
        "distribution": {"1": dist[1], "2": dist[2], "3": dist[3], "4": dist[4], "5": dist[5]},
    })
}

pub fn trend(days: u64) -> Value {
    let s = lock();
    let mut per_day = vec![0u64; days.max(1) as usize];
    if let Some(max) = s.sessions.values().map(|x| x.created_seq).max() {
        per_day[(max % days.max(1)) as usize] += 1;
    }
    json!({"days": days.max(1), "sessions": per_day})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn queue_assign_accept_rate() {
        let _guard = guard();
        register_agent(&json!({"agent_id":"a1","agent_name":"A"})).unwrap();
        let joined = queue_join(&json!({"visitor_id":"v1"})).unwrap();
        assert_eq!(joined["result"], "assigned");
        let sid = joined["session_id"].as_str().unwrap().to_string();
        let aid = joined["agent_id"].as_str().unwrap().to_string();
        assert_eq!(accept(&aid).unwrap()["state"], "Busy");
        lock().sessions.get_mut(&sid).unwrap().status = "ended";
        rate(&sid, 5, Some("ok")).unwrap();
        assert_eq!(rating(&sid).unwrap()["rating"], 5);
        assert!(stats()["ratings"]["count"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn reject_requeues() {
        let _guard = guard();
        register_agent(&json!({"agent_id":"a2"})).unwrap();
        let joined = queue_join(&json!({"visitor_id":"v2"})).unwrap();
        assert_eq!(joined["result"], "assigned");
        let aid = joined["agent_id"].as_str().unwrap().to_string();
        reject(&aid).unwrap();
        assert!(queue_status()["length"].as_u64().unwrap() >= 1);
    }
}
