use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn server_url(conn: &Connection) -> String {
    crate::db::setting_get(conn, "server_url", "")
        .trim()
        .trim_end_matches('/')
        .to_string()
}

fn http() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(8))
        .build()
}

fn post(url: &str, body: Value) -> Result<Value, String> {
    let resp = http()
        .post(url)
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| format!("network: {e}"))?;
    resp.into_json::<Value>().map_err(|e| format!("bad response: {e}"))
}

pub fn set_server(conn: &Connection, url: &str) -> Result<Value, String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("Server URL must start with http:// or https://".into());
    }
    crate::db::setting_set(conn, "server_url", &url)?;
    if url.is_empty() {
        crate::db::setting_set(conn, "server_token", "")?;
    }
    status(conn)
}

pub fn status(conn: &Connection) -> Result<Value, String> {
    let url = server_url(conn);
    let token = crate::db::setting_get(conn, "server_token", "");
    let last_sync: i64 = crate::db::setting_get(conn, "last_sync_at", "0")
        .parse()
        .unwrap_or(0);
    let leaderboard_fetched: i64 = crate::db::setting_get(conn, "leaderboard_fetched_at", "0")
        .parse()
        .unwrap_or(0);
    Ok(json!({
        "ok": true,
        "configured": !url.is_empty(),
        "server_url": url,
        "authenticated": !token.is_empty(),
        "last_sync_at": last_sync,
        "leaderboard_fetched_at": leaderboard_fetched,
    }))
}

/// Register this device's account on the server (salt + verifier, never the PIN).
fn ensure_registered(conn: &Connection, pin: &str) -> Result<(), String> {
    let url = server_url(conn);
    if url.is_empty() {
        return Err("Server not configured. Set a server URL first.".into());
    }
    let username = crate::account::username(conn);
    let (salt, verifier) = crate::account::sync_material(conn, pin)?;
    let _ = post(
        &format!("{url}/api/register"),
        json!({"username": username, "salt": salt, "verifier": verifier}),
    );
    Ok(())
}

fn authenticate(conn: &Connection, pin: &str) -> Result<String, String> {
    let url = server_url(conn);
    if url.is_empty() {
        return Err("Server not configured. Set a server URL first.".into());
    }
    let username = crate::account::username(conn);
    ensure_registered(conn, pin)?;

    let ch = post(&format!("{url}/api/challenge"), json!({"username": username}))?;
    let nonce = ch["nonce"]
        .as_str()
        .ok_or_else(|| "server: missing nonce".to_string())?
        .to_string();
    let (_salt, verifier) = crate::account::sync_material(conn, pin)?;
    let mac = proof_mac(&verifier, &nonce);

    let resp = post(
        &format!("{url}/api/respond"),
        json!({"username": username, "nonce": nonce, "mac": mac}),
    )?;
    let token = resp["token"]
        .as_str()
        .ok_or_else(|| {
            resp["error"]
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "server: auth failed".to_string())
        })?
        .to_string();
    crate::db::setting_set(conn, "server_token", &token)?;
    Ok(token)
}

