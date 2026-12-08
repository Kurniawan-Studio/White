use argon2::password_hash::{PasswordHasher, SaltString};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use rand::RngCore;
use rusqlite::Connection;
use serde_json::json;

const SESSION_DAYS: i64 = 30;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn validate(username: &str, pin: &str) -> Result<(), String> {
    let u = username.trim();
    if u.is_empty() || u.len() > 24 {
        return Err("Username must be 1-24 characters".into());
    }
    if !u.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ' ') {
        return Err("Username may only contain letters, numbers, spaces and _".into());
    }
    if pin.len() != 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("PIN must be exactly 6 digits".into());
    }
    Ok(())
}

pub fn has_account(conn: &Connection) -> bool {
    conn.query_row("SELECT COUNT(*) FROM account", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0)
        > 0
}

pub fn create(conn: &Connection, username: &str, pin: &str) -> Result<serde_json::Value, String> {
    validate(username, pin)?;
    if has_account(conn) {
        return Err("Account already exists".into());
    }
    let mut salt_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes).map_err(|e| format!("salt: {e}"))?;
    let hash = Argon2::default()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| format!("hash: {e}"))?
        .to_string();

    let tx = conn.unchecked_transaction().map_err(|e| format!("tx: {e}"))?;
    tx.execute(
        "INSERT INTO account(id,username,pin_salt,pin_hash,kdf_params,created_at) VALUES(1,?1,?2,?3,?4,?5)",
        rusqlite::params![username.trim(), salt.as_str(), hash, "argon2id-default", now()],
    )
    .map_err(|e| format!("insert account: {e}"))?;
    tx.execute(
        "INSERT OR IGNORE INTO streaks(id,current,best,last_active_date) VALUES(1,0,0,'')",
        [],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT OR IGNORE INTO strict(id,enabled,mode,blocklist,dirty) VALUES(1,0,'focus_only','[]',1)",
        [],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| format!("commit: {e}"))?;

    crate::game::init_daily(conn)?;
    issue_session(conn)
}

pub fn login(conn: &Connection, username: &str, pin: &str) -> Result<serde_json::Value, String> {
    let (stored_user, hash): (String, String) = conn
        .query_row(
            "SELECT username, pin_hash FROM account WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "No account found")?;
    if !stored_user.eq_ignore_ascii_case(username.trim()) {
        return Err("Wrong username or PIN".into());
    }
    let parsed = PasswordHash::new(&hash).map_err(|e| format!("hash parse: {e}"))?;
    if Argon2::default()
        .verify_password(pin.as_bytes(), &parsed)
        .is_err()
    {
        return Err("Wrong username or PIN".into());
    }
    issue_session(conn)
}

pub fn change_pin(conn: &Connection, old_pin: &str, new_pin: &str) -> Result<serde_json::Value, String> {
    let hash: String = conn
        .query_row("SELECT pin_hash FROM account WHERE id=1", [], |r| r.get(0))
        .map_err(|_| "No account found")?;
    let parsed = PasswordHash::new(&hash).map_err(|e| format!("hash parse: {e}"))?;
    if Argon2::default().verify_password(old_pin.as_bytes(), &parsed).is_err() {
        return Err("Wrong current PIN".into());
    }
    validate("x", new_pin)?;
    let mut salt_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes).map_err(|e| format!("salt: {e}"))?;
    let new_hash = Argon2::default()
        .hash_password(new_pin.as_bytes(), &salt)
        .map_err(|e| format!("hash: {e}"))?
        .to_string();
    conn.execute(
        "UPDATE account SET pin_salt=?1, pin_hash=?2 WHERE id=1",
        rusqlite::params![salt.as_str(), new_hash],
    )
    .map_err(|e| format!("update pin: {e}"))?;
    Ok(json!({"ok": true}))
}

fn issue_session(conn: &Connection) -> Result<serde_json::Value, String> {
    let mut tok_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut tok_bytes);
    let token = hex::encode(tok_bytes);
    let created = now();
    let expires = created + SESSION_DAYS * 86400;
    conn.execute(
        "INSERT INTO session(id,token,created_at,expires_at) VALUES(1,?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET token=excluded.token, created_at=excluded.created_at, expires_at=excluded.expires_at",
        rusqlite::params![token, created, expires],
    )
    .map_err(|e| format!("session: {e}"))?;
    let username: String = conn
        .query_row("SELECT username FROM account WHERE id=1", [], |r| r.get(0))
        .unwrap_or_default();
    Ok(json!({"ok": true, "token": token, "username": username}))
}

pub fn session_valid(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT expires_at FROM session WHERE id=1",
        [],
        |r| r.get::<_, i64>(0),
    )
    .map(|exp| exp > now())
    .unwrap_or(false)
}

pub fn logout(conn: &Connection) -> Result<serde_json::Value, String> {
    conn.execute("DELETE FROM session WHERE id=1", []).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

pub fn username(conn: &Connection) -> String {
    conn.query_row("SELECT username FROM account WHERE id=1", [], |r| r.get(0))
        .unwrap_or_default()
}

/// Material used by the sync client: verifier = argon2(pin, salt) re-derived server-side.
/// Returns (salt_hex, verifier_hex) for registration without exposing the PIN.
pub fn sync_material(conn: &Connection, pin: &str) -> Result<(String, String), String> {
    let (salt_b64, hash): (String, String) = conn
        .query_row(
            "SELECT pin_salt, pin_hash FROM account WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "No account found")?;
    // Sanity: PIN must match the local hash before we hand out material.
    let parsed = PasswordHash::new(&hash).map_err(|e| format!("hash parse: {e}"))?;
    if Argon2::default().verify_password(pin.as_bytes(), &parsed).is_err() {
        return Err("Wrong PIN".into());
    }
    let salt = SaltString::from_b64(&salt_b64).map_err(|e| format!("salt: {e}"))?;
    let verifier = Argon2::default()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|e| format!("hash: {e}"))?
        .to_string();
    Ok((salt_b64, verifier))
}
