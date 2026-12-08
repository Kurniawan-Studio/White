"use strict";
const { send, corsPreflight, readBody } = require("../lib/http");
const store = require("../lib/store");
const { nowSecs } = require("../lib/crypto");

/**
 * POST { token, name, score, level, streak, xp } -> { ok, rank }
 * Highest score wins; a newer entry can refresh a lower score.
 */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  if (req.method !== "POST") return send(res, 405, { error: "method not allowed" });

  const body = await readBody(req);

  try {
    const row = body.token ? await store.getToken(String(body.token)) : null;
    if (!row) return send(res, 401, { error: "bad token" });

    const name = String(body.name || "").trim();
    if (!name) return send(res, 400, { error: "missing name" });

    const entry = {
      name: name.slice(0, 24),
      score: Number(body.score) || 0,
      level: Number(body.level) || 1,
      streak: Number(body.streak) || 0,
      xp: Number(body.xp) || 0
    };

    const existing = await store.getEntry(entry.name);
    if (existing) {
      const existingSecs = Math.floor(new Date(existing.updated_at).getTime() / 1000) || 0;
      const shouldReplace = entry.score >= Number(existing.score) || nowSecs() > existingSecs;
      if (!shouldReplace) {
        const board = await store.listBoard(100);
        const idx = board.findIndex((e) => e.name === entry.name);
        return send(res, 200, { ok: true, rank: idx >= 0 ? idx + 1 : 0 });
      }
    }
    await store.putEntry(entry);

    const board = await store.listBoard(100);
    const idx = board.findIndex((e) => e.name === entry.name);
    return send(res, 200, { ok: true, rank: idx >= 0 ? idx + 1 : 0 });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
