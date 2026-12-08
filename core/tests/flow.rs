//! End-to-end workflow tests for the FocusForge core engine.
//! These exercise the exact same `call()` entry point the Android app uses.

use focusforge_core::call;
use serde_json::Value;

fn j(s: &str) -> Value {
    serde_json::from_str(s).expect("valid json")
}

fn call_ok(method: &str, args: &str) -> Value {
    let v = j(&call(method, args));
    assert_eq!(
        v["ok"].as_bool().unwrap_or(false),
        true,
        "{method} failed: {v}"
    );
    v
}

fn call_err(method: &str, args: &str) -> Value {
    let v = j(&call(method, args));
    assert_eq!(v["ok"].as_bool().unwrap_or(true), false, "{method} unexpectedly ok");
    v
}

#[test]
fn full_user_workflow() {
    let dir = std::env::temp_dir().join(format!("focusforge_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    focusforge_core::init(dir.to_str().unwrap()).expect("init");

    // --- account lifecycle ---
    let st = call_ok("account.status", "{}");
    assert!(!st["created"].as_bool().unwrap());

    // Bad PIN rejected at creation.
    call_err("account.create", r#"{"username":"tester","pin":"123"}"#);
    call_err("account.create", r#"{"username":"tester","pin":"abcdef"}"#);

    call_ok("account.create", r#"{"username":"tester","pin":"123456"}"#);
    let st = call_ok("account.status", "{}");
    assert!(st["created"].as_bool().unwrap());
    assert!(st["unlocked"].as_bool().unwrap());
    assert_eq!(st["username"], "tester");

    // Second account must be rejected.
    call_err("account.create", r#"{"username":"other","pin":"654321"}"#);

    // Lock / unlock with wrong + right PIN.
    call_ok("account.logout", "{}");
    let locked = j(&call("tasks.list", "{}"));
    assert!(!locked["ok"].as_bool().unwrap(), "must be locked after logout");
    call_err("account.login", r#"{"username":"tester","pin":"000000"}"#);
    call_ok("account.login", r#"{"username":"tester","pin":"123456"}"#);

    // --- task management ---
    let t1 = call_ok(
        "tasks.create",
        r#"{"title":"Write report","priority":3,"due_at":0}"#,
    );
    let id1 = t1["id"].as_i64().unwrap();
    let t2 = call_ok("tasks.create", r#"{"title":"Buy groceries","priority":1}"#);
    let id2 = t2["id"].as_i64().unwrap();

    let list = call_ok("tasks.list", "{}");
    assert_eq!(list["tasks"].as_array().unwrap().len(), 2);

    // Update: add a deadline + priority change.
    let updated = call_ok(
        "tasks.update",
        &format!(r#"{{"id":{id1},"priority":2,"due_at":9999999999}}"#),
    );
    assert_eq!(updated["priority"], 2);
    assert_eq!(updated["due_at"], 9999999999i64);

    // Completing a task awards XP, touches the streak, unlocks an achievement.
    let done = call_ok("tasks.complete", &format!(r#"{{"id":{id1}}}"#));
    assert_eq!(done["xp_gained"], 20);
    assert!(done["achievements"]
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["key"] == "first_task"));

    let done2 = call_ok("tasks.complete", &format!(r#"{{"id":{id2}}}"#));
    assert_eq!(done2["xp_gained"], 20);

    // --- gamification ---
    let prof = call_ok("gamification.profile", "{}");
    let xp = prof["xp"].as_i64().unwrap();
    assert!(xp >= 40, "xp={xp}");
    assert_eq!(prof["streak"], 1);

    // Daily mission: both tasks done -> mission complete + auto reward.
    let missions = call_ok("gamification.missions", "{}");
    let m = missions["missions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["key"] == "complete_tasks")
        .unwrap()
        .clone();
    assert_eq!(m["progress"], 2);
    assert_eq!(m["done"], true);
    assert_eq!(m["claimed"], true);

    // --- focus sessions ---
    let f = call_ok("focus.start", r#"{"minutes":25,"strict":true}"#);
    assert!(f["active"].as_bool().unwrap());

    // Starting a second session while one runs must fail.
    call_err("focus.start", r#"{"minutes":10}"#);

    // Strict abort requires force confirmation.
    call_err("focus.abort", r#"{"force":false}"#);
    let v = call_ok("focus.violation", r#"{"pkg":"com.social.app","seconds":5}"#);
    assert_eq!(v["xp_penalty"], 3);

    let abort = call_ok("focus.abort", r#"{"force":true}"#);
    assert_eq!(abort["xp_penalty"], 15);

    // Cooldown after abort: cannot start again immediately.
    let st = call_ok("focus.status", "{}");
    assert_eq!(st["active"], false);
    assert_eq!(st["can_start"], false);
    assert!(st["cooldown_remaining_secs"].as_i64().unwrap() > 0);
    call_err("focus.start", r#"{"minutes":25}"#);

    // --- strict mode ---
    let s = call_ok(
        "strict.set",
        r#"{"enabled":true,"mode":"always","blocklist":["com.social.app","com.game.app"]}"#,
    );
    assert_eq!(s["enabled"], true);
    let chk = call_ok("strict.check", r#"{"pkg":"com.social.app","focus_active":false}"#);
    assert_eq!(chk["blocked"], true);
    let chk2 = call_ok("strict.check", r#"{"pkg":"com.bank.app","focus_active":false}"#);
    assert_eq!(chk2["blocked"], false);

    // --- routines ---
    let r = call_ok(
        "routines.create",
        r#"{"name":"Morning","template":[{"title":"Plan the day","priority":3},{"title":"Inbox zero"}]}"#,
    );
    let rid = r["created_id"].as_i64().unwrap();
    let run = call_ok("routines.run", &format!(r#"{{"id":{rid}}}"#));
    assert_eq!(run["created"], 2);

    // --- usage & analytics ---
    let rec = call_ok(
        "usage.record",
        r#"{"entries":[{"pkg":"com.social.app","minutes":75},{"pkg":"com.android.chrome","minutes":30}]}"#,
    );
    assert_eq!(rec["recorded_minutes"], 105);

    let ov = call_ok("stats.overview", "{}");
    assert_eq!(ov["screen_min_today"], 105);
    assert!(ov["productivity_score"].as_i64().unwrap() >= 0);
    assert!(ov["top_apps"].as_array().unwrap().len() >= 2);

    let screen = call_ok("stats.screen", r#"{"range":"today"}"#);
    assert_eq!(screen["total_minutes"], 105);

    // --- recommendations (offline intelligence) ---
    let recs = call_ok("recommend.list", "{}");
    assert!(!recs["recommendations"].as_array().unwrap().is_empty());

    // --- achievements ---
    let ach = call_ok("gamification.achievements", "{}");
    assert!(ach["achievements"].as_array().unwrap().iter().any(|a| a["unlocked"] == true));

    // --- leaderboard offline path ---
    let lb = call_ok("leaderboard.fetch", "{}");
    assert!(lb["entries"].is_array());

    // --- sync without a configured server fails gracefully (no panic) ---
    let sync = j(&call("sync.run", "{}"));
    assert_eq!(sync["ok"], false);
    assert!(sync["error"].as_str().unwrap().contains("Server not configured"));

    // Setting a bogus server URL is accepted; syncing reports a network error, not a crash.
    call_ok("sync.set_server", r#"{"url":"http://127.0.0.1:9"}"#);
    let sync2 = j(&call("sync.run", "{}"));
    assert_eq!(sync2["ok"], false);

    // --- settings round-trip ---
    call_ok("settings.set", r#"{"key":"server_url","value":"http://127.0.0.1:9"}"#);
    let g = call_ok("settings.get", r#"{"key":"server_url"}"#);
    assert_eq!(g["value"], "http://127.0.0.1:9");

    // --- persistence: fresh engine over the same dir keeps everything ---
    // (can't re-init the global state in-process, so verify via DB contents)
    let db_path = dir.join("focusforge.db");
    assert!(db_path.exists(), "database file must persist");

    // Unknown method returns a clean error.
    call_err("does.not.exist", "{}");
}
