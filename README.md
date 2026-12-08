# White

Kode: https://github.com/Kurniawan-Studio/White

**Aplikasi produktivitas dengan mesin Rust** — tugas berdeadline, mode fokus dengan
cooldown, strict mode, XP/level/streak/pencapaian, misi harian, skor produktivitas,
rutinitas, dan papan peringkat. Offline dulu, sync kemudian. Tanpa email, tanpa iklan,
tanpa pelacak.

<p align="center">
  <a href="docs/download/White-1.0.0.apk"><img src="https://img.shields.io/badge/Unduh%20APK-8.2%20MB-16a34a?style=for-the-badge" alt="Unduh APK"></a>
  <a href="docs/app.html"><img src="https://img.shields.io/badge/Pakai%20di%20Web-live-16a34a?style=for-the-badge" alt="Buka web app"></a>
  <a href="docs/index.html"><img src="https://img.shields.io/badge/Landing%20page-docs-16a34a?style=for-the-badge" alt="Landing page"></a>
</p>

## Dua cara memakainya

| | **Unduh APK** | **Pakai di web** |
|---|---|---|
| Untuk | HP Android 8.0+ | Browser apa pun |
| Install | ya (8,2 MB) | tidak perlu |
| Data harian | SQLite di penyimpanan HP | IndexedDB di browser (IDBFS) |
| Notifikasi, screen time, blokir aplikasi | ✅ penuh | ⚠️ web: pelanggaran pindah tab |
| Mesin | Rust → `libwhite_core.so` | Rust → `white.wasm` |
| Papan peringkat | server Rust (`server/`) atau API Vercel | API Vercel → Supabase |

Keduanya menjalankan **kode Rust yang sama persis**: SQLite, Argon2id, aturan XP,
cooldown, dan strict mode tidak pernah ditulis ulang di UI.

## Tampilan

Putih, hijau, abu-abu. Font sistem, sudut siku-siku sederhana, tanpa efek-efek.
Tampilan web dan Android mengikuti bahasa visual yang sama: tombol besar, teks
terbaca jelas, kontras tinggi.

## Struktur repo

```
core/         mesin produksi (Rust): db, account, tasks, focus, game, stats,
              strict, routines, sync, api — satu tabel dispatch JSON
android/      jembatan JNI (nativeInit / nativeCall) → libwhite_core.so
web/          crate staticlib yang di-link emcc → white.wasm + glue
server/       server sync & papan peringkat (Rust, tiny_http, port 8080)
app/          aplikasi Android (Kotlin, Material3 Views, tanpa Compose)
api/          fungsi Vercel (Node) — protokol identik dengan server Rust
lib/          helper: akses Supabase (PostgREST), kripto, helper HTTP
supabase/     schema.sql — tabel + RLS
docs/         situs: landing page + web app (mesin WASM) + config.js
test/         test API (Node) dan test web app (jsdom + WASM asli)
```

## Deploy ke Vercel + Supabase

Landing page dan web app ada di `docs/`, API-nya di `api/`. Keduanya bisa di-host
di Vercel; database memakai Supabase.

**1. Buat proyek Supabase**
- Dashboard → SQL Editor → tempel `supabase/schema.sql` → Run.
- Settings → API → salin **Project URL** dan **service_role** key.

**2. Siapkan env var di Vercel**
- Project → Settings → Environment Variables:
  - `SUPABASE_URL` = `https://<project-ref>.supabase.co`
  - `SUPABASE_SERVICE_ROLE_KEY` = kunci service_role (rahasia, jangan taruh di repo)

**3. Deploy**
- Import repo GitHub ke Vercel.
- Settings → Build & Development → **Output Directory** = `docs`
  (bisa juga lewat `vercel.json` yang sudah ada).
- Deploy. Fungsi di `api/` otomatis tersedia di `/api/*`.

**4. Alur di web app**
- Web app memakai alamat API dari `docs/config.js` (default `/api`).
- Kalau situsnya di-host di luar Vercel (mis. GitHub Pages), isi URL lengkap
  proyek Vercel di `docs/config.js`:
  `apiBase: "https://<project>.vercel.app/api"`.
- Di app: **Lainnya → Sambungkan (PIN) → Sinkron**. PIN tidak pernah dikirim;
  server hanya menerima bukti HMAC-SHA256.

> Tabel Supabase dikunci dengan RLS tanpa policy, jadi tidak bisa diakses dari
> browser. Hanya fungsi Vercel (service role) yang menyentuh data.

## Build

### APK

