"use strict";
const { send, corsPreflight, readBody } = require("../lib/http");
const store = require("../lib/store");

async function auth(token) {
  if (!token) return null;
  const row = await store.getToken(String(token));
  return row ? row.username : null;
}

/**
 * POST { token, direction: "push"|"pull", state? }
 * push -> stores the caller's state, pull -> returns it.
 * Contract identical to server/src/main.rs.
 */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  if (req.method !== "POST") return send(res, 405, { error: "method not allowed" });

  const body = await readBody(req);

  try {
    const username = await auth(body.token);
    if (!username) return send(res, 401, { error: "bad token" });

    const direction = String(body.direction || "pull");
    if (direction === "push") {
      const state = body.state;
      if (!state || typeof state !== "object" || Array.isArray(state)) {
        return send(res, 400, { error: "missing state" });
      }
      await store.putState(username, state);
      return send(res, 200, { ok: true, pushed: true });
    }

    const state = await store.getState(username);
    return send(res, 200, { ok: true, state: state || {} });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
