use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn today() -> String {
    chrono::Utc::now().format("%Y-%m-%d").to_string()
}

pub fn yesterday() -> String {
    (chrono::Utc::now() - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string()
}

/// XP required to go from `level` to `level + 1`.
pub fn xp_for_next(level: i64) -> i64 {
    100 + (level - 1) * 50
}

pub fn level_from_total(xp: i64) -> (i64, i64, i64) {
    let mut level = 1i64;
    let mut remaining = xp.max(0);
    loop {
        let need = xp_for_next(level);
        if remaining >= need {
            remaining -= need;
            level += 1;
        } else {
            return (level, remaining, need);
        }
    }
}

pub fn total_xp(conn: &Connection) -> i64 {
    conn.query_row("SELECT COALESCE(SUM(amount),0) FROM xp_events", [], |r| r.get(0))
        .unwrap_or(0)
        .max(0)
}

pub fn award_xp(conn: &Connection, amount: i64, reason: &str) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO xp_events(ts,amount,reason,dirty) VALUES(?1,?2,?3,1)",
        rusqlite::params![now(), amount, reason],
    )
    .map_err(|e| format!("award xp: {e}"))?;
    Ok(total_xp(conn))
}

pub fn touch_streak(conn: &Connection) -> Result<(), String> {
    let t = today();
    let (current, best, last): (i64, i64, String) = conn
        .query_row(
            "SELECT current,best,last_active_date FROM streaks WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or((0, 0, String::new()));
    if last == t {
        return Ok(());
    }
    let new_current = if last == yesterday() { current + 1 } else { 1 };
    let new_best = best.max(new_current);
    conn.execute(
        "UPDATE streaks SET current=?1, best=?2, last_active_date=?3 WHERE id=1",
        rusqlite::params![new_current, new_best, t],
    )
    .map_err(|e| format!("streak: {e}"))?;
    Ok(())
}

// ---------- Daily missions ----------

struct MissionDef {
    key: &'static str,
    title: &'static str,
    target: i64,
    reward: i64,
}

fn mission_defs() -> Vec<MissionDef> {
    vec![
        MissionDef { key: "complete_tasks", title: "Complete 2 tasks", target: 2, reward: 40 },
        MissionDef { key: "focus_minutes", title: "Focus for 20 minutes", target: 20, reward: 40 },
        MissionDef { key: "clean_focus", title: "Finish a focus session with 0 distractions", target: 1, reward: 30 },
    ]
}

pub fn init_daily(conn: &Connection) -> Result<(), String> {
    let t = today();
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM missions WHERE date=?1", [&t], |r| r.get(0))
        .unwrap_or(0);
    if count == 0 {
        for m in mission_defs() {
            conn.execute(
                "INSERT OR IGNORE INTO missions(date,key,title,target,progress,reward,done,claimed)
                 VALUES(?1,?2,?3,?4,0,?5,0,0)",
                rusqlite::params![t, m.key, m.title, m.target, m.reward],
            )
            .map_err(|e| format!("mission insert: {e}"))?;
        }
    }
    Ok(())
}

pub fn bump_mission(conn: &Connection, key: &str, amount: i64) -> Result<(), String> {
    init_daily(conn)?;
    let t = today();
    conn.execute(
        "UPDATE missions SET progress = MIN(target, progress + ?1), done = CASE WHEN progress + ?1 >= target THEN 1 ELSE 0 END
         WHERE date=?2 AND key=?3",
        rusqlite::params![amount, t, key],
    )
    .map_err(|e| format!("bump mission: {e}"))?;

    // Auto-claim rewards when a mission flips to done.
    let newly_done: Option<(i64, i64)> = conn
        .query_row(
            "SELECT reward, done FROM missions WHERE date=?1 AND key=?2",
            rusqlite::params![t, key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .filter(|(_, done)| *done == 1);
    if let Some((reward, _)) = newly_done {
        let claimed: i64 = conn
            .query_row(
                "SELECT claimed FROM missions WHERE date=?1 AND key=?2",
                rusqlite::params![t, key],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if claimed == 0 {
            conn.execute(
                "UPDATE missions SET claimed=1 WHERE date=?1 AND key=?2",
                rusqlite::params![t, key],
            )
            .map_err(|e| e.to_string())?;
            award_xp(conn, reward, "daily_mission")?;
        }
    }
    Ok(())
}

pub fn missions(conn: &Connection) -> Result<Value, String> {
    init_daily(conn)?;
    let t = today();
    let mut out = Vec::new();
    let mut stmt = conn
        .prepare("SELECT key,title,target,progress,reward,done,claimed FROM missions WHERE date=?1")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([&t], |r| {
            Ok(json!({
                "key": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "target": r.get::<_, i64>(2)?,
                "progress": r.get::<_, i64>(3)?,
                "reward": r.get::<_, i64>(4)?,
                "done": r.get::<_, i64>(5)? == 1,
                "claimed": r.get::<_, i64>(6)? == 1,
            }))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    let done = out.iter().filter(|m| m["done"].as_bool().unwrap_or(false)).count();
    Ok(json!({"ok": true, "date": t, "missions": out, "done_count": done, "total": out.len()}))
}

// ---------- Achievements ----------

struct AchDef {
    key: &'static str,
    title: &'static str,
    desc: &'static str,
}

fn achievement_defs() -> Vec<AchDef> {
    vec![
        AchDef { key: "first_task", title: "First Step", desc: "Complete your first task" },
        AchDef { key: "ten_tasks", title: "Getting Serious", desc: "Complete 10 tasks" },
        AchDef { key: "hundred_tasks", title: "Machine", desc: "Complete 100 tasks" },
        AchDef { key: "first_focus", title: "Locked In", desc: "Finish your first focus session" },
        AchDef { key: "focus_10h", title: "Deep Worker", desc: "10 hours of completed focus" },
        AchDef { key: "streak_7", title: "Week Warrior", desc: "7-day streak" },
        AchDef { key: "streak_30", title: "Iron Habit", desc: "30-day streak" },
        AchDef { key: "level_5", title: "Rising", desc: "Reach level 5" },
        AchDef { key: "level_10", title: "Elite", desc: "Reach level 10" },
        AchDef { key: "perfect_day", title: "Perfect Day", desc: "Score 90+ in a day" },
        AchDef { key: "no_distraction", title: "Unbreakable", desc: "Complete a 30+ min session with 0 distractions" },
        AchDef { key: "missions_all", title: "Mission Master", desc: "Complete all daily missions" },
    ]
}

pub fn check_achievements(conn: &Connection) -> Result<Vec<Value>, String> {
    let mut unlocked = Vec::new();
    let xp = total_xp(conn);
    let (level, _, _) = level_from_total(xp);
    let (_streak, best, _): (i64, i64, String) = conn
        .query_row("SELECT current,best,last_active_date FROM streaks WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap_or((0, 0, String::new()));
    let done_tasks: i64 = conn
        .query_row("SELECT COUNT(*) FROM tasks WHERE status='done'", [], |r| r.get(0))
        .unwrap_or(0);
    let focus_done: i64 = conn
        .query_row("SELECT COUNT(*) FROM focus_sessions WHERE completed=1", [], |r| r.get(0))
        .unwrap_or(0);
    let focus_secs: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(focus_secs),0) FROM focus_sessions WHERE completed=1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let long_clean: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM focus_sessions WHERE completed=1 AND violations=0 AND focus_secs>=1800",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let score = crate::stats::productivity_score(conn);
    let missions_all: i64 = {
        let (done, total) = missions(conn).map(|m| {
            (
                m["done_count"].as_i64().unwrap_or(0),
                m["total"].as_i64().unwrap_or(0),
            )
        })?;
        if total > 0 && done == total { 1 } else { 0 }
    };

    let mut checks: Vec<(&str, bool)> = vec![
        ("first_task", done_tasks >= 1),
        ("ten_tasks", done_tasks >= 10),
        ("hundred_tasks", done_tasks >= 100),
        ("first_focus", focus_done >= 1),
        ("focus_10h", focus_secs >= 10 * 3600),
        ("streak_7", best >= 7),
        ("streak_30", best >= 30),
        ("level_5", level >= 5),
        ("level_10", level >= 10),
        ("perfect_day", score >= 90),
        ("no_distraction", long_clean >= 1),
        ("missions_all", missions_all == 1),
    ];
    checks.sort_unstable_by_key(|(k, _)| *k);

    for (key, met) in checks {
        if !met {
            continue;
        }
        let exists: Option<String> = conn
            .query_row("SELECT key FROM achievements WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            conn.execute(
                "INSERT INTO achievements(key,unlocked_at,dirty) VALUES(?1,?2,1)",
                rusqlite::params![key, now()],
            )
            .map_err(|e| e.to_string())?;
            award_xp(conn, 25, "achievement")?;
            if let Some(def) = achievement_defs().iter().find(|d| d.key == key) {
                unlocked.push(json!({"key": def.key, "title": def.title, "desc": def.desc}));
            }
        }
    }
    Ok(unlocked)
}

pub fn achievements(conn: &Connection) -> Result<Value, String> {
    let mut out = Vec::new();
    for def in achievement_defs() {
        let unlocked_at: Option<i64> = conn
            .query_row(
                "SELECT unlocked_at FROM achievements WHERE key=?1",
                [def.key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        out.push(json!({
            "key": def.key,
            "title": def.title,
            "desc": def.desc,
            "unlocked": unlocked_at.is_some(),
            "unlocked_at": unlocked_at.unwrap_or(0),
        }));
    }
    Ok(json!({"ok": true, "achievements": out}))
}

pub fn profile(conn: &Connection) -> Result<Value, String> {
    init_daily(conn)?;
    let xp = total_xp(conn);
    let (level, into, need) = level_from_total(xp);
    let (current, best, last): (i64, i64, String) = conn
        .query_row("SELECT current,best,last_active_date FROM streaks WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap_or((0, 0, String::new()));
    let unlocked: i64 = conn
        .query_row("SELECT COUNT(*) FROM achievements", [], |r| r.get(0))
        .unwrap_or(0);
    let score = crate::stats::productivity_score(conn);
    let missions_done: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM missions WHERE date=?1 AND done=1",
            [&today()],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(json!({
        "ok": true,
        "username": crate::account::username(conn),
        "xp": xp,
        "level": level,
        "xp_into_level": into,
        "xp_needed": need,
        "streak": current,
        "best_streak": best,
        "last_active_date": last,
        "streak_at_risk": last != today() && current > 0,
        "achievements_unlocked": unlocked,
        "achievements_total": achievement_defs().len(),
        "productivity_score": score,
        "missions_done": missions_done,
    }))
}
