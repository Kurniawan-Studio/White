"use strict";

/** Same primitives as the Rust client: SHA-256 + HMAC-SHA256, hex encoded. */
const crypto = require("crypto");

function randomHex(bytes) {
  return crypto.randomBytes(bytes).toString("hex");
}

/** key = SHA256(verifier) raw bytes — mirrors Sha256::digest(verifier.as_bytes()) */
function verifierKey(verifier) {
  return crypto.createHash("sha256").update(String(verifier), "utf8").digest();
}

function hmacHex(keyBuf, msg) {
  return crypto.createHmac("sha256", keyBuf).update(String(msg), "utf8").digest("hex");
}

/** constant-time-ish compare (same approach as the Rust server) */
function safeEqual(a, b) {
  const ba = Buffer.from(String(a || ""), "utf8");
  const bb = Buffer.from(String(b || ""), "utf8");
  if (ba.length !== bb.length || ba.length === 0) return false;
  return crypto.timingSafeEqual(ba, bb);
}

function nowSecs() {
  return Math.floor(Date.now() / 1000);
}

module.exports = { randomHex, verifierKey, hmacHex, safeEqual, nowSecs };
