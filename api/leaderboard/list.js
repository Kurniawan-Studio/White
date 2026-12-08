"use strict";
const { send, corsPreflight, readBody } = require("../../lib/http");
const store = require("../../lib/store");

/**
 * GET or POST { token? } -> { ok, entries: [{rank,name,score,level,streak}] }
 * The board is public, so a token is optional; when present it must be valid.
 */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;

  try {
    let token = "";
    if (req.method === "POST") {
      const body = await readBody(req);
      token = String(body.token || "");
    } else if (req.query && req.query.token) {
      token = String(req.query.token);
    }

    if (token) {
      const row = await store.getToken(token);
      if (!row) return send(res, 401, { error: "bad token" });
    }

    const rows = await store.listBoard(100);
    const entries = (Array.isArray(rows) ? rows : []).map((e, i) => ({
      rank: i + 1,
      name: e.name,
      score: Number(e.score) || 0,
      level: Number(e.level) || 1,
      streak: Number(e.streak) || 0
    }));
    return send(res, 200, { ok: true, entries });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
