"use strict";

/**
 * Supabase (PostgREST) access layer.
 *
 * Uses the SERVICE ROLE key — server side only, never shipped to the browser.
 * Tables are created by supabase/schema.sql and locked with RLS (no policies),
 * so nobody can read or write them except this service.
 */

function env() {
  const url = String(process.env.SUPABASE_URL || "").replace(/\/+$/, "");
  const key = process.env.SUPABASE_SERVICE_ROLE_KEY || "";
  return { url, key };
}

function isConfigured() {
  const e = env();
  return Boolean(e.url && e.key);
}

async function rest(method, path, body, prefer) {
  const e = env();
  if (!isConfigured()) {
    const err = new Error(
      "Supabase belum dikonfigurasi. Set SUPABASE_URL dan SUPABASE_SERVICE_ROLE_KEY di Vercel."
    );
    err.code = "NOT_CONFIGURED";
    throw err;
  }
  const headers = {
    apikey: e.key,
    Authorization: "Bearer " + e.key,
    Accept: "application/json"
  };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (prefer) headers.Prefer = prefer;

  const res = await fetch(e.url + path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body)
  });
  const text = await res.text();
  let data = null;
  if (text) {
    try { data = JSON.parse(text); } catch (e2) { data = text; }
  }
  if (!res.ok) {
    const msg =
      (data && (data.message || data.error || data.hint)) ||
      (typeof data === "string" ? data : "") ||
      res.statusText;
    const err = new Error(res.status + ": " + msg);
    err.status = res.status;
    throw err;
  }
  return data;
}

const q = encodeURIComponent;

/* ---------------- users ---------------- */

async function getUser(username) {
  const rows = await rest("GET", "/white_users?username=eq." + q(username) + "&limit=1");
  return Array.isArray(rows) && rows.length ? rows[0] : null;
}

async function putUser(username, salt, verifier) {
  await rest(
    "POST",
    "/white_users",
    { username, salt, verifier, nonce: "" },
    "resolution=merge-duplicates,return=minimal"
  );
}

async function setNonce(username, nonce) {
  await rest(
    "PATCH",
    "/white_users?username=eq." + q(username),
    { nonce, updated_at: new Date().toISOString() },
    "return=minimal"
  );
}

/* ---------------- tokens ---------------- */

async function putToken(token, username) {
  await rest("POST", "/white_tokens", { token, username }, "return=minimal");
}

async function getToken(token) {
  const rows = await rest("GET", "/white_tokens?token=eq." + q(token) + "&limit=1");
  return Array.isArray(rows) && rows.length ? rows[0] : null;
}

/* ---------------- synced state ---------------- */

async function getState(username) {
  const rows = await rest("GET", "/white_state?username=eq." + q(username) + "&limit=1");
  return Array.isArray(rows) && rows.length ? rows[0].state : {};
}

async function putState(username, state) {
  await rest(
    "POST",
    "/white_state",
    { username, state, updated_at: new Date().toISOString() },
    "resolution=merge-duplicates,return=minimal"
  );
}

/* ---------------- leaderboard ---------------- */

async function listBoard(limit) {
  return rest(
    "GET",
    "/white_leaderboard?select=name,score,level,streak,xp&order=score.desc,xp.desc,streak.desc&limit=" +
      (limit || 100)
  );
}

async function getEntry(name) {
  const rows = await rest("GET", "/white_leaderboard?name=eq." + q(name) + "&limit=1");
  return Array.isArray(rows) && rows.length ? rows[0] : null;
}

async function putEntry(entry) {
  await rest(
    "POST",
    "/white_leaderboard",
    {
      name: entry.name,
      score: entry.score,
      level: entry.level,
      streak: entry.streak,
      xp: entry.xp,
      updated_at: new Date().toISOString()
    },
    "resolution=merge-duplicates,return=minimal"
  );
}

module.exports = {
  isConfigured,
  getUser,
  putUser,
  setNonce,
  putToken,
  getToken,
  getState,
  putState,
  listBoard,
  getEntry,
  putEntry
};
