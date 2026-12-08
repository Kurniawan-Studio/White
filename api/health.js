"use strict";
const { send, corsPreflight } = require("../lib/http");
const store = require("../lib/store");

module.exports = async (req, res) => {
  if (corsPreflight(req, res)) return;
  send(res, 200, {
    ok: true,
    service: "focusforge",
    storage: store.isConfigured() ? "supabase" : "unconfigured",
    time: Math.floor(Date.now() / 1000)
  });
};
