use rusqlite::Connection;
use serde_json::{json, Value};

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

pub fn start_of_today() -> i64 {
    chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp()
}

#[derive(serde::Deserialize)]
pub struct UsageEntry {
    pub pkg: String,
    pub minutes: i64,
    pub date: Option<String>,
}

/// Kotlin usage collector pushes aggregated screen-time buckets here.
pub fn record_usage(conn: &Connection, entries: &[UsageEntry]) -> Result<Value, String> {
    let mut total = 0i64;
    for e in entries {
        let date = e.date.clone().unwrap_or_else(today);
        let minutes = e.minutes.clamp(0, 24 * 60);
        conn.execute(
            "INSERT INTO usage_daily(date,pkg,minutes) VALUES(?1,?2,?3)
             ON CONFLICT(date,pkg) DO UPDATE SET minutes=MAX(minutes, excluded.minutes)",
            rusqlite::params![date, e.pkg, minutes],
        )
        .map_err(|e| format!("usage: {e}"))?;
        total += minutes;
    }
    Ok(json!({"ok": true, "recorded_minutes": total}))
}

pub fn screen_time_today(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COALESCE(SUM(minutes),0) FROM usage_daily WHERE date=?1",
        [&today()],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
}

pub fn screen_time_week(conn: &Connection) -> i64 {
    let since = (chrono::Utc::now() - chrono::Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    conn.query_row(
        "SELECT COALESCE(SUM(minutes),0) FROM usage_daily WHERE date>=?1",
        [&since],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
}

pub fn focus_minutes_today(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COALESCE(SUM(minutes),0) FROM focus_history_daily WHERE date=?1",
        [&today()],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
}

pub fn focus_minutes_week(conn: &Connection) -> i64 {
    let since = (chrono::Utc::now() - chrono::Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    conn.query_row(
        "SELECT COALESCE(SUM(minutes),0) FROM focus_history_daily WHERE date>=?1",
        [&since],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
}

pub fn tasks_done_on(conn: &Connection, day_start: i64, day_end: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM tasks WHERE status='done' AND completed_at>=?1 AND completed_at<?2",
        rusqlite::params![day_start, day_end],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub fn tasks_done_today(conn: &Connection) -> i64 {
    tasks_done_on(conn, start_of_today(), now())
}

pub fn tasks_due_today(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM tasks WHERE status='open' AND due_at>0 AND due_at>=?1 AND due_at<?2",
        rusqlite::params![start_of_today(), start_of_today() + 86400],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// Productivity score 0-100.
/// - 40 pts: tasks completed vs. due today (or vs. 2 if nothing due)
/// - 35 pts: focus minutes vs. 45 min goal
/// - 25 pts: distraction-free behaviour (deductions per violation, small screen-time penalty)
pub fn productivity_score(conn: &Connection) -> i64 {
    let due = tasks_due_today(conn);
    let done = tasks_done_today(conn);
    let target = due.max(2);
    let task_part = ((done as f64 / target as f64) * 40.0).min(40.0);

    let focus = focus_minutes_today(conn);
    let focus_part = ((focus as f64 / 45.0) * 35.0).min(35.0);

    let (violations_today, _) = crate::focus::violation_stats(conn);
    let screen = screen_time_today(conn);
    let mut behaviour = 25.0 - (violations_today as f64 * 5.0);
    if screen > 120 {
        behaviour -= ((screen - 120) as f64 / 30.0) * 3.0;
    }
    behaviour = behaviour.clamp(0.0, 25.0);

    (task_part + focus_part + behaviour).round().clamp(0.0, 100.0) as i64
}

fn last7_days(conn: &Connection) -> Vec<Value> {
    let mut out = Vec::new();
    for i in (0..7).rev() {
        let day = (chrono::Utc::now() - chrono::Duration::days(i)).format("%Y-%m-%d").to_string();
        let focus: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(minutes),0) FROM focus_history_daily WHERE date=?1",
                [&day],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let screen: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(minutes),0) FROM usage_daily WHERE date=?1",
                [&day],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let done: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE status='done' AND date(completed_at,'unixepoch')=?1",
                [&day],
                |r| r.get(0),
            )
            .unwrap_or(0);
        out.push(json!({"date": day, "focus_min": focus, "screen_min": screen, "tasks_done": done}));
    }
    out
}

pub fn overview(conn: &Connection) -> Result<Value, String> {
    let (violations_today, violations_all) = crate::focus::violation_stats(conn);
    let top_apps = top_apps(conn, 5);
    let score = productivity_score(conn);
    Ok(json!({
        "ok": true,
        "date": today(),
        "focus_min_today": focus_minutes_today(conn),
        "focus_min_week": focus_minutes_week(conn),
        "screen_min_today": screen_time_today(conn),
        "screen_min_week": screen_time_week(conn),
        "tasks_done_today": tasks_done_today(conn),
        "tasks_due_today": tasks_due_today(conn),
        "tasks_open": crate::tasks::open_count(conn),
        "tasks_overdue": crate::tasks::overdue_count(conn),
        "violations_today": violations_today,
        "violations_all": violations_all,
        "productivity_score": score,
        "last7": last7_days(conn),
        "top_apps": top_apps,
    }))
}

pub fn top_apps(conn: &Connection, limit: i64) -> Vec<Value> {
    let mut out = Vec::new();
    let since = (chrono::Utc::now() - chrono::Duration::days(7))
        .format("%Y-%m-%d")
        .to_string();
    let mut stmt = match conn.prepare(
        "SELECT pkg, SUM(minutes) as m FROM usage_daily WHERE date>=?1 GROUP BY pkg ORDER BY m DESC LIMIT ?2",
    ) {
        Ok(s) => s,
        Err(_) => return out,
    };
    if let Ok(rows) = stmt.query_map(rusqlite::params![since, limit], |r| {
        Ok(json!({"pkg": r.get::<_, String>(0)?, "minutes": r.get::<_, i64>(1)?}))
    }) {
        for row in rows.flatten() {
            out.push(row);
        }
    }
    out
}

pub fn screen_report(conn: &Connection, range: &str) -> Result<Value, String> {
    let days = if range == "week" { 7 } else { 1 };
    let mut apps: Vec<(String, i64)> = Vec::new();
    let since = (chrono::Utc::now() - chrono::Duration::days(days - 1))
        .format("%Y-%m-%d")
        .to_string();
    let mut stmt = conn
        .prepare(
            "SELECT pkg, SUM(minutes) FROM usage_daily WHERE date>=?1 GROUP BY pkg ORDER BY SUM(minutes) DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([&since], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (pkg, mins): (String, i64) = row.map_err(|e| e.to_string())?;
        apps.push((pkg, mins));
    }
    let total: i64 = apps.iter().map(|a| a.1).sum();
    let productives = [
        "com.android.chrome",
        "org.mozilla.firefox",
        "com.android.browser",
        "com.microsoft.office.outlook",
        "com.google.android.apps.docs",
        "com.notion.id",
        "com.todoist",
        "org.torproject.torbrowser",
    ];
    let productive_min: i64 = apps
        .iter()
        .filter(|a| productives.contains(&a.0.as_str()))
        .map(|a| a.1)
        .sum();
    Ok(json!({
        "ok": true,
        "range": range,
        "total_minutes": total,
        "productive_minutes": productive_min,
        "apps": apps.iter().take(15).map(|(p, m)| json!({"pkg": p, "minutes": m})).collect::<Vec<_>>(),
        "focus_minutes": if range == "week" { focus_minutes_week(conn) } else { focus_minutes_today(conn) },
    }))
}

/// Rule-based, offline task & behaviour recommendations.
pub fn recommendations(conn: &Connection) -> Result<Value, String> {
    let mut out: Vec<Value> = Vec::new();
    let overdue = crate::tasks::overdue_count(conn);
    let due_soon = crate::tasks::due_within(conn, 24 * 3600);
    let open = crate::tasks::open_count(conn);
    let focus_today = focus_minutes_today(conn);
    let screen = screen_time_today(conn);
    let (violations_today, _) = crate::focus::violation_stats(conn);
    let profile = crate::game::profile(conn)?;
    let streak = profile["streak"].as_i64().unwrap_or(0);
    let streak_at_risk = profile["streak_at_risk"].as_bool().unwrap_or(false);
    let score = productivity_score(conn);

    if overdue > 0 {
        out.push(json!({
            "icon": "overdue",
            "title": format!("{overdue} overdue task{}", if overdue == 1 { "" } else { "s" }),
            "detail": "Finish the oldest one first to stop the pile-up.",
            "action": "tasks"
        }));
    }
    if due_soon > 0 {
        out.push(json!({
            "icon": "soon",
            "title": format!("{due_soon} task{} due within 24 hours", if due_soon == 1 { "" } else { "s" }),
            "detail": "Open the task list and set aside time now.",
            "action": "tasks"
        }));
    }
    if focus_today < 20 {
        out.push(json!({
            "icon": "focus",
            "title": "You haven't focused much today",
            "detail": format!("Only {focus_today} focus minutes so far. A 25-minute session is a good start."),
            "action": "focus"
        }));
    }
    if screen > 90 {
        out.push(json!({
            "icon": "screen",
            "title": format!("Screen time is {screen} minutes today"),
            "detail": "Turn on Strict Mode to block your biggest distraction apps.",
            "action": "strict"
        }));
    }
    if violations_today > 0 {
        out.push(json!({
            "icon": "violation",
            "title": format!("{violations_today} distraction{}", if violations_today == 1 { "" } else { "s" } ),
            "detail": "Every distraction costs XP. Try a shorter, strict session next.",
            "action": "focus"
        }));
    }
    if streak_at_risk && streak > 0 {
        out.push(json!({
            "icon": "streak",
            "title": format!("Your {streak}-day streak is at risk!"),
            "detail": "Complete one task or one focus session today to keep it alive.",
            "action": "tasks"
        }));
    }
    if open == 0 {
        out.push(json!({
            "icon": "clear",
            "title": "No open tasks",
            "detail": "Add tomorrow's tasks now so you start with a clear plan.",
            "action": "tasks"
        }));
    }
    if score < 50 {
        out.push(json!({
            "icon": "score",
            "title": format!("Productivity score is {score}/100"),
            "detail": "Two tasks plus one focus session usually pushes this above 70.",
            "action": "home"
        }));
    }
    if out.is_empty() {
        out.push(json!({
            "icon": "good",
            "title": "You're on track",
            "detail": "Keep going — maintain your streak with one more task.",
            "action": "tasks"
        }));
    }
    Ok(json!({"ok": true, "recommendations": out}))
}
