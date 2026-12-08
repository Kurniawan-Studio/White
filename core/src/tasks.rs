use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use serde::Deserialize;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Deserialize)]
pub struct TaskInput {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub due_at: Option<i64>,
    pub priority: Option<i64>,
    pub reminder_at: Option<i64>,
}

const COLS: &str = "id,title,notes,due_at,priority,status,reminder_at,routine_id,created_at,updated_at,completed_at";

pub fn list(conn: &Connection, include_done: bool) -> Result<Value, String> {
    let now_ts = now();
    let mut tasks = Vec::new();
    if include_done {
        let mut stmt = conn
            .prepare(&format!("SELECT {COLS} FROM tasks ORDER BY (status='done'), due_at=0, due_at, priority DESC, id DESC"))
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "notes": r.get::<_, String>(2)?,
                "due_at": r.get::<_, i64>(3)?,
                "priority": r.get::<_, i64>(4)?,
                "status": r.get::<_, String>(5)?,
                "reminder_at": r.get::<_, i64>(6)?,
                "routine_id": r.get::<_, i64>(7)?,
                "created_at": r.get::<_, i64>(8)?,
                "updated_at": r.get::<_, i64>(9)?,
                "completed_at": r.get::<_, i64>(10)?,
            }))
        })
        .map_err(|e| e.to_string())?;
        for row in rows {
            tasks.push(row.map_err(|e| e.to_string())?);
        }
    } else {
        let mut stmt = conn
            .prepare(&format!("SELECT {COLS} FROM tasks WHERE status='open' ORDER BY due_at=0, due_at, priority DESC, id DESC"))
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "notes": r.get::<_, String>(2)?,
                "due_at": r.get::<_, i64>(3)?,
                "priority": r.get::<_, i64>(4)?,
                "status": r.get::<_, String>(5)?,
                "reminder_at": r.get::<_, i64>(6)?,
                "routine_id": r.get::<_, i64>(7)?,
                "created_at": r.get::<_, i64>(8)?,
                "updated_at": r.get::<_, i64>(9)?,
                "completed_at": r.get::<_, i64>(10)?,
            }))
        })
        .map_err(|e| e.to_string())?;
        for row in rows {
            tasks.push(row.map_err(|e| e.to_string())?);
        }
    }
    let _ = now_ts;
    Ok(json!({"ok": true, "tasks": tasks}))
}

pub fn create(conn: &Connection, input: &TaskInput) -> Result<Value, String> {
    let title = input.title.as_deref().unwrap_or("").trim().to_string();
    if title.is_empty() || title.len() > 200 {
        return Err("Task title must be 1-200 characters".into());
    }
    let priority = input.priority.unwrap_or(2).clamp(1, 3);
    let due_at = input.due_at.unwrap_or(0).max(0);
    let reminder_at = input.reminder_at.unwrap_or(0).max(0);
    let ts = now();
    conn.execute(
        "INSERT INTO tasks(title,notes,due_at,priority,status,reminder_at,created_at,updated_at,dirty)
         VALUES(?1,?2,?3,?4,'open',?5,?6,?6,1)",
        rusqlite::params![
            title,
            input.notes.clone().unwrap_or_default(),
            due_at,
            priority,
            reminder_at,
            ts
        ],
    )
    .map_err(|e| format!("create task: {e}"))?;
    let id = conn.last_insert_rowid();
    get(conn, id)
}

pub fn get(conn: &Connection, id: i64) -> Result<Value, String> {
    conn.query_row(
        &format!("SELECT {COLS} FROM tasks WHERE id=?1"),
        [id],
        |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "notes": r.get::<_, String>(2)?,
                "due_at": r.get::<_, i64>(3)?,
                "priority": r.get::<_, i64>(4)?,
                "status": r.get::<_, String>(5)?,
                "reminder_at": r.get::<_, i64>(6)?,
                "routine_id": r.get::<_, i64>(7)?,
                "created_at": r.get::<_, i64>(8)?,
                "updated_at": r.get::<_, i64>(9)?,
                "completed_at": r.get::<_, i64>(10)?,
            }))
        },
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "Task not found".to_string())
}

pub fn update(conn: &Connection, id: i64, input: &TaskInput) -> Result<Value, String> {
    let existing: (String, String, i64, i64, String, i64) = conn
        .query_row(
            "SELECT title,notes,due_at,priority,status,reminder_at FROM tasks WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("Task not found")?;

    let title = input
        .title
        .as_deref()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or(existing.0);
    if title.len() > 200 {
        return Err("Task title must be at most 200 characters".into());
    }
    let notes = input.notes.clone().unwrap_or(existing.1);
    let due_at = input.due_at.unwrap_or(existing.2).max(0);
    let priority = input.priority.unwrap_or(existing.3).clamp(1, 3);
    let reminder_at = input.reminder_at.unwrap_or(existing.5).max(0);

    conn.execute(
        "UPDATE tasks SET title=?1, notes=?2, due_at=?3, priority=?4, reminder_at=?5, updated_at=?6, dirty=1 WHERE id=?7",
        rusqlite::params![title, notes, due_at, priority, reminder_at, now(), id],
    )
    .map_err(|e| format!("update task: {e}"))?;
    get(conn, id)
}

pub fn set_status(conn: &Connection, id: i64, status: &str) -> Result<Value, String> {
    if !matches!(status, "open" | "done") {
        return Err("Invalid status".into());
    }
    let ts = now();
    let changed = conn
        .execute(
            "UPDATE tasks SET status=?1, completed_at=?2, updated_at=?2, dirty=1 WHERE id=?3",
            rusqlite::params![status, if status == "done" { ts } else { 0 }, id],
        )
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Task not found".into());
    }
    get(conn, id)
}

pub fn delete(conn: &Connection, id: i64) -> Result<Value, String> {
    let changed = conn
        .execute("DELETE FROM tasks WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Task not found".into());
    }
    Ok(json!({"ok": true}))
}

/// Tasks needing a reminder notification: reminder_at or due_at in [from, to).
pub fn due_reminders(conn: &Connection, from: i64, to: i64) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM tasks WHERE status='open' AND ((reminder_at>0 AND reminder_at>=?1 AND reminder_at<?2) OR (due_at>0 AND due_at>=?1 AND due_at<?2))"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([from, to], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "title": r.get::<_, String>(1)?,
                "due_at": r.get::<_, i64>(3)?,
                "priority": r.get::<_, i64>(4)?,
                "reminder_at": r.get::<_, i64>(6)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Returns tasks whose deadline passed (for streak/score penalties and notifications).
pub fn overdue_count(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM tasks WHERE status='open' AND due_at>0 AND due_at < ?1",
        [now()],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub fn due_within(conn: &Connection, secs: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM tasks WHERE status='open' AND due_at>0 AND due_at >= ?1 AND due_at < ?2",
        rusqlite::params![now(), now() + secs],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

pub fn open_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM tasks WHERE status='open'", [], |r| r.get(0))
        .unwrap_or(0)
}
