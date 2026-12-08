//! FocusForge sync + global leaderboard server.
//!
//! Run:  focusforge_server [port]   (default 8080, data in ./focusforge_server_data.json)
//!
//! Auth never sees the PIN: the client sends a salted Argon2 verifier once at
//! register, then proves knowledge of the verifier with HMAC-SHA256 over a
//! server nonce (challenge-response), so the PIN itself never travels.

use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tiny_http::{Header, Response, Server};

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct User {
    salt: String,
    verifier: String,
    nonce: String,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct LbEntry {
    name: String,
    score: i64,
    level: i64,
    streak: i64,
    xp: i64,
    updated_at: u64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Store {
    users: HashMap<String, User>,
    tokens: HashMap<String, String>,
    states: HashMap<String, Value>,
    leaderboard: Vec<LbEntry>,
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
static DATA_FILE: OnceLock<String> = OnceLock::new();

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn store() -> &'static Mutex<Store> {
    STORE.get_or_init(|| {
        let path = DATA_FILE.get().cloned().unwrap_or_else(|| "focusforge_server_data.json".into());
        let store = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Mutex::new(store)
    })
}

fn save(s: &Store) {
    let path = DATA_FILE.get().cloned().unwrap_or_else(|| "focusforge_server_data.json".into());
    if let Ok(text) = serde_json::to_string(s) {
        let tmp = format!("{path}.tmp");
        if std::fs::write(&tmp, &text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn random_hex(n: usize) -> String {
    let mut buf = vec![0u8; n];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut buf);
    hex::encode(buf)
}

fn read_body(req: &mut tiny_http::Request) -> Value {
    let mut body = String::new();
    if req.as_reader().read_to_string(&mut body).is_err() {
        return Value::Null;
    }
    serde_json::from_str(&body).unwrap_or(Value::Null)
}

fn reply(status: u16, v: Value) -> Response<std::io::Cursor<Vec<u8>>> {
    let body = v.to_string();
    let mut resp = Response::from_string(body).with_status_code(status);
    if let Ok(h) = Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]) {
        resp = resp.with_header(h);
    }
    resp
}

fn authed(store: &Store, token: &str) -> Option<String> {
    store.tokens.get(token).cloned()
}

fn hmac_hex(key: &[u8], msg: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("hmac key");
    mac.update(msg.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn route(store: &mut Store, url: &str, body: Value) -> (u16, Value) {
    let path = url.split('?').next().unwrap_or("/");
    match path {
        "/api/health" => (200, json!({"ok": true, "service": "focusforge", "time": now_secs()})),

        "/api/register" => {
            let username = body["username"].as_str().unwrap_or("").trim().to_string();
            let salt = body["salt"].as_str().unwrap_or("");
            let verifier = body["verifier"].as_str().unwrap_or("");
            if username.is_empty() || username.len() > 24 || salt.is_empty() || verifier.is_empty() {
                return (400, json!({"error": "invalid register payload"}));
            }
            store.users.insert(
                username.clone(),
                User {
                    salt: salt.to_string(),
                    verifier: verifier.to_string(),
                    nonce: String::new(),
                },
            );
            save(store);
            (200, json!({"ok": true}))
        }

        "/api/challenge" => {
            let username = body["username"].as_str().unwrap_or("");
            match store.users.get_mut(username) {
                Some(u) => {
                    u.nonce = random_hex(16);
                    let (salt, nonce) = (u.salt.clone(), u.nonce.clone());
                    (200, json!({"ok": true, "salt": salt, "nonce": nonce}))
                }
                None => (404, json!({"error": "unknown user"})),
            }
        }

        "/api/respond" => {
            let username = body["username"].as_str().unwrap_or("");
            let nonce = body["nonce"].as_str().unwrap_or("");
            let mac = body["mac"].as_str().unwrap_or("");
            let user = match store.users.get(username) {
                Some(u) if !u.nonce.is_empty() && u.nonce == nonce => u,
                _ => return (401, json!({"error": "bad challenge"})),
            };
            let key = Sha256::digest(user.verifier.as_bytes());
            let expected = hmac_hex(&key, nonce);
            // Constant-time-ish compare.
            let mut diff = expected.len() ^ mac.len();
            for (a, b) in expected.bytes().zip(mac.bytes()) {
                diff |= (a ^ b) as usize;
            }
            if diff != 0 {
                return (401, json!({"error": "bad credentials"}));
            }
            let token = random_hex(32);
            store.tokens.insert(token.clone(), username.to_string());
            save(store);
            (200, json!({"ok": true, "token": token}))
        }

        "/api/sync" => {
            let token = body["token"].as_str().unwrap_or("");
            let Some(username) = authed(store, token) else {
                return (401, json!({"error": "bad token"}));
            };
            let direction = body["direction"].as_str().unwrap_or("pull");
            if direction == "push" {
                let state = body["state"].clone();
                if !state.is_object() {
                    return (400, json!({"error": "missing state"}));
                }
                store.states.insert(username, state);
                save(store);
                (200, json!({"ok": true, "pushed": true}))
            } else {
                let state = store.states.get(&username).cloned().unwrap_or_else(|| json!({}));
                (200, json!({"ok": true, "state": state}))
            }
        }

        "/api/leaderboard" => {
            let token = body["token"].as_str().unwrap_or("");
            if authed(store, token).is_none() {
                return (401, json!({"error": "bad token"}));
            }
            let name = body["name"].as_str().unwrap_or("").to_string();
            if name.is_empty() {
                return (400, json!({"error": "missing name"}));
            }
            let entry = LbEntry {
                name: name.clone(),
                score: body["score"].as_i64().unwrap_or(0),
                level: body["level"].as_i64().unwrap_or(1),
                streak: body["streak"].as_i64().unwrap_or(0),
                xp: body["xp"].as_i64().unwrap_or(0),
                updated_at: now_secs(),
            };
            if let Some(existing) = store.leaderboard.iter_mut().find(|e| e.name == name) {
                // Highest score wins; keep the rest fresh.
                if entry.score >= existing.score || entry.updated_at > existing.updated_at {
                    *existing = entry;
                }
            } else {
                store.leaderboard.push(entry);
            }
            store.leaderboard.sort_by(|a, b| {
                b.score
                    .cmp(&a.score)
                    .then(b.xp.cmp(&a.xp))
                    .then(b.streak.cmp(&a.streak))
            });
            let rank = store
                .leaderboard
                .iter()
                .position(|e| e.name == name)
                .map(|i| i as i64 + 1)
                .unwrap_or(0);
            save(store);
            (200, json!({"ok": true, "rank": rank}))
        }

        "/api/leaderboard/list" => {
            let token = body["token"].as_str().unwrap_or("");
            if authed(store, token).is_none() {
                return (401, json!({"error": "bad token"}));
            }
            let entries: Vec<Value> = store
                .leaderboard
                .iter()
                .take(100)
                .enumerate()
                .map(|(i, e)| {
                    json!({"rank": i + 1, "name": e.name, "score": e.score, "level": e.level, "streak": e.streak})
                })
                .collect();
            (200, json!({"ok": true, "entries": entries}))
        }

        _ => (404, json!({"error": "not found"})),
    }
}

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let _ = DATA_FILE.set(
        std::env::var("FOCUSFORGE_DATA")
            .unwrap_or_else(|_| "focusforge_server_data.json".into()),
    );

    let server = Server::http(("0.0.0.0", port)).expect("bind port");
    println!("FocusForge server listening on http://0.0.0.0:{port}");

    for incoming in server.incoming_requests() {
        let mut req = incoming;
        let url = req.url().to_string();
        let method = req.method().clone();
        let body = if method == tiny_http::Method::Post {
            read_body(&mut req)
        } else {
            Value::Null
        };

        let (status, payload) = {
            let mut store = match store().lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            route(&mut store, &url, body)
        };

        let resp = reply(status, payload);
        let _ = req.respond(resp);
    }
}
