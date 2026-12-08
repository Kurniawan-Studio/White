/* E2E web app: browser (jsdom) -> API Vercel (api/*) -> tiruan PostgREST Supabase.
   Menjalankan aplikasi web White yang sungguhan (WASM asli), termasuk
   alur sambung server -> sinkron -> papan peringkat, lalu reload untuk
   memastikan data harian bertahan.

   Jalankan: npm run test:web
*/
const fs = require("fs");
const path = require("path");
const http = require("http");
const { JSDOM, VirtualConsole } = require("jsdom");
const fidb = require("fake-indexeddb");
const { webcrypto } = require("crypto");

const ROOT = path.join(__dirname, "..");
const DOCS = path.join(ROOT, "docs");

let fail = 0;
const t = (name, cond, extra) => {
  console.log((cond ? "PASS " : "FAIL ") + name + (!cond && extra !== undefined ? " :: " + JSON.stringify(extra).slice(0, 240) : ""));
  if (!cond) fail++;
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(fn, ms = 20000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    try { const v = fn(); if (v) return v; } catch (e) {}
    await sleep(60);
  }
  return null;
}

/* ---------------- tiruan PostgREST Supabase ---------------- */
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
    const tb = tables[table];
    if (!tb) return reply(404, { message: "unknown table " + table });
    const eqs = [];
    for (const [k, v] of u.searchParams.entries()) {
      if (v.startsWith("eq.")) eqs.push([k, decodeURIComponent(v.slice(3))]);
    }
    const matches = (row) => eqs.every(([k, v]) => String(row[k]) === String(v));
    if (method === "GET") {
      let rows = tb.rows.filter(matches);
      const order = u.searchParams.get("order");
      if (order) {
        const keys = order.split(",").map((s) => s.split("."));
        rows.sort((a, b) => {
          for (const [k, dir] of keys) {
            const av = Number(a[k]) || 0, bv = Number(b[k]) || 0;
            if (av !== bv) return dir === "desc" ? bv - av : av - bv;
          }
          return 0;
        });
      }
      rows = rows.slice(0, parseInt(u.searchParams.get("limit") || "1000", 10));
      const select = u.searchParams.get("select");
      if (select) {
        const fields = select.split(",");
        rows = rows.map((r) => { const o = {}; for (const f of fields) o[f] = r[f]; return o; });
      }
      return reply(200, rows);
    }
    if (method === "POST") {
      const merge = String((opts.headers || {}).Prefer || "").includes("merge-duplicates");
      const pk = tb.pk;
      const existing = tb.rows.find((r) => String(r[pk]) === String(body[pk]));
      if (existing) { if (!merge) return reply(409, { message: "dup" }); Object.assign(existing, body); }
      else tb.rows.push(Object.assign({}, body));
      return reply(201, []);
    }
    if (method === "PATCH") { for (const r of tb.rows.filter(matches)) Object.assign(r, body); return reply(200, []); }
    return reply(405, { message: "method " + method });
  };
}
const supabaseMock = makeSupabaseMock();

/* ---------------- panggil handler Vercel ---------------- */
function callHandler(handler, opts) {
  opts = opts || {};
  return new Promise((resolve) => {
    const req = { method: opts.method || "POST", body: opts.body || {}, query: opts.query || {} };
    const res = {
      statusCode: 200,
      setHeader() {},
      end(payload) {
        let parsed = null;
        try { parsed = payload ? JSON.parse(payload) : null; } catch (e) { parsed = payload; }
        resolve({ status: this.statusCode, body: parsed });
      }
    };
    Promise.resolve(handler(req, res)).catch((e) => {
      res.statusCode = 500;
      res.end(JSON.stringify({ error: String((e && e.message) || e) }));
    });
  });
}

/* ---------------- server statis untuk docs/ ---------------- */
const MIME = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml" };
function startStaticServer() {
  return new Promise((resolve) => {
    const srv = http.createServer((req, res) => {
      const rel = decodeURIComponent(req.url.split("?")[0]);
      const file = path.join(DOCS, rel === "/" ? "index.html" : rel);
      fs.readFile(file, (err, buf) => {
        if (err) { res.statusCode = 404; res.end("not found"); return; }
        res.setHeader("Content-Type", MIME[path.extname(file)] || "application/octet-stream");
        res.end(buf);
      });
    });
    srv.listen(0, "127.0.0.1", () => resolve({ srv, port: srv.address().port }));
  });
}

/* ---------------- jsdom ---------------- */
async function makeDom(tag, port) {
  const vc = new VirtualConsole();
  vc.on("jsdomError", (e) => { if (!/Not implemented/.test(e.message)) console.log(`[${tag}]`, e.message); });
  vc.on("error", (...a) => { if (!/streaming compile/.test(String(a[0]))) console.log(`[${tag} console.error]`, ...a); });

  return JSDOM.fromURL(`http://127.0.0.1:${port}/app.html`, {
    runScripts: "dangerously",
    resources: "usable",
    pretendToBeVisual: true,
    virtualConsole: vc,
    beforeParse(window) {
      window.WebAssembly = WebAssembly;
      window.TextEncoder = TextEncoder;
      window.TextDecoder = TextDecoder;
      window.scrollTo = () => {};
      window.indexedDB = fidb.indexedDB;
      window.IDBKeyRange = fidb.IDBKeyRange;
      Object.defineProperty(window, "crypto", { configurable: true, value: webcrypto });

      window.fetch = async (url, opts) => {
        opts = opts || {};
        const u = String(url);
        // API Vercel -> handler asli di folder api/
        if (u.startsWith("/api")) {
          const route = u.replace(/^\/api/, "").split("?")[0];
          const file = route ? path.join(ROOT, "api", route + ".js") : path.join(ROOT, "api/health.js");
          const handler = require(file);
          const body = opts.body ? JSON.parse(opts.body) : {};
          const r = await callHandler(handler, { method: opts.method || "POST", body });
          return {
            ok: r.status < 400,
            status: r.status,
            json: async () => r.body,
            text: async () => JSON.stringify(r.body)
          };
        }
        // file statis (wasm, css, js)
        let file = u.replace(/^file:\/\//, "").split("?")[0];
        if (/^https?:/.test(u)) file = new URL(u).pathname;
        const p = path.join(DOCS, file.replace(/^\/+/, ""));
        const buf = fs.readFileSync(p);
        return {
          ok: true,
          status: 200,
          arrayBuffer: async () => buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength),
          text: async () => buf.toString("utf8")
        };
      };
    }
  });
}