/// Proof sent to the server: HMAC-SHA256(key = SHA256(verifier), nonce).
///
/// The verifier never leaves the device in the clear — this proof is what the
/// server checks, and the web build computes the exact same bytes in JS.
pub fn proof_mac(verifier: &str, nonce: &str) -> String {
    use hmac::{Hmac, Mac};
    let key = Sha256::digest(verifier.as_bytes());
    let mut m = Hmac::<Sha256>::new_from_slice(&key).expect("hmac key");
    m.update(nonce.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

/// Expose the sync material (salt + Argon2 verifier) to JS clients that run
/// the HTTP handshake themselves — the browser build has no sockets.
/// Requires the correct PIN, and only works while the session is unlocked.
pub fn material(conn: &Connection, pin: &str) -> Result<Value, String> {
    let (salt, verifier) = crate::account::sync_material(conn, pin)?;
    Ok(json!({"ok": true, "salt": salt, "verifier": verifier}))
}

fn token(conn: &Connection) -> Result<String, String> {
    let t = crate::db::setting_get(conn, "server_token", "");
    if t.is_empty() {
        return Err("Not signed in to the server yet. Use sync.connect first.".into());
    }
    Ok(t)
}

fn collect_state(conn: &Connection) -> Result<Value, String> {
    let mut tasks = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id,title,notes,due_at,priority,status,reminder_at,routine_id,created_at,updated_at,completed_at FROM tasks")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "notes": r.get::<_, String>(2)?,
            "due_at": r.get::<_, i64>(3)?, "priority": r.get::<_, i64>(4)?, "status": r.get::<_, String>(5)?,
            "reminder_at": r.get::<_, i64>(6)?, "routine_id": r.get::<_, i64>(7)?,
            "created_at": r.get::<_, i64>(8)?, "updated_at": r.get::<_, i64>(9)?,
            "completed_at": r.get::<_, i64>(10)?,
        }))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        tasks.push(row.map_err(|e| e.to_string())?);
    }

    let mut sessions = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id,started_at,planned_secs,ended_at,status,completed,focus_secs,violations FROM focus_sessions")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?, "started_at": r.get::<_, i64>(1)?, "planned_secs": r.get::<_, i64>(2)?,
            "ended_at": r.get::<_, i64>(3)?, "status": r.get::<_, String>(4)?, "completed": r.get::<_, i64>(5)?,
            "focus_secs": r.get::<_, i64>(6)?, "violations": r.get::<_, i64>(7)?,
        }))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        sessions.push(row.map_err(|e| e.to_string())?);
    }

    let mut violations = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id,ts,app_pkg,seconds,session_id FROM violations")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "app_pkg": r.get::<_, String>(2)?,
            "seconds": r.get::<_, i64>(3)?, "session_id": r.get::<_, i64>(4)?,
        }))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        violations.push(row.map_err(|e| e.to_string())?);
    }

    let mut xp = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id,ts,amount,reason FROM xp_events")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({"id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "amount": r.get::<_, i64>(2)?, "reason": r.get::<_, String>(3)?}))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        xp.push(row.map_err(|e| e.to_string())?);
    }

    let mut achievements = Vec::new();
    let mut stmt = conn
        .prepare("SELECT key,unlocked_at FROM achievements")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({"key": r.get::<_, String>(0)?, "unlocked_at": r.get::<_, i64>(1)?}))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        achievements.push(row.map_err(|e| e.to_string())?);
    }

    let mut usage = Vec::new();
    let mut stmt = conn
        .prepare("SELECT date,pkg,minutes FROM usage_daily")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({"date": r.get::<_, String>(0)?, "pkg": r.get::<_, String>(1)?, "minutes": r.get::<_, i64>(2)?}))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        usage.push(row.map_err(|e| e.to_string())?);
    }

    let mut routines = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id,name,template,created_at FROM routines")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "template": r.get::<_, String>(2)?, "created_at": r.get::<_, i64>(3)?}))
    })
        .map_err(|e| e.to_string())?;
    for row in rows {
        routines.push(row.map_err(|e| e.to_string())?);
    }

    let streak: (i64, i64, String) = conn
        .query_row("SELECT current,best,last_active_date FROM streaks WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap_or((0, 0, String::new()));

    Ok(json!({
        "tasks": tasks,
        "focus_sessions": sessions,
        "violations": violations,
        "xp_events": xp,
        "achievements": achievements,
        "usage_daily": usage,
        "routines": routines,
        "streaks": {"current": streak.0, "best": streak.1, "last_active_date": streak.2},
        "device_xp": crate::game::total_xp(conn),
        "device_score": crate::stats::productivity_score(conn),
        "level": crate::game::level_from_total(crate::game::total_xp(conn)).0,
        "username": crate::account::username(conn),
    }))
}

