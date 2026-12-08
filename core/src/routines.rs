use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

#[derive(serde::Deserialize)]
pub struct RoutineInput {
    pub name: Option<String>,
    pub template: Option<Vec<RoutineTask>>,
}

#[derive(serde::Deserialize, serde::Serialize, Clone)]
pub struct RoutineTask {
    pub title: String,
    pub priority: Option<i64>,
    pub due_offset_min: Option<i64>, // minutes from instantiation; null = no deadline
}

pub fn list(conn: &Connection) -> Result<Value, String> {
    let mut out = Vec::new();
    let mut stmt = conn
        .prepare("SELECT id, name, template, created_at FROM routines ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "name": r.get::<_, String>(1)?,
            "template": r.get::<_, String>(2)?,
            "created_at": r.get::<_, i64>(3)?,
        }))
    })
    .map_err(|e| e.to_string())?;
    for row in rows {
        let mut item = row.map_err(|e| e.to_string())?;
        let raw = item["template"].take();
        if let Some(s) = raw.as_str() {
            let parsed: Vec<Value> = serde_json::from_str(s).unwrap_or_default();
            item["template"] = json!(parsed);
        }
        out.push(item);
    }
    Ok(json!({"ok": true, "routines": out}))
}

pub fn create(conn: &Connection, input: &RoutineInput) -> Result<Value, String> {
    let name = input.name.as_deref().unwrap_or("").trim().to_string();
    if name.is_empty() || name.len() > 60 {
        return Err("Routine name must be 1-60 characters".into());
    }
    let template = input.template.clone().unwrap_or_default();
    if template.is_empty() {
        return Err("Routine needs at least one task".into());
    }
    for t in &template {
        if t.title.trim().is_empty() || t.title.len() > 200 {
            return Err("Routine task titles must be 1-200 characters".into());
        }
    }
    let json_template = serde_json::to_string(&template).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO routines(name,template,created_at,dirty) VALUES(?1,?2,?3,1)",
        rusqlite::params![name, json_template, crate::game::now()],
    )
    .map_err(|e| format!("create routine: {e}"))?;
    let id = conn.last_insert_rowid();
    list(conn)
        .map(|mut v| {
            v["created_id"] = json!(id);
            v
        })
        .map_err(|e| e)
}

pub fn delete(conn: &Connection, id: i64) -> Result<Value, String> {
    let changed = conn
        .execute("DELETE FROM routines WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    if changed == 0 {
        return Err("Routine not found".into());
    }
    Ok(json!({"ok": true}))
}

/// Turn a routine into real tasks with deadlines relative to now.
pub fn instantiate(conn: &Connection, id: i64) -> Result<Value, String> {
    let raw: String = conn
        .query_row("SELECT template FROM routines WHERE id=?1", [id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("Routine not found")?;
    let template: Vec<RoutineTask> = serde_json::from_str(&raw).map_err(|e| format!("template: {e}"))?;
    let now_ts = crate::game::now();
    let mut created = 0;
    for t in template {
        let title = t.title.trim().to_string();
        if title.is_empty() {
            continue;
        }
        let due = t
            .due_offset_min
            .map(|o| (now_ts + o * 60).max(0))
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO tasks(title,notes,due_at,priority,status,reminder_at,routine_id,created_at,updated_at,dirty)
             VALUES(?1,'',?2,?3,'open',0,?4,?5,?5,1)",
            rusqlite::params![
                title,
                due,
                t.priority.unwrap_or(2).clamp(1, 3),
                id,
                now_ts
            ],
        )
        .map_err(|e| format!("instantiate: {e}"))?;
        created += 1;
    }
    Ok(json!({"ok": true, "created": created}))
}
