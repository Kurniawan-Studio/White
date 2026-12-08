/* FocusForge web app
   Talks to the Rust engine compiled to WebAssembly (focusforge.js).
   Same dispatch table as the Android app: JSON in -> JSON out. */
(function () {
  "use strict";

  const $ = (s, r) => (r || document).querySelector(s);
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  const nowSec = () => Math.floor(Date.now() / 1000);

  const ICONS = {
    home: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M3 10.5 12 3l9 7.5"/><path d="M5.5 9.5V21h13V9.5"/></svg>',
    tasks: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><rect x="3.5" y="4.5" width="17" height="16" rx="3"/><path d="M7.5 9.5h9M7.5 13.5h6"/><path d="m8 17 1.6 1.6L13 15.4"/></svg>',
    focus: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="4"/><circle cx="12" cy="12" r="1" fill="currentColor"/></svg>',
    stats: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/></svg>',
    more: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="5" cy="12" r="1.6" fill="currentColor"/><circle cx="12" cy="12" r="1.6" fill="currentColor"/><circle cx="19" cy="12" r="1.6" fill="currentColor"/></svg>'
  };

  const TABS = [
    ["home", "Beranda"],
    ["tasks", "Tugas"],
    ["focus", "Fokus"],
    ["stats", "Statistik"],
    ["more", "Lainnya"]
  ];

  let Mod = null;
  const S = {
    tab: "home",
    filter: "open",
    profile: null,
    tasks: [],
    focus: { active: false },
    strict: { enabled: false, mode: "focus_only", blocklist: [] },
    missions: [],
    achs: [],
    overview: null,
    recs: [],
    routines: [],
    sync: {},
    lb: null
  };

  /* ---------------------------------------------------------- engine ---- */

  function raw(method, args) {
    const m = enc.encode(method);
    const a = enc.encode(JSON.stringify(args || {}));
    const mp = Mod._ff_alloc(m.length);
    const ap = Mod._ff_alloc(a.length);
    new Uint8Array(Mod.HEAPU8.buffer, mp, m.length).set(m);
    new Uint8Array(Mod.HEAPU8.buffer, ap, a.length).set(a);
    const rp = Mod._ff_call(mp, m.length, ap, a.length);
    const len = Mod._ff_result_len();
    const out = dec.decode(new Uint8Array(Mod.HEAPU8.buffer, rp, len));
    Mod._ff_free(rp, len);
    Mod._ff_free(mp, m.length);
    Mod._ff_free(ap, a.length);
    let res;
    try { res = JSON.parse(out); } catch (e) { res = { ok: false, error: "respons tidak terbaca" }; }
    persistSoon();
    return res;
  }

  function api(method, args) {
    const r = raw(method, args);
    if (!r || r.ok === false) {
      const msg = (r && r.error) || "terjadi kesalahan";
      toast(msg, true);
      throw new Error(msg);
    }
    return r;
  }

  /* persistence: MEMFS -> IndexedDB (IDBFS) */
  let persistTimer = null;
  function persistSoon() {
    if (!Mod) return;
    clearTimeout(persistTimer);
    persistTimer = setTimeout(persistNow, 700);
  }
  function persistNow() {
    if (!Mod) return;
    try {
      Mod.FS.syncfs(false, function (err) {
        if (err) console.warn("persist gagal", err);
      });
    } catch (e) { console.warn(e); }
  }
  window.addEventListener("pagehide", persistNow);
  document.addEventListener("visibilitychange", function () {
    if (document.hidden) {
      persistNow();
      onLeavePage();
    }
  });

  /* ------------------------------------- remote: Vercel API + Supabase ----
     The browser build has no sockets, so the HTTP handshake is done here in
     JS with the exact same protocol as the Rust client:
       register -> challenge -> respond(HMAC-SHA256) -> sync / leaderboard   */

  const CFG = window.FF_CONFIG || {};

  function apiBase() {
    const custom = S.sync && S.sync.server_url;
    return String(custom || CFG.apiBase || "/api").replace(/\/+$/, "");
  }

  async function httpPost(path, body) {
    let res;
    try {
      res = await fetch(apiBase() + path, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body || {})
      });
    } catch (e) {
      throw new Error("Tidak bisa menghubungi " + apiBase() + " — cek alamat atau deploy Vercel-nya.");
    }
    let data = null;
    try { data = await res.json(); } catch (e) {}
    if (!res.ok || !data || data.error) {
      throw new Error((data && data.error) || "HTTP " + res.status);
    }
    return data;
  }

  function serverToken() {
    return api("settings.get", { key: "server_token" }).value || "";
  }

  async function syncMac(verifier, nonce) {
    if (!window.crypto || !crypto.subtle) {
      throw new Error("Butuh HTTPS untuk menghitung tanda tangan (crypto.subtle).");
    }
    const enc = new TextEncoder();
    const keyRaw = await crypto.subtle.digest("SHA-256", enc.encode(verifier));
    const key = await crypto.subtle.importKey("raw", keyRaw, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    const sig = await crypto.subtle.sign("HMAC", key, enc.encode(nonce));
    return Array.from(new Uint8Array(sig)).map((b) => b.toString(16).padStart(2, "0")).join("");
  }

  /** state in the same shape the Rust clients exchange (merge reads `tasks`) */
  function collectState() {
    const tasks = (api("tasks.list", { include_done: true }).tasks || []);
    const p = S.profile || {};
    return {
      tasks: tasks,
      profile: {
        xp: p.xp || 0,
        level: p.level || 1,
        streak: p.streak || 0,
        score: p.productivity_score || 0
      },
      source: "web",
      updated_at: nowSec()
    };
  }

  /** import remote tasks that don't exist locally (matched by title) */
  function importTasks(list) {
    if (!Array.isArray(list) || !list.length) return 0;
    const local = (api("tasks.list", { include_done: true }).tasks || []);
    const have = new Set(local.map((t) => t.title));
    let n = 0;
    for (const t of list) {
      if (!t || !t.title || have.has(t.title)) continue;
      try {
        api("tasks.create", {
          title: String(t.title).slice(0, 200),
          notes: t.notes || "",
          due_at: Number(t.due_at) || 0,
          priority: Number(t.priority) || 2,
          reminder_at: Number(t.reminder_at) || 0
        });
        have.add(t.title);
        n++;
      } catch (e) { /* skip unimportable row */ }
    }
    return n;
  }

  /* ------------------------------------------------------------ ui ------ */

  let toastTimer = null;
  function toast(msg, isErr) {
    const t = $("#toast");
    t.textContent = msg;
    t.className = "show" + (isErr ? " err" : "");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { t.className = ""; }, 2600);
  }

  function openModal(title, bodyHtml, onMount) {
    const wrap = $("#modalWrap");
    $("#modal").innerHTML =
      '<h2>' + title + "</h2>" + bodyHtml +
      '<div class="m-actions">' +
      '<button class="btn ghost" data-close="1">Batal</button>' +
      '<button class="btn primary" id="modalOk">Simpan</button></div>';
    wrap.classList.remove("hidden");
    if (onMount) onMount($("#modal"));
  }
  function closeModal() { $("#modalWrap").classList.add("hidden"); }

  document.addEventListener("click", function (e) {
    if (e.target.id === "modalWrap" || e.target.dataset.close) closeModal();
  });

  function esc(s) {
    return String(s == null ? "" : s).replace(/[&<>"']/g, function (c) {
      return { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c];
    });
  }

  function fmtClock(secs) {
    secs = Math.max(0, Math.floor(secs));
    const h = Math.floor(secs / 3600), m = Math.floor((secs % 3600) / 60), s = secs % 60;
    const p = (n) => String(n).padStart(2, "0");
    return h > 0 ? h + ":" + p(m) + ":" + p(s) : p(m) + ":" + p(s);
  }

  function dueLabel(ts) {
    if (!ts) return "";
    const diff = ts - nowSec();
    if (diff < 0) {
      const d = Math.floor(-diff / 86400);
      return d >= 1 ? "lewat " + d + " hari" : "lewat " + Math.floor(-diff / 60) + " menit";
    }
    if (diff < 3600) return Math.max(1, Math.floor(diff / 60)) + " menit lagi";
    if (diff < 86400) return Math.floor(diff / 3600) + " jam lagi";
    return Math.floor(diff / 86400) + " hari lagi";
  }

  function dueDate(ts) {
    const d = new Date(ts * 1000);
    return d.toLocaleDateString("id-ID", { day: "numeric", month: "short" }) + " " +
      d.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
  }

  const PRIO = { 1: ["Rendah", "p1"], 2: ["Sedang", "p2"], 3: ["Tinggi", "p3"] };

  /* ----------------------------------------------------------- auth ----- */

  function renderAuth(mode, error) {
    const el = $("#auth");
    el.classList.remove("hidden");
    const logo =
      '<div class="auth-logo"><svg width="24" height="24" viewBox="0 0 64 64">' +
      '<rect width="64" height="64" rx="8" fill="#16a34a"/>' +
      '<path d="M34 10 L18 36 h11 l-3 18 L46 26 h-12 z" fill="#ffffff"/></svg>FocusForge</div>';
    const err = error ? '<div class="auth-error">' + esc(error) + "</div>" : "";

    if (mode === "create") {
      el.innerHTML = logo +
        "<h1>Buat akun kamu</h1>" +
        '<p class="sub">Tidak ada email, tidak ada nomor telepon. Cukup nama dan PIN 6 digit yang kamu buat sendiri.</p>' +
        err +
        '<div class="field"><label>Nama tampilan</label><input id="fUser" maxlength="24" autocomplete="username" placeholder="mis. Aku"></div>' +
        '<div class="field"><label>PIN (6 digit)</label><input id="fPin" class="pin" type="password" inputmode="numeric" maxlength="6" placeholder="••••••"></div>' +
        '<div class="field"><label>Ulangi PIN</label><input id="fPin2" class="pin" type="password" inputmode="numeric" maxlength="6" placeholder="••••••"></div>' +
        '<button class="btn primary" id="goCreate">Buat akun &amp; mulai</button>' +
        '<p class="auth-note">PIN di-hash dengan Argon2id — tidak pernah disimpan mentah.</p>';
      $("#goCreate").onclick = function () {
        const u = $("#fUser").value.trim();
        const p = $("#fPin").value.trim();
        const p2 = $("#fPin2").value.trim();
        if (p.length !== 6 || !/^\d{6}$/.test(p)) return renderAuth("create", "PIN harus tepat 6 angka.");
        if (p !== p2) return renderAuth("create", "PIN kedua tidak sama.");
        if (u.length < 2) return renderAuth("create", "Nama minimal 2 karakter.");
        try {
          api("account.create", { username: u, pin: p });
          toast("Akun dibuat. Selamat datang, " + u + "!");
          enterApp();
        } catch (e) { renderAuth("create", e.message); }
      };
    } else {
      const name = (S.lockUser || "kamu");
      el.innerHTML = logo +
        "<h1>Halo, " + esc(name) + "</h1>" +
        '<p class="sub">Masukkan PIN untuk membuka FocusForge.</p>' +
        err +
        '<div class="field"><label>PIN</label><input id="fPin" class="pin" type="password" inputmode="numeric" maxlength="6" placeholder="••••••" autofocus></div>' +
        '<button class="btn primary" id="goLogin">Buka</button>' +
        '<button class="linkish" id="goReset">Lupa PIN? Buat ulang akun</button>' +
        '<p class="auth-note">Data kamu tersimpan di perangkat ini saja.</p>';
      const submit = function () {
        const p = $("#fPin").value.trim();
        try {
          api("account.login", { username: name, pin: p });
          enterApp();
        } catch (e) { renderAuth("unlock", e.message); }
      };
      $("#goLogin").onclick = submit;
      $("#fPin").addEventListener("keydown", function (e) { if (e.key === "Enter") submit(); });
      $("#goReset").onclick = function () {
        openModal("Mulai ulang?",
          '<p class="muted" style="margin-top:0">Ini menghapus seluruh data lokal: tugas, XP, streak, dan pencapaian. Tidak bisa dibatalkan.</p>',
          function (m) {
            $("#modalOk").textContent = "Hapus semua data";
            $("#modalOk").className = "btn danger";
            $("#modalOk").onclick = function () {
              try {
                Mod.FS.unlink("/focusforge/focusforge.db");
              } catch (e) {}
              try { Mod.FS.unlink("/focusforge/focusforge.db-wal"); } catch (e) {}
              try { Mod.FS.unlink("/focusforge/focusforge.db-shm"); } catch (e) {}
              persistNow();
              location.reload();
            };
          });
      };
    }
  }

  /* ----------------------------------------------------------- shell ---- */

  function renderTabs() {
    $("#tabs").innerHTML = TABS.map(function (t) {
      return '<button data-tab="' + t[0] + '" class="' + (S.tab === t[0] ? "on" : "") + '">' +
        ICONS[t[0]] + "<span>" + t[1] + "</span></button>";
    }).join("");
  }

  function go(tab) {
    S.tab = tab;
    renderTabs();
    render();
    window.scrollTo({ top: 0 });
  }

  async function loadAll() {
    S.profile = api("gamification.profile", {});
    S.missions = api("gamification.missions", {}).missions || [];
    S.achs = api("gamification.achievements", {}).achievements || [];
    S.overview = api("stats.overview", {});
    S.focus = api("focus.status", {});
    S.strict = api("strict.get", {});
    S.tasks = api("tasks.list", { include_done: true }).tasks || [];
    S.routines = api("routines.list", {}).routines || [];
    S.sync = api("sync.status", {});
    S.token = (api("settings.get", { key: "server_token" }).value || "");
    S.recs = api("recommend.list", {}).recommendations || [];
    paintPills();
  }

  function paintPills() {
    if (!S.profile) return;
    $("#pillXp").textContent = "Lv " + S.profile.level + " · " + S.profile.xp + " XP";
    $("#pillStreak").textContent = "Streak " + S.profile.streak;
  }

  async function render() {
    const v = $("#view");
    try {
      if (S.tab === "home") v.innerHTML = viewHome();
      else if (S.tab === "tasks") v.innerHTML = viewTasks();
      else if (S.tab === "focus") v.innerHTML = viewFocus();
      else if (S.tab === "stats") v.innerHTML = viewStats();
      else v.innerHTML = viewMore();
      afterRender();
    } catch (e) {
      v.innerHTML = '<div class="empty"><b>Gagal memuat</b>' + esc(e.message) + "</div>";
    }
  }

  function refresh() {
    loadAll().then(render).catch(function (e) { toast(e.message, true); });
  }

  /* ----------------------------------------------------------- views ---- */

  function greeting() {
    const h = new Date().getHours();
    if (h < 11) return "Selamat pagi";
    if (h < 15) return "Selamat siang";
    if (h < 18) return "Selamat sore";
    return "Selamat malam";
  }

  function taskItem(t) {
    const p = PRIO[t.priority] || PRIO[2];
    const done = t.status === "done" || t.completed_at > 0;
    const late = t.due_at > 0 && !done && t.due_at < nowSec();
    return '<div class="task' + (done ? " done" : "") + '">' +
      '<button class="check' + (done ? " done" : "") + '" data-act="' + (done ? "reopen" : "complete") + '" data-id="' + t.id + '" aria-label="tandai selesai">✓</button>' +
      '<div class="grow"><div class="t-title">' + esc(t.title) + "</div>" +
      '<div class="t-meta">' +
      '<span><i class="dot ' + p[1] + '"></i>' + p[0] + "</span>" +
      (t.due_at ? '<span class="' + (late ? "late" : "") + '">⏱ ' + (late ? "" : "") + dueLabel(t.due_at) + "</span>" : "") +
      (t.due_at ? "<span>" + dueDate(t.due_at) + "</span>" : "") +
      "</div></div>" +
      '<button class="del" data-act="del" data-id="' + t.id + '" aria-label="hapus">×</button></div>';
  }

  function viewHome() {
    const p = S.profile;
    const o = S.overview;
    const need = Math.max(1, p.xp_needed || 1);
    const pctLvl = (p.xp_into_level || 0) / need;
    const open = S.tasks.filter(function (t) { return t.status !== "done" && !t.completed_at; });
    const next = open.slice().sort(function (a, b) {
      return (a.due_at || 9e12) - (b.due_at || 9e12);
    }).slice(0, 3);
    const active = S.focus.active;

    return (
      '<div class="h-title">' + greeting() + ", " + esc(p.username || "kamu") + ".</div>" +
      '<p class="h-sub">' + (active ? "Sesi fokus sedang berjalan. Jangan kabur." :
        (open.length ? open.length + " tugas menunggu. Satu per satu." : "Tidak ada tugas terbuka. Nikmati ketenangan ini.")) + "</p>" +

      '<div class="card">' +
      '<div class="row" style="align-items:flex-start">' +
      '<div class="grow"><div class="score-num">' + (o.productivity_score || 0) + '<small>/100</small></div>' +
      '<div class="score-label">Skor produktivitas hari ini</div></div>' +
      '<div class="grow" style="text-align:right"><div class="score-num">Lv ' + p.level + "</div>" +
      '<div class="score-label">streak ' + p.streak + " hari</div></div></div>" +
      '<div class="bar" style="margin-top:14px"><i style="width:' + Math.round(pctLvl * 100) + '%"></i></div>' +
      '<div class="dim" style="font-size:13.5px;margin-top:7px">' +
      o.focus_min_today + " menit fokus hari ini · " + o.tasks_done_today + " tugas selesai · " +
      p.xp_into_level + "/" + need + " XP ke level berikutnya</div>" +
      "</div>" +

      '<div class="card"><h3>Misi hari ini · ' + S.missions.filter(function (m) { return m.done; }).length + "/" + S.missions.length + "</h3>" +
      (S.missions.length ? S.missions.map(function (m) {
        const pct = Math.round((m.progress / Math.max(1, m.target)) * 100);
        return '<div class="mission' + (m.done ? " done" : "") + '"><div class="m-body">' +
          '<div class="m-title">' + (m.done ? "✓ " : "") + esc(m.title) + "</div>" +
          '<div class="bar" style="margin-top:8px"><i style="width:' + pct + '%"></i></div></div>' +
          '<div class="m-reward">+' + m.reward + " XP</div></div>";
      }).join("") : '<div class="empty">Misi sedang disiapkan…</div>') +
      "</div>" +

      '<div class="card"><h3>Tenggat terdekat</h3>' +
      (next.length ? next.map(taskItem).join("") :
        '<div class="empty"><b>Semua beres</b>Tidak ada yang mendesak.</div>') +
      "</div>" +

      '<div class="btn-row" style="margin-bottom:14px">' +
      '<button class="btn primary" data-act="startFocus" data-min="25"' + (active || !S.focus.can_start ? " disabled" : "") + '>▶ Mulai fokus 25 m</button>' +
      '<button class="btn ghost" data-act="newTask">＋ Tugas</button></div>' +

      (S.recs.length ? '<div class="card"><h3>Saran untuk kamu</h3>' +
        S.recs.slice(0, 3).map(function (r) {
          return '<div class="mission"><div class="m-body"><div class="m-title">' + esc(r.title) + "</div>" +
            '<div class="muted" style="font-size:14px">' + esc(r.body || r.desc || "") + "</div></div></div>";
        }).join("") + "</div>" : "")
    );
  }

  function viewTasks() {
    let list = S.tasks;
    if (S.filter === "open") list = list.filter(function (t) { return t.status !== "done" && !t.completed_at; });
    if (S.filter === "done") list = list.filter(function (t) { return t.status === "done" || t.completed_at; });
    list = list.slice().sort(function (a, b) {
      const ad = a.due_at || 9e12, bd = b.due_at || 9e12;
      if (a.status === "done" || a.completed_at) return 1;
      if (b.status === "done" || b.completed_at) return -1;
      return ad - bd;
    });

    return (
      '<div class="h-title">Tugas</div><p class="h-sub">Ketuk kotak untuk menandai selesai — XP langsung masuk.</p>' +
      '<div class="chips">' +
      ["open:Terbuka", "all:Semua", "done:Selesai"].map(function (c) {
        const k = c.split(":")[0];
        return '<button class="chip' + (S.filter === k ? " on" : "") + '" data-act="filter" data-k="' + k + '">' + c.split(":")[1] + "</button>";
      }).join("") + "</div>" +
      '<div class="card">' + (list.length ? list.map(taskItem).join("") :
        '<div class="empty"><b>Belum ada tugas</b>Tambah satu — mulai dari yang paling menakutkan.</div>') + "</div>" +
      '<button class="btn primary" data-act="newTask">＋ Tugas baru</button>'
    );
  }

  function viewFocus() {
    const f = S.focus;
    const st = S.strict;
    let pct = 0;
    if (f.active && f.planned_secs) pct = 1 - (f.remaining_secs || 0) / f.planned_secs;

    const hero = f.active
      ? '<div class="focus-hero">' +
        '<div class="focus-state live">● sesi aktif</div>' +
        '<div class="clock" id="clock">' + fmtClock(f.remaining_secs) + "</div>" +
        '<div class="mono dim" style="font-size:13px">sisa waktu · rencana ' + Math.round((f.planned_secs || 0) / 60) + " menit</div>" +
        '<div class="bar" style="max-width:280px;margin:16px auto 0"><i style="width:' + Math.round(pct * 100) + '%"></i></div>' +
        (f.violations > 0 ? '<div class="viol-badge">' + f.violations + " pelanggaran tercatat</div>" : "") +
        '<div class="btn-row" style="margin-top:18px">' +
        '<button class="btn primary" data-act="finishFocus">✓ Selesai</button>' +
        '<button class="btn danger" data-act="abortFocus">Akhiri</button></div>' +
        '<div class="session-note">Mengakhiri sesi sebelum waktunya kena penalti &amp; cooldown.</div></div>'
      : '<div class="focus-hero">' +
        '<div class="focus-state">' + (f.can_start ? "siap memulai" : "cooldown aktif") + "</div>" +
        '<div class="clock">' + (f.can_start ? "25:00" : fmtClock(f.cooldown_remaining_secs || 0)) + "</div>" +
        '<div class="mono dim" style="font-size:12.5px">' +
        (f.can_start ? "pilih durasi sesi" : "tunggu cooldown selesai") + "</div>" +
        '<div class="dur-grid">' +
        [15, 25, 50].map(function (m) {
          return '<button class="dur" data-act="startFocus" data-min="' + m + '"' + (f.can_start ? "" : " disabled") + ">" +
            "<b>" + m + "</b><span>menit</span></button>";
        }).join("") + "</div>" +
        '<div class="session-note">' + (f.can_start ?
          "Strict mode: " + (st.enabled ? "aktif (" + st.mode + ")" : "mati") + " — kamu bisa mengaturnya di bawah." :
          "Cooldown mencegah kamu mengulang sesi berlebihan. Ini bagian dari mesinnya.") +
        "</div></div>";

    const strictCard =
      '<div class="card" style="margin-top:16px"><h3>Strict mode</h3>' +
      '<div class="srow"><span class="grow">Aktifkan strict mode</span>' +
      '<label class="switch"><input type="checkbox" id="strictOn"' + (st.enabled ? " checked" : "") + '><i></i></label></div>' +
      '<div class="srow"><span class="grow">Mode</span>' +
      '<select class="input" id="strictMode" style="width:auto;padding:10px 12px">' +
      '<option value="focus_only"' + (st.mode === "focus_only" ? " selected" : "") + ">Hanya saat fokus</option>" +
      '<option value="always"' + (st.mode === "always" ? " selected" : "") + ">Selalu</option></select></div>" +
      '<div class="srow" style="border-bottom:0"><span class="grow muted" style="font-size:14.5px">' +
      "Di web, berpindah tab saat sesi aktif tercatat sebagai pelanggaran.</span></div>" +
      '<div class="chips" style="margin:4px 0 10px">' +
      (st.blocklist.length ? st.blocklist.map(function (b) {
        return '<span class="chip on">' + esc(b) + ' <span data-act="unblock" data-k="' + esc(b) + '" style="cursor:pointer">×</span></span>';
      }).join("") : '<span class="muted dim" style="font-size:14px">Daftar blokir kosong.</span>') + "</div>" +
      '<div class="row"><input class="input grow" id="blockNew" placeholder="nama situs/aplikasi, mis. com.social.app">' +
      '<button class="btn ghost sm" data-act="addBlock">Tambah</button></div></div>';

    return '<div class="h-title">Mode fokus</div><p class="h-sub">Satu sesi, satu target. Tidak ada notifikasi yang boleh masuk.</p>' +
      '<div class="card">' + hero + "</div>" + strictCard;
  }

  function viewStats() {
    const p = S.profile, o = S.overview;
    const days = (o.last7 || []).map(function (d) { return d.focus != null ? d.focus : (d.focus_min || 0); });
    const maxD = Math.max(10, Math.max.apply(null, days.concat([10])));
    const dayNames = ["S", "S", "S", "R", "K", "J", "S"];

    return (
      '<div class="h-title">Statistik</div><p class="h-sub">Angka yang jujur — dihitung dari data lokal kamu.</p>' +

      '<div class="stat-grid">' +
      '<div class="stat-box"><b>' + p.xp + '</b><span>Total XP</span></div>' +
      '<div class="stat-box"><b>' + p.level + '</b><span>Level</span></div>' +
      '<div class="stat-box"><b>🔥 ' + p.streak + '</b><span>Streak (terbaik ' + p.best_streak + ")</span></div>" +
      '<div class="stat-box"><b>' + (o.productivity_score || 0) + '</b><span>Skor hari ini</span></div>' +
      "</div>" +

      '<div class="stat-grid">' +
      '<div class="stat-box"><b>' + o.focus_min_today + ' m</b><span>Fokus hari ini</span></div>' +
      '<div class="stat-box"><b>' + o.tasks_done_today + '</b><span>Tugas selesai</span></div>' +
      '<div class="stat-box"><b>' + o.tasks_open + '</b><span>Tugas terbuka</span></div>' +
      '<div class="stat-box"><b>' + o.tasks_overdue + '</b><span>Terlewat</span></div>' +
      "</div>" +

      '<div class="card"><h3>Fokus 7 hari terakhir (menit)</h3><div class="bars">' +
      (o.last7 || []).map(function (d, i) {
        const v = d.focus != null ? d.focus : (d.focus_min || 0);
        return '<div class="b"><i style="height:' + Math.round((v / maxD) * 100) + '%" title="' + v + ' menit"></i>' +
          "<span>" + (dayNames[i] || "") + "</span></div>";
      }).join("") + "</div></div>" +

      '<div class="card"><h3>Pencapaian · ' + p.achievements_unlocked + "/" + p.achievements_total + "</h3>" +
      '<div class="ach-grid">' + S.achs.map(function (a) {
        return '<div class="ach' + (a.unlocked ? " on" : "") + '"><span class="ic">' +
          (a.unlocked ? "✓ terbuka" : "— terkunci") + "</span><b>" + esc(a.title) + "</b><span>" + esc(a.desc) + "</span></div>";
      }).join("") + "</div></div>" +

      '<div class="card"><h3>Saran</h3>' +
      (S.recs.length ? S.recs.map(function (r) {
        return '<div class="mission"><div class="m-body"><div class="m-title">' + esc(r.title) + "</div>" +
          '<div class="muted" style="font-size:14px">' + esc(r.body || r.desc || "") + "</div></div></div>";
      }).join("") : '<div class="empty">Belum ada saran — kumpulkan datanya dulu.</div>') + "</div>" +

      '<div class="card"><h3>Papan peringkat</h3><div id="lbBox">' +
      (S.lb && S.lb.length ? S.lb.map(function (e, i) {
        return '<div class="lb-row"><span class="lb-rank">#' + (e.rank || i + 1) + "</span>" +
          "<span>" + esc(e.name) + '</span><span class="lb-score">' + e.score + "</span></div>";
      }).join("") : '<div class="empty">Belum ada data papan peringkat.</div>') + "</div>" +
      '<div class="btn-row" style="margin-top:14px">' +
      '<button class="btn ghost sm" data-act="lbFetch">Muat</button>' +
      '<button class="btn ghost sm" data-act="lbSubmit">Kirim skor saya</button></div>' +
      '<div class="mono dim" style="font-size:11.5px;margin-top:10px">Server: ' +
      (S.sync.configured ? esc(S.sync.server_url) : "belum disetel (opsional)") + "</div></div>"
    );
  }

  function viewMore() {
    const p = S.profile;
    return (
      '<div class="h-title">Lainnya</div><p class="h-sub">Akun, rutinitas, dan sinkronisasi.</p>' +

      '<div class="card"><h3>Akun</h3>' +
      '<div class="srow"><span class="grow">Nama</span><span class="val">' + esc(p.username) + "</span></div>" +
      '<div class="srow"><span class="grow">PIN</span><span class="val">6 digit · Argon2id</span></div>' +
      '<div class="srow" style="border-bottom:0"><button class="btn ghost sm" data-act="changePin">Ganti PIN</button>' +
      '<button class="btn danger sm" data-act="logout">Kunci</button></div></div>' +

      '<div class="card"><h3>Rutinitas</h3>' +
      (S.routines.length ? S.routines.map(function (r) {
        const titles = (r.tasks || r.template || []).map(function (t) { return t.title; }).filter(Boolean);
        return '<div class="mission"><div class="m-body"><div class="m-title">' + esc(r.name) + "</div>" +
          '<div class="muted" style="font-size:13.5px">' + titles.length + " tugas: " + esc(titles.slice(0, 3).join(", ")) +
          (titles.length > 3 ? "…" : "") + "</div></div>" +
          '<button class="btn primary sm" data-act="runRoutine" data-id="' + r.id + '">Jalankan</button>' +
          '<button class="del" data-act="delRoutine" data-id="' + r.id + '">×</button></div>';
      }).join("") : '<div class="empty"><b>Belum ada rutinitas</b>Pola kerja berulang? Simpan jadi satu template.</div>') +
      '<button class="btn ghost" data-act="newRoutine" style="margin-top:12px">＋ Rutinitas baru</button></div>' +

      '<div class="card"><h3>Sinkronisasi &amp; papan peringkat</h3>' +
      '<div class="srow"><span class="grow">Status</span><span class="val">' +
      (S.token ? "tersambung" : "belum tersambung") + "</span></div>" +
      '<div class="srow"><span class="grow">Backend</span><span class="val">' + esc(apiBase()) + "</span></div>" +
      '<div class="srow" style="flex-wrap:wrap;gap:10px">' +
      '<input class="input grow" id="srvUrl" style="min-width:170px" placeholder="/api atau https://…" value="' +
      esc(S.sync.server_url || CFG.apiBase || "/api") + '">' +
      '<button class="btn ghost sm" data-act="setServer">Simpan</button></div>' +
      '<div class="btn-row" style="margin-top:10px">' +
      '<button class="btn ' + (S.token ? "ghost" : "primary") + ' sm" data-act="connectServer">Sambungkan (PIN)</button>' +
      '<button class="btn ghost sm" data-act="syncNow"' + (S.token ? "" : " disabled") + ">Sinkron</button></div>" +
      '<div class="dim" style="font-size:13px;margin-top:12px">Terakhir sinkron: ' +
      (S.sync.last_sync_at ? new Date(S.sync.last_sync_at * 1000).toLocaleString("id-ID") : "belum pernah") + "</div>" +
      '<div class="dim" style="font-size:13px">Data harian tetap di perangkat. Supabase hanya menyimpan salinan ' +
      "sinkron dan papan peringkat — dijalankan fungsi Vercel di folder <code>api/</code>.</div></div>" +

      '<div class="card"><h3>Tentang</h3>' +
      '<div class="srow"><span class="grow">Engine</span><span class="val">Rust → WebAssembly</span></div>' +
      '<div class="srow"><span class="grow">Basis data</span><span class="val">SQLite (IndexedDB)</span></div>' +
      '<div class="srow" style="border-bottom:0"><span class="grow">Pelacak / iklan</span><span class="val">tidak ada</span></div></div>'
    );
  }

  function afterRender() {
    const so = $("#strictOn");
    if (so) so.onchange = function () { saveStrict({ enabled: so.checked }); };
    const sm = $("#strictMode");
    if (sm) sm.onchange = function () { saveStrict({ mode: sm.value }); };
    if (S.focus.active) paintClock();
  }

  function saveStrict(patch) {
    const next = {
      enabled: patch.enabled !== undefined ? patch.enabled : S.strict.enabled,
      mode: patch.mode || S.strict.mode,
      blocklist: S.strict.blocklist
    };
    try {
      api("strict.set", next);
      S.strict = next;
      toast("Strict mode disimpan.");
      render();
    } catch (e) {}
  }

  /* --------------------------------------------------------- actions ---- */

  document.addEventListener("click", async function (e) {
    const tabBtn = e.target.closest("[data-tab]");
    if (tabBtn) return go(tabBtn.dataset.tab);

    const el = e.target.closest("[data-act]");
    if (!el) return;
    const act = el.dataset.act;
    const id = parseInt(el.dataset.id, 10);

    try {
      if (act === "filter") { S.filter = el.dataset.k; return render(); }

      if (act === "complete") {
        const r = api("tasks.complete", { id: id });
        const names = (r.achievements || []).map(function (a) {
          return typeof a === "string" ? a : a.title;
        }).filter(Boolean);
        toast("+" + (r.xp_gained || 0) + " XP" + (names.length ? " · " + names.join(", ") : ""));
        return refresh();
      }
      if (act === "reopen") { api("tasks.reopen", { id: id }); return refresh(); }
      if (act === "del") { api("tasks.delete", { id: id }); toast("Tugas dihapus."); return refresh(); }

      if (act === "newTask") return taskModal();
      if (act === "startFocus") {
        const min = parseInt(el.dataset.min, 10);
        api("focus.start", { minutes: min, strict: S.strict.enabled });
        toast("Sesi " + min + " menit dimulai. Tetap di sini.");
        S.tab = "focus"; renderTabs();
        return refresh();
      }
      if (act === "finishFocus") {
        const r = api("focus.finalize", {});
        toast("Sesi selesai · +" + (r.xp_gained || 0) + " XP");
        return refresh();
      }
      if (act === "abortFocus") {
        api("focus.abort", { force: true });
        toast("Sesi diakhiri — cooldown aktif.");
        return refresh();
      }

      if (act === "addBlock") {
        const v = ($("#blockNew").value || "").trim();
        if (!v) return;
        const list = S.strict.blocklist.concat([v]);
        api("strict.set", { enabled: S.strict.enabled, mode: S.strict.mode, blocklist: list });
        S.strict.blocklist = list;
        toast(v + " diblokir.");
        return render();
      }
      if (act === "unblock") {
        const k = el.dataset.k;
        const list = S.strict.blocklist.filter(function (x) { return x !== k; });
        api("strict.set", { enabled: S.strict.enabled, mode: S.strict.mode, blocklist: list });
        S.strict.blocklist = list;
        return render();
      }

      if (act === "runRoutine") {
        const r = api("routines.run", { id: id });
        toast((r.created || 0) + " tugas dibuat dari template.");
        return refresh();
      }
      if (act === "delRoutine") { api("routines.delete", { id: id }); return refresh(); }
      if (act === "newRoutine") return routineModal();

      if (act === "logout") {
        api("account.logout", {});
        S.lockUser = S.profile ? S.profile.username : "";
        $("#app").classList.add("hidden");
        return renderAuth("unlock");
      }
      if (act === "changePin") return pinModal();

      if (act === "setServer") {
        const v = ($("#srvUrl").value || "").trim();
        api("settings.set", { key: "server_url", value: v });
        if (!v) api("settings.set", { key: "server_token", value: "" });
        toast(v ? "Alamat API disimpan." : "Alamat dikosongkan.");
        return refresh();
      }

      if (act === "connectServer") {
        return pinModal(
          "Sambungkan ke server",
          "PIN tidak pernah dikirim. Server hanya menerima bukti HMAC-SHA256 dari verifier.",
          async function (pin) {
            try {
              const mat = api("sync.material", { pin: pin });
              const user = (S.profile && S.profile.username) || "";
              await httpPost("/register", { username: user, salt: mat.salt, verifier: mat.verifier });
              const ch = await httpPost("/challenge", { username: user });
              const mac = await syncMac(mat.verifier, ch.nonce);
              const r = await httpPost("/respond", { username: user, nonce: ch.nonce, mac: mac });
              api("settings.set", { key: "server_token", value: r.token });
              toast("Tersambung ke " + apiBase());
              refresh();
            } catch (e) {
              toast(e.message, true);
            }
          }
        );
      }

      if (act === "syncNow") {
        try {
          const token = serverToken();
          if (!token) return toast("Sambungkan dulu dengan PIN.", true);
          await httpPost("/sync", { token: token, direction: "push", state: collectState() });
          const pulled = await httpPost("/sync", { token: token, direction: "pull" });
          const n = importTasks(pulled.state && pulled.state.tasks);
          api("settings.set", { key: "last_sync_at", value: String(nowSec()) });
          toast("Tersinkron · " + n + " tugas diimpor");
          refresh();
        } catch (e) {
          toast(e.message, true);
        }
      }

      if (act === "lbFetch") {
        try {
          const token = serverToken();
          const r = await httpPost("/leaderboard/list", token ? { token: token } : {});
          S.lb = r.entries || [];
          toast(S.lb.length ? S.lb.length + " entri dimuat" : "Papan peringkat masih kosong.");
          render();
        } catch (e) {
          toast(e.message, true);
        }
      }

      if (act === "lbSubmit") {
        try {
          const token = serverToken();
          if (!token) return toast("Sambungkan dulu dengan PIN.", true);
          const p = S.profile || {};
          const r = await httpPost("/leaderboard", {
            token: token,
            name: p.username,
            score: p.productivity_score || 0,
            level: p.level || 1,
            streak: p.streak || 0,
            xp: p.xp || 0
          });
          toast("Skor terkirim · peringkat #" + (r.rank || "-"));
          refresh();
        } catch (e) {
          toast(e.message, true);
        }
      }
    } catch (err) { /* toast sudah tampil */ }
  });

  function taskModal() {
    openModal("Tugas baru",
      '<div class="field"><label>Judul</label><input id="tTitle" maxlength="200" placeholder="mis. Kerjakan latihan bab 3" autofocus></div>' +
      '<div class="field"><label>Prioritas</label><select class="input" id="tPrio">' +
      '<option value="1">Rendah</option><option value="2" selected>Sedang</option><option value="3">Tinggi</option></select></div>' +
      '<div class="field"><label>Batas waktu (opsional)</label><input class="input" id="tDue" type="datetime-local"></div>' +
      '<div class="field"><label>Catatan (opsional)</label><textarea class="input" id="tNotes" maxlength="500"></textarea></div>',
      function (m) {
        $("#modalOk").onclick = function () {
          const title = $("#tTitle").value.trim();
          if (!title) return toast("Judulnya masih kosong.", true);
          const due = $("#tDue").value ? Math.floor(new Date($("#tDue").value).getTime() / 1000) : 0;
          try {
            api("tasks.create", {
              title: title,
              priority: parseInt($("#tPrio").value, 10),
              due_at: due,
              notes: $("#tNotes").value.trim()
            });
            closeModal();
            toast("Tugas ditambahkan.");
            refresh();
          } catch (e) {}
        };
        setTimeout(function () { const t = $("#tTitle"); if (t) t.focus(); }, 60);
      });
  }

  function routineModal() {
    openModal("Rutinitas baru",
      '<div class="field"><label>Nama</label><input id="rName" maxlength="60" placeholder="mis. Pagi sekolah"></div>' +
      '<div class="field"><label>Tugas 1</label><input class="rTask" maxlength="200" placeholder="mis. Sarapan"></div>' +
      '<div class="field"><label>Tugas 2</label><input class="rTask" maxlength="200" placeholder="mis. Cek jadwal hari ini"></div>' +
      '<div class="field"><label>Tugas 3 (opsional)</label><input class="rTask" maxlength="200" placeholder="mis. Siapkan tas"></div>',
      function (m) {
        $("#modalOk").onclick = function () {
          const name = $("#rName").value.trim();
          const tasks = Array.prototype.map.call(m.querySelectorAll(".rTask"), function (i) {
            return { title: i.value.trim() };
          }).filter(function (t) { return t.title; });
          if (!name) return toast("Nama rutinitas wajib diisi.", true);
          if (!tasks.length) return toast("Minimal satu tugas.", true);
          try {
            api("routines.create", { name: name, template: tasks });
            closeModal();
            toast("Rutinitas dibuat.");
            refresh();
          } catch (e) {}
        };
      });
  }

  function pinModal(title, sub, onOk) {
    // single-PIN variant (e.g. "connect to server")
    if (onOk) {
      openModal(
        title || "Masukkan PIN",
        '<p class="muted" style="margin-top:0">' + (sub || "Masukkan PIN 6 digit kamu.") + "</p>" +
        '<div class="field"><label>PIN</label><input class="pin" id="pPin" type="password" inputmode="numeric" maxlength="6" autofocus></div>',
        function () {
          $("#modalOk").textContent = "Lanjut";
          $("#modalOk").onclick = function () {
            const n = $("#pPin").value.trim();
            if (!/^\d{6}$/.test(n)) return toast("PIN harus 6 angka.", true);
            closeModal();
            onOk(n);
          };
        }
      );
      return;
    }

    openModal(title || "Ganti PIN",
      '<p class="muted" style="margin-top:0">' + (sub || "Masukkan PIN lama dan PIN baru (6 digit).") + "</p>" +
      '<div class="field"><label>PIN lama</label><input class="pin" id="pOld" type="password" inputmode="numeric" maxlength="6"></div>' +
      '<div class="field"><label>PIN baru</label><input class="pin" id="pNew" type="password" inputmode="numeric" maxlength="6"></div>',
      function (m) {
        $("#modalOk").onclick = function () {
          const o = $("#pOld").value.trim(), n = $("#pNew").value.trim();
          if (!/^\d{6}$/.test(n)) return toast("PIN baru harus 6 angka.", true);
          try {
            api("account.change_pin", { old_pin: o, new_pin: n });
            closeModal();
            toast("PIN diganti.");
          } catch (e) {}
        };
      });
  }

  /* ---------------------------------------------------- focus timer ----- */

  function paintClock() {
    const c = $("#clock");
    if (!c || !S.focus.active) return;
    const rem = Math.max(0, (S.focus.ends_at || 0) - nowSec());
    c.textContent = fmtClock(rem);
  }

  setInterval(async function () {
    if (!Mod || !S.profile) return;
    if (S.focus.active) {
      paintClock();
      const rem = (S.focus.ends_at || 0) - nowSec();
      if (rem <= 0) {
        try {
          const r = raw("focus.finalize", {});
          if (r.ok) { toast("Sesi selesai otomatis · XP masuk"); refresh(); }
        } catch (e) {}
      }
    }
  }, 1000);

  /* strict mode: leaving the page during a session counts as a violation */
  function onLeavePage() {
    if (!Mod || !S.focus.active || !S.strict.enabled) return;
    const r = raw("focus.violation", { pkg: "web.tab", seconds: 5 });
    if (r && r.ok !== false) {
      S.focus.violations = (S.focus.violations || 0) + 1;
      $("#strictCount").textContent = S.focus.violations + " pelanggaran pada sesi ini";
      $("#strictOverlay").classList.remove("hidden");
      refresh(); // repaint the session view with the updated violation count
    }
  }
  $("#strictBack").onclick = function () {
    $("#strictOverlay").classList.add("hidden");
    refresh();
  };

  /* ----------------------------------------------------------- boot ----- */

  async function boot() {
    const msg = $("#bootMsg");
    try {
      msg.textContent = "MEMUAT MESIN RUST…";
      Mod = await FocusForgeModule();

      try { Mod.FS.mkdir("/focusforge"); } catch (e) {}
      try {
        Mod.FS.mount(Mod.FS.filesystems.IDBFS, {}, "/focusforge");
      } catch (e) { console.warn("IDBFS gagal, pakai memori", e); }

      await new Promise(function (res) {
        try {
          Mod.FS.syncfs(true, function (err) {
            if (err) console.warn("muat penyimpanan:", err);
            res();
          });
        } catch (e) { res(); }
      });

      const dir = enc.encode("/focusforge");
      const dp = Mod._ff_alloc(dir.length);
      new Uint8Array(Mod.HEAPU8.buffer, dp, dir.length).set(dir);
      const rc = Mod._ff_init(dp, dir.length);
      Mod._ff_free(dp, dir.length);
      if (rc !== 0) throw new Error("engine init gagal");

      msg.textContent = "MENYIAPKAN ANTARMUKA…";
      const st = raw("account.status", {});
      $("#boot").classList.add("hidden");

      if (!st.created) {
        renderAuth("create");
      } else if (!st.unlocked) {
        S.lockUser = "";
        const info = raw("account.status", {});
        S.lockUser = info.username || "";
        if (!S.lockUser) {
          // session locked: username isn't exposed while locked; ask for it
          renderAuthAskUser();
        } else {
          renderAuth("unlock");
        }
      } else {
        enterApp();
      }
    } catch (e) {
      console.error(e);
      msg.textContent = "GAGAL: " + e.message;
      $("#boot").insertAdjacentHTML("beforeend",
        '<p style="color:#f87171">Coba muat ulang halaman.</p>');
    }
  }

  /* when locked the engine hides the username — ask for it, then PIN */
  function renderAuthAskUser() {
    const el = $("#auth");
    el.classList.remove("hidden");
    el.innerHTML =
      '<div class="auth-logo"><svg width="24" height="24" viewBox="0 0 64 64">' +
      '<rect width="64" height="64" rx="8" fill="#16a34a"/>' +
      '<path d="M34 10 L18 36 h11 l-3 18 L46 26 h-12 z" fill="#ffffff"/></svg>FocusForge</div>' +
      "<h1>Buka FocusForge</h1>" +
      '<p class="sub">Masukkan nama dan PIN kamu.</p>' +
      '<div class="field"><label>Nama</label><input id="fUser" maxlength="24" autocomplete="username"></div>' +
      '<div class="field"><label>PIN</label><input id="fPin" class="pin" type="password" inputmode="numeric" maxlength="6"></div>' +
      '<button class="btn primary" id="goLogin">Buka</button>';
    $("#goLogin").onclick = function () {
      S.lockUser = $("#fUser").value.trim();
      renderAuth("unlock");
    };
  }

  async function enterApp() {
    $("#auth").classList.add("hidden");
    $("#boot").classList.add("hidden");
    $("#app").classList.remove("hidden");
    renderTabs();
    try {
      await loadAll();
      await render();
    } catch (e) {
      toast(e.message, true);
    }
  }

  boot();
})();
