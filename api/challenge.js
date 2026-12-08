"use strict";
const { send, corsPreflight, readBody } = require("../lib/http");
const store = require("../lib/store");
const { randomHex } = require("../lib/crypto");

/** POST { username } -> { ok, salt, nonce } */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  if (req.method !== "POST") return send(res, 405, { error: "method not allowed" });

  const body = await readBody(req);
  const username = String(body.username || "").trim();
  if (!username) return send(res, 400, { error: "missing username" });

  try {
    const user = await store.getUser(username);
    if (!user) return send(res, 404, { error: "unknown user" });

    const nonce = randomHex(16);
    await store.setNonce(username, nonce);
    return send(res, 200, { ok: true, salt: user.salt, nonce });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
