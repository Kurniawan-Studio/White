use serde_json::{json, Value};

use crate::{account, focus, game, routines, stats, strict, sync, tasks};

/// Public methods that work before unlock.
fn is_public(method: &str) -> bool {
    matches!(
        method,
        "account.create" | "account.login" | "account.status" | "app.info"
    )
}

pub fn dispatch(conn: &rusqlite::Connection, method: &str, args: &Value) -> Result<Value, String> {
    if !is_public(method) && !account::session_valid(conn) {
        return Err("Locked. Enter your PIN.".into());
    }

    let get = |k: &str| args.get(k).cloned().unwrap_or(Value::Null);
    let str_arg = |k: &str| get(k).as_str().map(|s| s.to_string());
    let i64_arg = |k: &str| get(k).as_i64();
    let bool_arg = |k: &str| get(k).as_bool();

    match method {
        // ---------- account ----------
        "app.info" => Ok(json!({
            "ok": true,
            "name": "FocusForge",
            "version": env!("CARGO_PKG_VERSION"),
            "engine": "rust",
        })),
        "account.status" => Ok(json!({
            "ok": true,
            "created": account::has_account(conn),
            "unlocked": account::session_valid(conn),
            "username": if account::session_valid(conn) { account::username(conn) } else { String::new() },
        })),
        "account.create" => account::create(
            conn,
            str_arg("username").unwrap_or_default().as_str(),
            str_arg("pin").unwrap_or_default().as_str(),
        ),
        "account.login" => account::login(
            conn,
            str_arg("username").unwrap_or_default().as_str(),
            str_arg("pin").unwrap_or_default().as_str(),
        ),
        "account.logout" => account::logout(conn),
        "account.change_pin" => account::change_pin(
            conn,
            str_arg("old_pin").unwrap_or_default().as_str(),
            str_arg("new_pin").unwrap_or_default().as_str(),
        ),

        // ---------- tasks ----------
        "tasks.list" => tasks::list(conn, bool_arg("include_done").unwrap_or(false)),
        "tasks.create" => {
            let input: tasks::TaskInput = serde_json::from_value(args.clone())
                .map_err(|e| format!("bad task input: {e}"))?;
            let mut created = tasks::create(conn, &input)?;
            created["ok"] = json!(true);
            game::check_achievements(conn)?;
            Ok(created)
        }
        "tasks.update" => {
            let input: tasks::TaskInput = serde_json::from_value(args.clone())
                .map_err(|e| format!("bad task input: {e}"))?;
            let mut updated = tasks::update(conn, i64_arg("id").ok_or("missing id")?, &input)?;
            updated["ok"] = json!(true);
            Ok(updated)
        }
        "tasks.complete" => {
            let id = i64_arg("id").ok_or("missing id")?;
            let t = tasks::set_status(conn, id, "done")?;
            let due = t["due_at"].as_i64().unwrap_or(0);
            let now_ts = game::now();
            let late = due > 0 && now_ts > due;
            let xp = if late { 10 } else { 20 };
            game::award_xp(conn, xp, "task_completed")?;
            game::bump_mission(conn, "complete_tasks", 1)?;
            game::touch_streak(conn)?;
            let unlocked = game::check_achievements(conn)?;
            Ok(json!({"ok": true, "task": t, "xp_gained": xp, "late": late, "achievements": unlocked}))
        }
        "tasks.reopen" => {
            let id = i64_arg("id").ok_or("missing id")?;
            let mut t = tasks::set_status(conn, id, "open")?;
            t["ok"] = json!(true);
            Ok(t)
        }
        "tasks.delete" => tasks::delete(conn, i64_arg("id").ok_or("missing id")?),
        "tasks.reminders" => {
            let from = i64_arg("from").unwrap_or_else(game::now);
            let to = i64_arg("to").unwrap_or(from + 86400);
            let list = tasks::due_reminders(conn, from, to)?;
            Ok(json!({"ok": true, "reminders": list}))
        }

        // ---------- focus ----------
        "focus.status" => focus::status(conn),
        "focus.start" => {
            let input: focus::StartInput = serde_json::from_value(args.clone())
                .map_err(|e| format!("bad focus input: {e}"))?;
            focus::start(conn, &input)
        }
        "focus.finalize" => {
            let st = focus::status(conn)?;
            if !st["active"].as_bool().unwrap_or(false) {
                return Ok(json!({"ok": true, "active": false}));
            }
            let id = st["session_id"].as_i64().unwrap_or(0);
            let result = focus::finalize(conn, id, true)?;
            game::check_achievements(conn)?;
            Ok(result)
        }
        "focus.abort" => {
            let result = focus::abort(conn, bool_arg("force").unwrap_or(false))?;
            game::check_achievements(conn)?;
            Ok(result)
        }
        "focus.violation" => {
            let pkg = str_arg("pkg").unwrap_or_default();
            let seconds = i64_arg("seconds").unwrap_or(5);
            focus::report_violation(conn, &pkg, seconds)
        }

        // ---------- gamification ----------
        "gamification.profile" => game::profile(conn),
        "gamification.missions" => game::missions(conn),
        "gamification.achievements" => game::achievements(conn),

        // ---------- stats ----------
        "stats.overview" => {
            game::init_daily(conn)?;
            stats::overview(conn)
        }
        "stats.screen" => stats::screen_report(conn, str_arg("range").unwrap_or_else(|| "today".into()).as_str()),
        "usage.record" => {
            let entries: Vec<stats::UsageEntry> = serde_json::from_value(get("entries"))
                .map_err(|e| format!("bad usage entries: {e}"))?;
            stats::record_usage(conn, &entries)
        }
        "recommend.list" => stats::recommendations(conn),

        // ---------- strict mode ----------
        "strict.get" => strict::get(conn),
        "strict.set" => {
            let input: strict::StrictInput = serde_json::from_value(args.clone())
                .map_err(|e| format!("bad strict input: {e}"))?;
            strict::set(conn, &input)
        }
        "strict.check" => strict::should_block(
            conn,
            str_arg("pkg").unwrap_or_default().as_str(),
            bool_arg("focus_active").unwrap_or(false),
        ),

        // ---------- routines ----------
        "routines.list" => routines::list(conn),
        "routines.create" => {
            let input: routines::RoutineInput = serde_json::from_value(args.clone())
                .map_err(|e| format!("bad routine input: {e}"))?;
            routines::create(conn, &input)
        }
        "routines.delete" => routines::delete(conn, i64_arg("id").ok_or("missing id")?),
        "routines.run" => {
            let r = routines::instantiate(conn, i64_arg("id").ok_or("missing id")?)?;
            game::touch_streak(conn)?;
            Ok(r)
        }

        // ---------- sync & leaderboard ----------
        "sync.status" => sync::status(conn),
        "sync.material" => sync::material(conn, str_arg("pin").ok_or("PIN required")?.as_str()),
        "sync.set_server" => sync::set_server(conn, str_arg("url").unwrap_or_default().as_str()),
        "sync.run" => sync::sync_all(conn, str_arg("pin").as_deref()),
        "sync.connect" => sync::connect(conn, str_arg("pin").ok_or("PIN required")?.as_str()),
        "leaderboard.fetch" => sync::leaderboard(conn),
        "leaderboard.submit" => sync::submit_score(conn),

        // ---------- settings ----------
        "settings.get" => {
            let key = str_arg("key").ok_or("missing key")?;
            let default = str_arg("default").unwrap_or_default();
            Ok(json!({"ok": true, "value": crate::db::setting_get(conn, &key, &default)}))
        }
        "settings.set" => {
            let key = str_arg("key").ok_or("missing key")?;
            let value = str_arg("value").unwrap_or_default();
            crate::db::setting_set(conn, &key, &value)?;
            Ok(json!({"ok": true}))
        }

        _ => Err(format!("Unknown method: {method}")),
    }
}