```bash
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-arm64 ANDROID_HOME=$HOME/android-sdk
cargo build --release -p white_android --target aarch64-linux-android
cargo build --release -p white_android --target armv7-linux-androideabi
cargo build --release -p white_android --target x86_64-linux-android
cp target/<triple>/release/libwhite_core.so app/src/main/jniLibs/<abi>/
gradle assembleDebug assembleRelease
# → app/build/outputs/apk/{debug,release}/*.apk
```

### Mesin (WASM)

```bash
cd web && CC_wasm32_unknown_emscripten=emcc AR_wasm32_unknown_emscripten=emar \
  cargo build --release --target wasm32-unknown-emscripten
cd .. && emcc target/wasm32-unknown-emscripten/release/libwhite_web.a \
  -o docs/white.js \
  -sEXPORTED_FUNCTIONS=_ff_init,_ff_alloc,_ff_free,_ff_call,_ff_result_len \
  -sEXPORTED_RUNTIME_METHODS=FS,HEAPU8,UTF8ToString,stringToUTF8,lengthBytesUTF8 \
  -sMODULARIZE=1 -sEXPORT_NAME=WhiteModule \
  -sALLOW_MEMORY_GROWTH=1 -sINITIAL_MEMORY=33554432 -sENVIRONMENT=web,worker,node \
  -lidbfs.js -fwasm-exceptions
```

## Uji

```bash
cargo test --workspace     # mesin: alur integrasi penuh + golden vector HMAC
npm install && npm test    # API Vercel + web app end-to-end (jsdom + WASM asli)
npm run test:live          # smoke test deployment GitHub Pages yang sudah live
```

`npm test` menjalankan:
- `test/api.test.js` — protokol `register → challenge → respond → sync → leaderboard`
  di atas tiruan PostgREST, termasuk kasus mac salah, nonce dipakai ulang, token
  palsu, dan Supabase belum dikonfigurasi.
- `test/webapp.test.js` — aplikasi web sungguhan: buat akun, tugas, XP, sesi fokus,
  pelanggaran strict, rutinitas, **sambung ke server → sinkron → papan peringkat**
  lewat fungsi `api/*`, lalu **reload** untuk memastikan data bertahan.

Golden vector yang sama diuji dua kali: `core/tests/protocol.rs` (Rust) dan
`test/api.test.js` (JS), jadi klien Rust dan klien browser tidak mungkin berbeda
rahasianya.

## Keamanan

- PIN 6 digit di-hash **Argon2id**, tidak pernah disimpan mentah.
- Autentikasi server pakai challenge–response **HMAC-SHA256**: server hanya
  melihat verifier turunan + bukti HMAC, tidak pernah melihat PIN.
- Nonce satu kali pakai; token bearer disimpan di tabel `ff_tokens`.
- Tidak ada akun email, tidak ada analytics, tidak ada SDK iklan.
- Basis data lokal (SQLite WAL) adalah sumber kebenaran; server hanya untuk
  salinan sync dan papan peringkat, dan sepenuhnya opsional.

## Status jujur

| Fitur | Android | Web |
|---|---|---|
| Akun PIN + sesi | ✅ | ✅ |
| Tugas (CRUD, prioritas, tenggat, pengingat) | ✅ notifikasi lokal | ✅ (tanpa notifikasi) |
| Mode fokus + cooldown + penalti | ✅ | ✅ |
| Strict mode | ✅ blokir aplikasi via UsageStats | ✅ deteksi pindah tab |
| XP/level/streak/pencapaian/misi/skor | ✅ | ✅ |
| Rutinitas & rekomendasi | ✅ | ✅ |
| Screen time / usage tracking | ✅ | ❌ tidak tersedia di browser |
| Sinkronisasi | ✅ lewat server Rust (http/LAN) | ✅ lewat API Vercel + Supabase (https) |
| Papan peringkat | ✅ | ✅ |
| Landing page + web app | — | ✅ `docs/` |

Catatan jujur soal sinkronisasi:
- **Web** memakai API Vercel + Supabase (HTTPS, sudah diuji end-to-end).
- **Android** memakai server Rust (`server/`, protokol identik) lewat HTTP. Untuk
  menunjuk Android langsung ke Vercel (HTTPS) perlu `ureq` dengan dukungan TLS —
  itu belum diaktifkan, jadi Android memakai server Rust sendiri.
- Sync memprioritaskan tugas (judul, prioritas, tenggat, catatan). ID tugas
  berbeda antar perangkat, jadi penggabungan mencocokkan judul; state yang
  sama persis baru ada kalau kedua sisi memakai build yang sama.

## Lisensi

MIT.