(async () => {
  process.env.SUPABASE_URL = "http://supabase.local/rest/v1";
  process.env.SUPABASE_SERVICE_ROLE_KEY = "test-service-role-key";
  global.fetch = supabaseMock;

  const { srv, port } = await startStaticServer();

  /* ============ RUN 1 ============ */
  let dom = await makeDom("run1", port);
  let w = dom.window;
  const $ = (s) => w.document.querySelector(s);
  const $$ = (s) => Array.from(w.document.querySelectorAll(s));
  const click = (el) => el && el.dispatchEvent(new w.MouseEvent("click", { bubbles: true }));
  const view = () => (($("#view") || {}).textContent || "");
  const txt = (sel) => (($(sel) || {}).textContent || "");

  t("engine boot -> auth", !!(await waitFor(() => $("#auth") && !$("#auth").classList.contains("hidden"))), txt("#boot"));
  $("#fUser").value = "Rani";
  $("#fPin").value = "123456";
  $("#fPin2").value = "123456";
  click($("#goCreate"));
  t("akun dibuat", !!(await waitFor(() => $("#app") && !$("#app").classList.contains("hidden"))));

  click($('#tabs button[data-tab="tasks"]'));
  await waitFor(() => $("[data-act=newTask]"));
  click($("[data-act=newTask]"));
  await waitFor(() => $("#tTitle"));
  $("#tTitle").value = "Kerjakan PR matematika";
  click($("#modalOk"));
  t("tugas dibuat", !!(await waitFor(() => /PR matematika/.test(view()))));

  // ---- sambungkan ke server (browser -> api -> supabase) ----
  click($('#tabs button[data-tab="more"]'));
  await waitFor(() => /Sinkronisasi/.test(view()));
  click($("[data-act=connectServer]"));
  await waitFor(() => $("#pPin"));
  t("modal PIN untuk sambung server", !!$("#pPin"));
  $("#pPin").value = "123456";
  click($("#modalOk"));
  t("sambung server via API Vercel", !!(await waitFor(() => /Tersambung ke/.test(txt("#toast")))), txt("#toast"));

  // ---- sinkron ----
  await sleep(500);
  click($("[data-act=syncNow]"));
  t("sinkron ke Supabase", !!(await waitFor(() => /Tersinkron/.test(txt("#toast")))), txt("#toast"));

  // ---- papan peringkat ----
  click($('#tabs button[data-tab="stats"]'));
  await waitFor(() => /Papan peringkat/.test(view()));
  click($("[data-act=lbSubmit]"));
  t("kirim skor ke papan peringkat", !!(await waitFor(() => /peringkat #/.test(txt("#toast")))), txt("#toast"));
  click($("[data-act=lbFetch]"));
  t("baca papan peringkat", !!(await waitFor(() => /entri dimuat/.test(txt("#toast")))), txt("#toast"));
  t("nama sendiri muncul di papan peringkat", !!(await waitFor(() => /Rani/.test(view()))), view().slice(0, 200));

  const store = require(path.join(ROOT, "lib/store.js"));
  const board = await store.listBoard(10);
  t("supabase berisi 1 entri papan peringkat", Array.isArray(board) && board.length === 1, board);

  await sleep(1200);
  w.close();

  /* ============ RUN 2: reload, data harus bertahan ============ */
  dom = await makeDom("run2", port);
  w = dom.window;
  const $2 = (s) => w.document.querySelector(s);
  const $$2 = (s) => Array.from(w.document.querySelectorAll(s));
  const click2 = (el) => el && el.dispatchEvent(new w.MouseEvent("click", { bubbles: true }));
  const view2 = () => (($2("#view") || {}).textContent || "");

  t("reload: engine boot", !!(await waitFor(() => $2("#boot") && $2("#boot").classList.contains("hidden"))));
  t("reload: auto-unlock", !!(await waitFor(() => $2("#app") && !$2("#app").classList.contains("hidden"))),
    (($2("#auth") || {}).textContent || "").slice(0, 160));
  click2($('#tabs button[data-tab="tasks"]'));
  await waitFor(() => $2("[data-act=filter]"));
  click2($$2("[data-act=filter]").find((b) => b.dataset.k === "all"));
  t("reload: tugas bertahan (IndexedDB)", !!(await waitFor(() => /PR matematika/.test(view2()))), view2().slice(0, 200));

  console.log(fail === 0 ? "\nALL WEB+API TESTS PASSED" : "\n" + fail + " TEST(S) FAILED");
  w.close();
  srv.close();
  process.exit(fail === 0 ? 0 : 1);
})().catch((e) => {
  console.error("HARNESS ERROR", e);
  process.exit(2);
});
