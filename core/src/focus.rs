use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

#[derive(serde::Deserialize)]
pub struct StartInput {
    pub minutes: Option<i64>,
    pub strict: Option<bool>,
}

fn active_row(conn: &Connection) -> Result<Option<Value>, String> {
    conn.query_row(
        "SELECT id,started_at,planned_secs,violations FROM focus_sessions WHERE status='active'",
        [],
        |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "started_at": r.get::<_, i64>(1)?,
                "planned_secs": r.get::<_, i64>(2)?,
                "violations": r.get::<_, i64>(3)?,
            }))
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn last_session(conn: &Connection) -> Result<Option<(i64, i64, i64)>, String> {
    // (ended_at, completed, violations)
    conn.query_row(
        "SELECT ended_at, completed, violations FROM focus_sessions
         WHERE status<>'active' ORDER BY ended_at DESC LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn cooldown_secs(completed: bool) -> i64 {
    if completed {
        60 // 1 minute breather after a completed session
    } else {
        600 // 10 minutes after an aborted session
    }
}

pub fn status(conn: &Connection) -> Result<Value, String> {
    let active = active_row(conn)?;
    let last = last_session(conn)?;
    let now_ts = now();

    let mut cooldown_until = 0i64;
    if let Some((ended_at, completed, _)) = last {
        let cd = ended_at + cooldown_secs(completed != 0);
        if cd > now_ts {
            cooldown_until = cd;
        }
    }

    if let Some(a) = active {
        let started = a["started_at"].as_i64().unwrap_or(0);
        let planned = a["planned_secs"].as_i64().unwrap_or(0);
        let ends_at = started + planned;
        let remaining = (ends_at - now_ts).max(0);
        let elapsed = (now_ts - started).max(0);
        // Auto-finalize if the session time already ran out.
        if remaining == 0 {
            return finalize(conn, a["id"].as_i64().unwrap_or(0), true);
        }
        return Ok(json!({
            "ok": true,
            "active": true,
            "session_id": a["id"],
            "started_at": started,
            "planned_secs": planned,
            "ends_at": ends_at,
            "remaining_secs": remaining,
            "elapsed_secs": elapsed,
            "violations": a["violations"],
            "cooldown_until": cooldown_until,
            "can_start": false,
        }));
    }

    Ok(json!({
        "ok": true,
        "active": false,
        "session_id": 0,
        "remaining_secs": 0,
        "cooldown_until": cooldown_until,
        "can_start": cooldown_until == 0,
        "cooldown_remaining_secs": (cooldown_until - now_ts).max(0),
    }))
}

pub fn start(conn: &Connection, input: &StartInput) -> Result<Value, String> {
    if active_row(conn)?.is_some() {
        return Err("A focus session is already running".into());
    }
    let st = status(conn)?;
    if !st["can_start"].as_bool().unwrap_or(false) {
        let wait = st["cooldown_remaining_secs"].as_i64().unwrap_or(0);
        return Err(format!("Cooldown active. Wait {} seconds.", wait));
    }
    let minutes = input.minutes.unwrap_or(25).clamp(1, 480);
    let strict = input.strict.unwrap_or(true);
    let ts = now();
    conn.execute(
        "INSERT INTO focus_sessions(started_at,planned_secs,status,dirty) VALUES(?1,?2,'active',1)",
        rusqlite::params![ts, minutes * 60],
    )
    .map_err(|e| format!("start focus: {e}"))?;
    let id = conn.last_insert_rowid();
    crate::db::meta_set(conn, "focus_strict", if strict { "1" } else { "0" })?;
    let mut st = status(conn)?;
    st["session_id"] = json!(id);
    st["strict"] = json!(strict);
    Ok(st)
}

pub fn finalize(conn: &Connection, session_id: i64, auto: bool) -> Result<Value, String> {
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT started_at, planned_secs, violations FROM focus_sessions WHERE id=?1 AND status='active'",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let (started, planned, violations) = row.ok_or("No active focus session")?;
    let ts = now();
    let focus_secs = (ts - started).min(planned).max(0);
    let completed = focus_secs >= planned - 2; // allow 2s clock skew
    let minutes = focus_secs / 60;

    conn.execute(
        "UPDATE focus_sessions SET ended_at=?1, status='done', completed=?2, focus_secs=?3, dirty=1 WHERE id=?4",
        rusqlite::params![ts, if completed { 1 } else { 0 }, focus_secs, session_id],
    )
    .map_err(|e| e.to_string())?;

    let mut xp_gained = 0i64;
    if completed {
        xp_gained = minutes * 5;
        if violations == 0 {
            xp_gained += 10; // clean-session bonus
        }
        crate::game::award_xp(conn, xp_gained, "focus_session")?;
        crate::game::bump_mission(conn, "focus_minutes", minutes as i64)?;
        crate::game::bump_mission(conn, "focus_sessions", 1)?;
        if violations == 0 {
            crate::game::bump_mission(conn, "clean_focus", 1)?;
        }
        crate::game::touch_streak(conn)?;
        conn.execute(
            "INSERT INTO focus_history_daily(date,minutes) VALUES(?1,?2)
             ON CONFLICT(date) DO UPDATE SET minutes=minutes+excluded.minutes",
            rusqlite::params![today(), minutes],
        )
        .map_err(|e| e.to_string())?;
    } else if auto {
        // Ran out of clock but not marked complete (shouldn't normally happen).
        crate::game::award_xp(conn, minutes * 3, "focus_partial")?;
        xp_gained = minutes * 3;
    }

    let result = json!({
        "ok": true,
        "completed": completed,
        "auto": auto,
        "focus_minutes": minutes,
        "violations": violations,
        "xp_gained": xp_gained,
        "strict": crate::db::meta_get(conn, "focus_strict").unwrap_or_else(|| "1".into()) == "1",
    });
    let _ = crate::game::check_achievements(conn);
    Ok(result)
}

pub fn abort(conn: &Connection, force: bool) -> Result<Value, String> {
    let session = active_row(conn)?.ok_or("No active focus session")?;
    let id = session["id"].as_i64().unwrap_or(0);
    let strict = crate::db::meta_get(conn, "focus_strict").unwrap_or_else(|| "1".into()) == "1";
    if strict && !force {
        return Err(
            "This is a STRICT session. Aborting will cost you XP and start a long cooldown. Send force=true to confirm."
                .into(),
        );
    }
    let started = session["started_at"].as_i64().unwrap_or(0);
    let ts = now();
    let focus_secs = (ts - started).max(0);
    conn.execute(
        "UPDATE focus_sessions SET ended_at=?1, status='aborted', completed=0, focus_secs=?2, dirty=1 WHERE id=?3",
        rusqlite::params![ts, focus_secs, id],
    )
    .map_err(|e| e.to_string())?;
    let penalty = if strict { 15 } else { 0 };
    if penalty > 0 {
        crate::game::award_xp(conn, -penalty, "focus_aborted")?;
    }
    Ok(json!({
        "ok": true,
        "aborted": true,
        "xp_penalty": penalty,
        "focus_minutes": focus_secs / 60,
    }))
}

/// Called by the monitoring service when a blocked/distraction app is detected.
pub fn report_violation(conn: &Connection, app_pkg: &str, seconds: i64) -> Result<Value, String> {
    let ts = now();
    let session_id = active_row(conn)?
        .map(|s| s["id"].as_i64().unwrap_or(0))
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO violations(ts,app_pkg,seconds,session_id,counted,dirty) VALUES(?1,?2,?3,?4,0,1)",
        rusqlite::params![ts, app_pkg, seconds.max(1), session_id],
    )
    .map_err(|e| format!("insert violation: {e}"))?;

    let mut penalty = 0i64;
    if session_id > 0 {
        conn.execute(
            "UPDATE focus_sessions SET violations=violations+1 WHERE id=?1",
            [session_id],
        )
        .map_err(|e| e.to_string())?;
        penalty = 3;
        crate::game::award_xp(conn, -penalty, "distraction")?;
    }
    Ok(json!({"ok": true, "xp_penalty": penalty, "session_id": session_id}))
}

pub fn violation_stats(conn: &Connection) -> (i64, i64) {
    let today_count = conn
        .query_row(
            "SELECT COUNT(*) FROM violations WHERE ts >= ?1",
            [start_of_today()],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    let all = conn
        .query_row("SELECT COUNT(*) FROM violations", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0);
    (today_count, all)
}

pub fn start_of_today() -> i64 {
    chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp()
}
