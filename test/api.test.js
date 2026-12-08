"use strict";

/**
 * Test untuk API Vercel (api/*) di atas tiruan PostgREST Supabase.
 *
 * Alur yang diuji — persis sama dengan yang dipakai klien Rust dan web:
 *   register -> challenge -> respond(HMAC-SHA256) -> sync push/pull -> leaderboard
 */

const assert = require("assert");
const crypto = require("crypto");
const path = require("path");

const ROOT = path.join(__dirname, "..");

let fail = 0;
function t(name, cond, extra) {
  console.log((cond ? "PASS " : "FAIL ") + name + (!cond && extra !== undefined ? " :: " + JSON.stringify(extra) : ""));
  if (!cond) fail++;
}

/* ------------------------------------------------ tiruan PostgREST ------- */

function makeSupabaseMock() {
  const tables = {
    white_users: { pk: "username", rows: [] },
    white_tokens: { pk: "token", rows: [] },
    white_state: { pk: "username", rows: [] },
    white_leaderboard: { pk: "name", rows: [] }
  };

  function reply(status, data) {
    return {
      ok: status >= 200 && status < 300,
      status,
      statusText: status === 200 ? "OK" : "ERR",
      text: async () => (data === undefined ? "" : JSON.stringify(data))
    };
  }

  return async function fetchMock(url, opts) {
    opts = opts || {};
    const u = new URL(url, "http://supabase.local");
    const table = u.pathname.replace(/^\/rest\/v1\//, "").replace(/^\//, "");
    const method = (opts.method || "GET").toUpperCase();
    const body = opts.body ? JSON.parse(opts.body) : null;
    const t = tables[table];
    if (!t) return reply(404, { message: "unknown table " + table });

    const eqs = [];
    for (const [k, v] of u.searchParams.entries()) {
      if (v.startsWith("eq.")) eqs.push([k, decodeURIComponent(v.slice(3))]);
    }
    const matches = (row) => eqs.every(([k, v]) => String(row[k]) === String(v));

    if (method === "GET") {
      let rows = t.rows.filter(matches);
      const order = u.searchParams.get("order");
      if (order) {
        const keys = order.split(",").map((s) => s.split("."));
        rows.sort((a, b) => {
          for (const [k, dir] of keys) {
            const av = Number(a[k]) || 0;
            const bv = Number(b[k]) || 0;
            if (av !== bv) return dir === "desc" ? bv - av : av - bv;
          }
          return 0;
        });
      }
      const limit = parseInt(u.searchParams.get("limit") || "1000", 10);
      rows = rows.slice(0, limit);
      const select = u.searchParams.get("select");
      if (select) {
        const fields = select.split(",");
        rows = rows.map((r) => {
          const o = {};
          for (const f of fields) o[f] = r[f];
          return o;
        });
      }
      return reply(200, rows);
    }

    if (method === "POST") {
      const merge = String((opts.headers || {}).Prefer || "").includes("merge-duplicates");
      const pk = t.pk;
      const existing = t.rows.find((r) => String(r[pk]) === String(body[pk]));
      if (existing) {
        if (!merge) return reply(409, { message: "duplicate key" });
        Object.assign(existing, body);
      } else {
        t.rows.push(Object.assign({}, body));
      }
      return reply(201, []);
    }

    if (method === "PATCH") {
      const rows = t.rows.filter(matches);
      for (const r of rows) Object.assign(r, body);
      return reply(200, []);
    }

    if (method === "DELETE") {
      t.rows = t.rows.filter((r) => !matches(r));
      return reply(200, []);
    }

    return reply(405, { message: "method " + method });
  };
}

/* ---------------------------------------------------- helper panggil ----- */

function call(handler, opts) {
  opts = opts || {};
  return new Promise((resolve) => {
    const req = { method: opts.method || "POST", body: opts.body || {}, query: opts.query || {} };
    const res = {
      statusCode: 200,
      headers: {},
      setHeader(k, v) { this.headers[k] = v; },
      end(payload) {
        let parsed = null;
        try { parsed = payload ? JSON.parse(payload) : null; } catch (e) { parsed = payload; }
        resolve({ status: this.statusCode, headers: this.headers, body: parsed });
      }
    };
    Promise.resolve(handler(req, res)).catch((e) => {
      res.statusCode = 500;
      res.end(JSON.stringify({ error: String((e && e.message) || e) }));
    });
  });
}

/* ------------------------------------------------------------- test ----- */

(async () => {
  process.env.SUPABASE_URL = "http://supabase.local/rest/v1";
  process.env.SUPABASE_SERVICE_ROLE_KEY = "test-service-role-key";
  global.fetch = makeSupabaseMock();

  const health = require(path.join(ROOT, "api/health.js"));
  const register = require(path.join(ROOT, "api/register.js"));
  const challenge = require(path.join(ROOT, "api/challenge.js"));
  const respond = require(path.join(ROOT, "api/respond.js"));
  const syncApi = require(path.join(ROOT, "api/sync.js"));
  const leaderboard = require(path.join(ROOT, "api/leaderboard.js"));
  const boardList = require(path.join(ROOT, "api/leaderboard/list.js"));
  const { hmacHex, verifierKey, randomHex } = require(path.join(ROOT, "lib/crypto.js"));

  // golden vector — harus sama dengan test Rust (core/tests/protocol.rs)
  const GOLD_VERIFIER = "argon2id$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$0123456789abcdef0123456789abcdef";
  const GOLD_NONCE = "00112233445566778899aabbccddeeff";
  const GOLD_MAC = "0bb85fbac500505ea9d7cd7331062b2689a0521ecf812d0b6bcc4d47eafd4e30";
  t("golden vector HMAC sama dengan Rust", hmacHex(verifierKey(GOLD_VERIFIER), GOLD_NONCE) === GOLD_MAC);

  // 1. health
  const h = await call(health, { method: "GET" });
  t("health ok", h.status === 200 && h.body.ok === true && h.body.storage === "supabase", h.body);

  // 2. register
  const reg = await call(register, { body: { username: "Rani", salt: "c2FsdA==", verifier: GOLD_VERIFIER } });
  t("register ok", reg.status === 200 && reg.body.ok === true, reg.body);
  const badReg = await call(register, { body: { username: "", salt: "", verifier: "" } });
  t("register menolak payload kosong", badReg.status === 400, badReg.body);

  // 3. challenge
  const ch = await call(challenge, { body: { username: "Rani" } });
  t("challenge memberi nonce", ch.status === 200 && /^[0-9a-f]{32}$/.test(ch.body.nonce), ch.body);
  const chUnknown = await call(challenge, { body: { username: "Nobody" } });
  t("challenge untuk user tak dikenal -> 404", chUnknown.status === 404, chUnknown.body);

  // 4. respond — mac salah harus ditolak
  const wrong = await call(respond, { body: { username: "Rani", nonce: ch.body.nonce, mac: randomHex(16) } });
  t("respond dengan mac salah -> 401", wrong.status === 401, wrong.body);

  // 5. respond — mac benar
  const mac = hmacHex(verifierKey(GOLD_VERIFIER), ch.body.nonce);
  const resp = await call(respond, { body: { username: "Rani", nonce: ch.body.nonce, mac: mac } });
  t("respond dengan mac benar -> token", resp.status === 200 && typeof resp.body.token === "string" && resp.body.token.length === 64, resp.body);
  const token = resp.body.token;

  // 6. nonce hanya sekali pakai
  const replay = await call(respond, { body: { username: "Rani", nonce: ch.body.nonce, mac: mac } });
  t("nonce tidak bisa dipakai ulang", replay.status === 401, replay.body);

  // 7. sync push/pull
  const state = { tasks: [{ id: 1, title: "PR matematika", due_at: 0, priority: 3, updated_at: 10 }] };
  const push = await call(syncApi, { body: { token: token, direction: "push", state: state } });
  t("sync push ok", push.status === 200 && push.body.pushed === true, push.body);
  const pull = await call(syncApi, { body: { token: token, direction: "pull" } });
  t("sync pull mengembalikan state", pull.status === 200 && pull.body.state.tasks[0].title === "PR matematika", pull.body);
  const noToken = await call(syncApi, { body: { token: "bogus", direction: "pull" } });
  t("sync tanpa token sah -> 401", noToken.status === 401, noToken.body);
  const badState = await call(syncApi, { body: { token: token, direction: "push", state: "bukan objek" } });
  t("sync push menolak state bukan objek", badState.status === 400, badState.body);

  // 8. leaderboard
  const sub1 = await call(leaderboard, { body: { token: token, name: "Rani", score: 70, level: 3, streak: 4, xp: 120 } });
  t("leaderboard submit -> rank 1", sub1.status === 200 && sub1.body.rank === 1, sub1.body);
  const sub2 = await call(leaderboard, { body: { token: token, name: "Budi", score: 40, level: 2, streak: 1, xp: 60 } });
  t("leaderboard submit user kedua -> rank 2", sub2.status === 200 && sub2.body.rank === 2, sub2.body);
  const list = await call(boardList, { body: { token: token } });
  t("leaderboard list urut dari yang tertinggi", list.status === 200 && list.body.entries[0].name === "Rani" && list.body.entries[1].name === "Budi", list.body);
  t("leaderboard list memuat rank", list.body.entries[0].rank === 1 && list.body.entries[0].score === 70, list.body.entries[0]);
  const publicList = await call(boardList, { method: "GET", query: {} });
  t("leaderboard bisa dibaca publik (tanpa token)", publicList.status === 200 && publicList.body.entries.length === 2, publicList.body);
  const subNoToken = await call(leaderboard, { body: { name: "Rani", score: 10 } });
  t("leaderboard submit tanpa token -> 401", subNoToken.status === 401, subNoToken.body);
  const subBetter = await call(leaderboard, { body: { token: token, name: "Rani", score: 95, level: 4, streak: 5, xp: 200 } });
  t("skor lebih tinggi naik ke rank 1", subBetter.status === 200 && subBetter.body.rank === 1, subBetter.body);

  // 9. tanpa konfigurasi Supabase -> 503 dengan pesan jelas
  delete process.env.SUPABASE_URL;
  delete process.env.SUPABASE_SERVICE_ROLE_KEY;
  const noCfg = await call(health, { method: "GET" });
  t("health menandai storage unconfigured", noCfg.body.storage === "unconfigured", noCfg.body);
  const regNoCfg = await call(register, { body: { username: "Rani", salt: "s", verifier: "v" } });
  t("register tanpa Supabase -> 503", regNoCfg.status === 503 && /SUPABASE_URL/.test(regNoCfg.body.error), regNoCfg.body);

  console.log(fail === 0 ? "\nALL API TESTS PASSED" : "\n" + fail + " TEST(S) FAILED");
  process.exit(fail === 0 ? 0 : 1);
})().catch((e) => {
  console.error("HARNESS ERROR", e);
  process.exit(2);
});
