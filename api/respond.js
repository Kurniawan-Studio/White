"use strict";
const { send, corsPreflight, readBody } = require("../lib/http");
const store = require("../lib/store");
const { randomHex, verifierKey, hmacHex, safeEqual } = require("../lib/crypto");

/**
 * POST { username, nonce, mac }
 * mac = HMAC-SHA256(key = SHA256(verifier), nonce) — proves knowledge of the
 * verifier without revealing it. On success the client gets a bearer token.
 */
module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  if (req.method !== "POST") return send(res, 405, { error: "method not allowed" });

  const body = await readBody(req);
  const username = String(body.username || "").trim();
  const nonce = String(body.nonce || "");
  const mac = String(body.mac || "");

  if (!username || !nonce || !mac) return send(res, 400, { error: "bad challenge payload" });

  try {
    const user = await store.getUser(username);
    if (!user || !user.nonce || user.nonce !== nonce) {
      return send(res, 401, { error: "bad challenge" });
    }

    const expected = hmacHex(verifierKey(user.verifier), nonce);
    if (!safeEqual(expected, mac)) return send(res, 401, { error: "bad credentials" });

    const token = randomHex(32);
    await store.putToken(token, username);
    // nonce is single-use
    await store.setNonce(username, "");
    return send(res, 200, { ok: true, token });
  } catch (e) {
    if (e.code === "NOT_CONFIGURED") return send(res, 503, { error: e.message });
    return send(res, 500, { error: "storage failure" });
  }
};
