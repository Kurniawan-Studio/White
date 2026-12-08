"use strict";
const { send, corsPreflight, readBody } = require("../lib/http");
const store = require("../lib/store");

/**
 * POST { username, salt, verifier }
 * The client sends a salted Argon2 verifier once. The PIN itself never
 * travels over the network (same contract as the Rust server).
 */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  if (req.method !== "POST") return send(res, 405, { error: "method not allowed" });

  const body = await readBody(req);
  const username = String(body.username || "").trim();
  const salt = String(body.salt || "");
  const verifier = String(body.verifier || "");

  if (!username || username.length > 24 || !salt || !verifier) {
    return send(res, 400, { error: "invalid register payload" });
  }

  try {
    await store.putUser(username, salt, verifier);
    return send(res, 200, { ok: true });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
