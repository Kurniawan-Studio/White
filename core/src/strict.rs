use rusqlite::Connection;
use serde_json::{json, Value};

#[derive(serde::Deserialize)]
pub struct StrictInput {
    pub enabled: Option<bool>,
    pub mode: Option<String>,
    pub blocklist: Option<Vec<String>>,
}

pub fn get(conn: &Connection) -> Result<Value, String> {
    let (enabled, mode, blocklist): (i64, String, String) = conn
        .query_row(
            "SELECT enabled, mode, blocklist FROM strict WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((0, "focus_only".into(), "[]".into()));
    let list: Vec<String> = serde_json::from_str(&blocklist).unwrap_or_default();
    Ok(json!({
        "ok": true,
        "enabled": enabled == 1,
        "mode": mode,
        "blocklist": list,
    }))
}

pub fn set(conn: &Connection, input: &StrictInput) -> Result<Value, String> {
    let current = get(conn)?;
    let enabled = input.enabled.unwrap_or(current["enabled"].as_bool().unwrap_or(false));
    let mode = input
        .mode
        .clone()
        .filter(|m| m == "always" || m == "focus_only")
        .unwrap_or_else(|| current["mode"].as_str().unwrap_or("focus_only").to_string());
    let blocklist = input
        .blocklist
        .clone()
        .unwrap_or_else(|| {
            current["blocklist"]
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default()
        });
    let json_list = serde_json::to_string(&blocklist).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE strict SET enabled=?1, mode=?2, blocklist=?3, dirty=1 WHERE id=1",
        rusqlite::params![if enabled { 1 } else { 0 }, mode, json_list],
    )
    .map_err(|e| format!("strict set: {e}"))?;
    get(conn)
}

/// Should `pkg` be blocked right now? `focus_active` comes from the service.
pub fn should_block(conn: &Connection, pkg: &str, focus_active: bool) -> Result<Value, String> {
    let st = get(conn)?;
    let enabled = st["enabled"].as_bool().unwrap_or(false);
    let mode = st["mode"].as_str().unwrap_or("focus_only").to_string();
    let blocked_list: Vec<String> = st["blocklist"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();

    let focus_strict = crate::db::meta_get(conn, "focus_strict").unwrap_or_else(|| "1".into()) == "1";
    let applies = enabled && (mode == "always" || (focus_active && focus_strict));
    let is_blocked = applies && blocked_list.iter().any(|b| b == pkg);

    // Never block our own package (own_package is set by the Android app at startup).
    let own = crate::db::setting_get(conn, "own_package", "");
    let is_blocked = is_blocked && (own.is_empty() || pkg != own);

    Ok(json!({
        "ok": true,
        "blocked": is_blocked,
        "applies": applies,
        "pkg": pkg,
    }))
}