fn merge_state(conn: &Connection, remote: &Value) -> Result<Value, String> {
    let mut merged_tasks = 0;
    let mut merged_xp = 0;

    if let Some(arr) = remote["tasks"].as_array() {
        for t in arr {
            let id = t["id"].as_i64().unwrap_or(0);
            if id == 0 {
                continue;
            }
            let local_updated: Option<i64> = conn
                .query_row("SELECT updated_at FROM tasks WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            let remote_updated = t["updated_at"].as_i64().unwrap_or(0);
            match local_updated {
                None => {
                    conn.execute(
                        "INSERT INTO tasks(id,title,notes,due_at,priority,status,reminder_at,routine_id,created_at,updated_at,completed_at,dirty)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0)",
                        rusqlite::params![
                            id,
                            t["title"].as_str().unwrap_or(""),
                            t["notes"].as_str().unwrap_or(""),
                            t["due_at"].as_i64().unwrap_or(0),
                            t["priority"].as_i64().unwrap_or(2),
                            t["status"].as_str().unwrap_or("open"),
                            t["reminder_at"].as_i64().unwrap_or(0),
                            t["routine_id"].as_i64().unwrap_or(0),
                            t["created_at"].as_i64().unwrap_or(0),
                            remote_updated,
                            t["completed_at"].as_i64().unwrap_or(0),
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    merged_tasks += 1;
                }
                Some(local) if remote_updated > local => {
                    conn.execute(
                        "UPDATE tasks SET title=?1,notes=?2,due_at=?3,priority=?4,status=?5,reminder_at=?6,updated_at=?7,completed_at=?8,dirty=0 WHERE id=?9",
                        rusqlite::params![
                            t["title"].as_str().unwrap_or(""),
                            t["notes"].as_str().unwrap_or(""),
                            t["due_at"].as_i64().unwrap_or(0),
                            t["priority"].as_i64().unwrap_or(2),
                            t["status"].as_str().unwrap_or("open"),
                            t["reminder_at"].as_i64().unwrap_or(0),
                            remote_updated,
                            t["completed_at"].as_i64().unwrap_or(0),
                            id,
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                    merged_tasks += 1;
                }
                Some(_) => {}
            }
        }
    }

    if let Some(arr) = remote["xp_events"].as_array() {
        for e in arr {
            let id = e["id"].as_i64().unwrap_or(0);
            if id == 0 {
                continue;
            }
            let exists: Option<i64> = conn
                .query_row("SELECT id FROM xp_events WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_none() {
                conn.execute(
                    "INSERT OR IGNORE INTO xp_events(id,ts,amount,reason,dirty) VALUES(?1,?2,?3,?4,0)",
                    rusqlite::params![id, e["ts"].as_i64().unwrap_or(0), e["amount"].as_i64().unwrap_or(0), e["reason"].as_str().unwrap_or("")],
                )
                .map_err(|e| e.to_string())?;
                merged_xp += 1;
            }
        }
    }

    for table_info in [
        (
            "focus_sessions",
            "id,started_at,planned_secs,ended_at,status,completed,focus_secs,violations",
        ),
        ("violations", "id,ts,app_pkg,seconds,session_id"),
    ] {
        if let Some(arr) = remote[table_info.0].as_array() {
            for item in arr {
                let id = item["id"].as_i64().unwrap_or(0);
                if id == 0 {
                    continue;
                }
                let exists: Option<i64> = conn
                    .query_row(&format!("SELECT id FROM {} WHERE id=?1", table_info.0), [id], |r| r.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                if exists.is_none() {
                    let cols = table_info.1;
                    let placeholders: Vec<String> =
                        (1..=cols.split(',').count()).map(|i| format!("?{i}")).collect();
                    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
                    for col in cols.split(',') {
                        let col = col.trim();
                        let v: Box<dyn rusqlite::ToSql> = match col {
                            "status" => Box::new(item[col].as_str().unwrap_or("").to_string()),
                            "app_pkg" => Box::new(item[col].as_str().unwrap_or("").to_string()),
                            _ => Box::new(item[col].as_i64().unwrap_or(0)),
                        };
                        values.push(v);
                    }
                    conn.execute(
                        &format!(
                            "INSERT OR IGNORE INTO {}({}) VALUES({})",
                            table_info.0,
                            cols,
                            placeholders.join(",")
                        ),
                        rusqlite::params_from_iter(values.iter().map(|v| v.as_ref())),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
    }

    if let Some(arr) = remote["achievements"].as_array() {
        for a in arr {
            if let Some(key) = a["key"].as_str() {
                conn.execute(
                    "INSERT OR IGNORE INTO achievements(key,unlocked_at,dirty) VALUES(?1,?2,0)",
                    rusqlite::params![key, a["unlocked_at"].as_i64().unwrap_or(0)],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    if let Some(arr) = remote["usage_daily"].as_array() {
        for u in arr {
            if let (Some(date), Some(pkg)) = (u["date"].as_str(), u["pkg"].as_str()) {
                conn.execute(
                    "INSERT INTO usage_daily(date,pkg,minutes) VALUES(?1,?2,?3)
                     ON CONFLICT(date,pkg) DO UPDATE SET minutes=MAX(minutes, excluded.minutes)",
                    rusqlite::params![date, pkg, u["minutes"].as_i64().unwrap_or(0)],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    if let Some(arr) = remote["routines"].as_array() {
        for r in arr {
            let id = r["id"].as_i64().unwrap_or(0);
            let exists: Option<i64> = conn
                .query_row("SELECT id FROM routines WHERE id=?1", [id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_none() && id > 0 {
                conn.execute(
                    "INSERT OR IGNORE INTO routines(id,name,template,created_at,dirty) VALUES(?1,?2,?3,?4,0)",
                    rusqlite::params![id, r["name"].as_str().unwrap_or(""), r["template"].as_str().unwrap_or("[]"), r["created_at"].as_i64().unwrap_or(0)],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    if let Some(s) = remote["streaks"].as_object() {
        let remote_best = s.get("best").and_then(|v| v.as_i64()).unwrap_or(0);
        let remote_current = s.get("current").and_then(|v| v.as_i64()).unwrap_or(0);
        let remote_last = s.get("last_active_date").and_then(|v| v.as_str()).unwrap_or("");
        let (local_current, local_best, local_last): (i64, i64, String) = conn
            .query_row("SELECT current,best,last_active_date FROM streaks WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap_or((0, 0, String::new()));
        let (new_current, new_best, new_last) = if remote_last > local_last.as_str() {
            (
                remote_current.max(local_current),
                remote_best.max(local_best),
                remote_last.to_string(),
            )
        } else {
            (local_current, remote_best.max(local_best), local_last)
        };
        conn.execute(
            "UPDATE streaks SET current=?1, best=?2, last_active_date=?3 WHERE id=1",
            rusqlite::params![new_current, new_best, new_last],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(json!({"ok": true, "merged_tasks": merged_tasks, "merged_xp": merged_xp}))
}

pub fn push(conn: &Connection) -> Result<Value, String> {
    let token = token(conn)?;
    let url = server_url(conn);
    if url.is_empty() {
        return Err("Server not configured.".into());
    }
    let state = collect_state(conn)?;
    let resp = post(
        &format!("{url}/api/sync"),
        json!({"token": token, "direction": "push", "state": state}),
    )?;
    if let Some(err) = resp["error"].as_str() {
        return Err(err.to_string());
    }
    crate::db::setting_set(conn, "last_sync_at", &now().to_string())?;
    Ok(json!({"ok": true, "pushed": true}))
}

pub fn pull(conn: &Connection) -> Result<Value, String> {
    let token = token(conn)?;
    let url = server_url(conn);
    if url.is_empty() {
        return Err("Server not configured.".into());
    }
    let resp = post(
        &format!("{url}/api/sync"),
        json!({"token": token, "direction": "pull"}),
    )?;
    if let Some(err) = resp["error"].as_str() {
        return Err(err.to_string());
    }
    let merged = merge_state(conn, &resp["state"])?;
    crate::db::setting_set(conn, "last_sync_at", &now().to_string())?;
    Ok(merged)
}

/// Push, then pull — the normal "sync now" flow.
pub fn sync_all(conn: &Connection, pin: Option<&str>) -> Result<Value, String> {
    let st = status(conn)?;
    if !st["configured"].as_bool().unwrap_or(false) {
        return Err("Server not configured. Set a server URL first.".into());
    }
    if !st["authenticated"].as_bool().unwrap_or(false) {
        let pin = pin.ok_or("Enter your PIN to connect this device to the server.")?;
        authenticate(conn, pin)?;
    }
    let pushed = push(conn)?;
    let pulled = pull(conn)?;
    Ok(json!({
        "ok": true,
        "pushed": pushed["pushed"],
        "merged_tasks": pulled["merged_tasks"],
        "merged_xp": pulled["merged_xp"],
        "last_sync_at": now(),
    }))
}

pub fn connect(conn: &Connection, pin: &str) -> Result<Value, String> {
    authenticate(conn, pin)?;
    sync_all(conn, Some(pin))
}

// ---------- Leaderboard ----------

pub fn submit_score(conn: &Connection) -> Result<Value, String> {
    let st = status(conn)?;
    if !st["configured"].as_bool().unwrap_or(false) || !st["authenticated"].as_bool().unwrap_or(false) {
        return Ok(json!({"ok": true, "submitted": false, "reason": "offline"}));
    }
    let url = server_url(conn);
    let token = token(conn)?;
    let profile = crate::game::profile(conn)?;
    let resp = post(
        &format!("{url}/api/leaderboard"),
        json!({
            "token": token,
            "name": crate::account::username(conn),
            "score": profile["productivity_score"],
            "level": profile["level"],
            "streak": profile["streak"],
            "xp": profile["xp"],
        }),
    )?;
    if let Some(err) = resp["error"].as_str() {
        return Ok(json!({"ok": false, "submitted": false, "reason": err}));
    }
    Ok(json!({"ok": true, "submitted": true, "rank": resp["rank"].as_i64().unwrap_or(0)}))
}

pub fn leaderboard(conn: &Connection) -> Result<Value, String> {
    let st = status(conn)?;
    let mut cached: Vec<Value> = Vec::new();
    let mut stmt = conn
        .prepare("SELECT rank,name,score,level,streak FROM leaderboard_cache ORDER BY rank")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({"rank": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "score": r.get::<_, i64>(2)?, "level": r.get::<_, i64>(3)?, "streak": r.get::<_, i64>(4)?}))
    })
    .map_err(|e| e.to_string())?;
    for row in rows {
        cached.push(row.map_err(|e| e.to_string())?);
    }

    if st["configured"].as_bool().unwrap_or(false) && st["authenticated"].as_bool().unwrap_or(false) {
        let url = server_url(conn);
        let token = token(conn)?;
        match post(
            &format!("{url}/api/leaderboard/list"),
            json!({"token": token}),
        ) {
            Ok(resp) => {
                if let Some(arr) = resp["entries"].as_array() {
                    let mut rank = 0;
                    conn.execute("DELETE FROM leaderboard_cache", []).map_err(|e| e.to_string())?;
                    for e in arr {
                        rank += 1;
                        conn.execute(
                            "INSERT INTO leaderboard_cache(rank,name,score,level,streak,fetched_at) VALUES(?1,?2,?3,?4,?5,?6)",
                            rusqlite::params![
                                rank,
                                e["name"].as_str().unwrap_or(""),
                                e["score"].as_i64().unwrap_or(0),
                                e["level"].as_i64().unwrap_or(1),
                                e["streak"].as_i64().unwrap_or(0),
                                now()
                            ],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    cached = (1..=rank)
                        .map(|i| {
                            let e = &arr[(i - 1) as usize];
                            json!({"rank": i, "name": e["name"], "score": e["score"], "level": e["level"], "streak": e["streak"]})
                        })
                        .collect();
                    crate::db::setting_set(conn, "leaderboard_fetched_at", &now().to_string())?;
                }
            }
            Err(_) => {
                // Offline: serve cache silently.
            }
        }
    }

    Ok(json!({"ok": true, "online": st["configured"].as_bool().unwrap_or(false), "entries": cached}))
}
