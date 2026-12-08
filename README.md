# FocusForge

**Aplikasi produktivitas dengan mesin Rust** — tugas berdeadline, mode fokus dengan
cooldown, strict mode, XP/level/streak/pencapaian, misi harian, skor produktivitas,
rutinitas, dan papan peringkat. Offline dulu, sync kemudian. Tanpa email, tanpa iklan,
tanpa pelacak.

<p align="center">
  <a href="docs/download/FocusForge-1.0.0.apk"><img src="https://img.shields.io/badge/Unduh%20APK-8.2%20MB-7C6CF6?style=for-the-badge" alt="Unduh APK"></a>
  <a href="docs/app.html"><img src="https://img.shields.io/badge/Pakai%20di%20Web-live-0a0a0c?style=for-the-badge&labelColor=0a0a0c" alt="Buka web app"></a>
  <a href="docs/index.html"><img src="https://img.shields.io/badge/Landing%20page-docs-131318?style=for-the-badge&labelColor=131318" alt="Landing page"></a>
</p>

## Dua cara memakainya

| | **Unduh APK** | **Pakai di web** |
|---|---|---|
| Untuk | HP Android 8.0+ | Browser apa pun |
| Install | ya (8,2 MB) | tidak perlu |
| Data | SQLite di penyimpanan HP | IndexedDB di browser |
| Notifikasi, screen time, blokir aplikasi | ✅ penuh | ⚠️ web: pelanggaran pindah tab |
| Mesin | Rust → `libfocusforge_core.so` | Rust → `focusforge.wasm` |

Keduanya menjalankan **kode Rust yang sama persis**: SQLite, Argon2id, aturan XP,
cooldown, dan strict mode tidak pernah ditulis ulang di UI.

## Struktur repo

```
core/      mesin produksi (Rust): db, account, tasks, focus, game, stats,
           strict, routines, sync, api — satu tabel dispatch JSON
android/   jembatan JNI (nativeInit / nativeCall) → libfocusforge_core.so
web/       crate staticlib yang di-link emcc → focusforge.wasm + glue
server/    server sync & papan peringkat ringan (tiny_http, port 8080)
app/       aplikasi Android (Kotlin, Material3 Views, tanpa Compose)
docs/      situs GitHub Pages: landing page + web app (mesin WASM)
```

## Build

### APK

```bash
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-arm64 ANDROID_HOME=$HOME/android-sdk
# .so per ABI:
cargo build --release -p focusforge_android --target aarch64-linux-android
cargo build --release -p focusforge_android --target armv7-linux-androideabi
cargo build --release -p focusforge_android --target x86_64-linux-android
cp target/<triple>/release/libfocusforge_core.so app/src/main/jniLibs/<abi>/
gradle assembleDebug assembleRelease
# → app/build/outputs/apk/{debug,release}/*.apk
```

### Mesin (uji)

```bash
cargo test --workspace          # alur uji integrasi penuh
```

### Web (WASM)

```bash
cd web && CC_wasm32_unknown_emscripten=emcc AR_wasm32_unknown_emscripten=emar \
  cargo build --release --target wasm32-unknown-emscripten
cd .. && emcc target/wasm32-unknown-emscripten/release/libfocusforge_web.a \
  -o docs/focusforge.js \
  -sEXPORTED_FUNCTIONS=_ff_init,_ff_alloc,_ff_free,_ff_call,_ff_result_len \
  -sEXPORTED_RUNTIME_METHODS=FS,HEAPU8,UTF8ToString,stringToUTF8,lengthBytesUTF8 \
  -sMODULARIZE=1 -sEXPORT_NAME=FocusForgeModule \
  -sALLOW_MEMORY_GROWTH=1 -sINITIAL_MEMORY=33554432 -sENVIRONMENT=web,worker,node \
  -lidbfs.js -fwasm-exceptions
```

## Keamanan

- PIN 6 digit di-hash **Argon2id** (bukan bcrypt/md5), tidak pernah disimpan mentah.
- Sinkronisasi memakai challenge–response **HMAC-SHA256**, bukan kirim PIN ke server.
- Tidak ada akun email, tidak ada analytics, tidak ada SDK iklan.
- Basis data lokal (SQLite WAL) adalah sumber kebenaran; server hanya untuk
  merge dan papan peringkat, dan sepenuhnya opsional.

## Status jujur

| Fitur | Android | Web |
|---|---|---|
| Akun PIN + sesi | ✅ | ✅ |
| Tugas (CRUD, prioritas, tenggat, pengingat) | ✅ notifikasi lokal | ✅ (tanpa notifikasi) |
| Mode fokus + cooldown + penalti | ✅ | ✅ |
| Strict mode | ✅ blokir aplikasi via UsageStats | ✅ deteksi pindah tab |
| XP/level/streak/pencapaian/misi/skor | ✅ | ✅ |
| Rutinitas & rekomendasi | ✅ | ✅ |
| Screen time / usage tracking | ✅ | ❌ (tidak tersedia di browser) |
| Sync + papan peringkat | ✅ (server opsional) | ✅ (butuh server, JS-free path) |
| Landing page + web app | — | ✅ `docs/` |

Uji: `cargo test --workspace` (alur penuh) · uji e2e web (jsdom + WASM asli):
buat akun → tugas → XP → sesi fokus → pelanggaran strict → rutinitas →
kunci/buka PIN → **reload, data tetap ada**.

## Lisensi

MIT.
