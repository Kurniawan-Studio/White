/* Smoke test terhadap deployment sungguhan di GitHub Pages. */
const { JSDOM, VirtualConsole } = require("jsdom");
const { webcrypto } = require("crypto");

const BASE = "https://kurniawan-studio.github.io/White/";
let fail = 0;
const t = (n, c, x) => { console.log((c ? "PASS " : "FAIL ") + n + (!c && x ? " :: " + x : "")); if (!c) fail++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function waitFor(fn, ms = 30000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) { try { const v = fn(); if (v) return v; } catch (e) {} await sleep(150); }
  return null;
}

(async () => {
  // 1. landing page
  const vc = new VirtualConsole();
  const dom = await JSDOM.fromURL(BASE, { runScripts: "dangerously", resources: "usable", virtualConsole: vc });
  const w = dom.window;
  t("landing page termuat", /White/.test(w.document.title), w.document.title);
  t("2 tombol utama ada", w.document.querySelectorAll('a[href*="White-1.0.0.apk"]').length >= 2 &&
    w.document.querySelectorAll('a[href="app.html"]').length >= 2);
  const iframe = w.document.querySelector("iframe");
  t("pratinjau live ada", !!iframe);

  // 2. web app: engine WASM benar-benar termuat dari hosting
  const vc2 = new VirtualConsole();
  const dom2 = await JSDOM.fromURL(BASE + "app.html", {
    runScripts: "dangerously",
    resources: "usable",
    virtualConsole: vc2,
    beforeParse(window) {
      window.WebAssembly = WebAssembly;
      window.TextEncoder = TextEncoder;
      window.TextDecoder = TextDecoder;
      window.scrollTo = () => {};
      Object.defineProperty(window, "crypto", { configurable: true, value: webcrypto });
      window.fetch = (url, opts) => fetch(new URL(url, BASE).href, opts);
    }
  });
  const w2 = dom2.window;
  const authUp = await waitFor(() => {
    const a = w2.document.querySelector("#auth");
    const b = w2.document.querySelector("#boot");
    return a && b && b.classList.contains("hidden");
  });
  t("engine WASM boot dari hosting", !!authUp, (w2.document.querySelector("#boot") || {}).textContent);
  t("form auth tampil (bukan error)", !!(w2.document.querySelector("#fUser") || w2.document.querySelector("#fPin")));

  console.log(fail === 0 ? "\nLIVE SITE OK" : "\n" + fail + " TEST(S) FAILED");
  process.exit(fail === 0 ? 0 : 1);
})().catch((e) => { console.error("HARNESS ERROR", e); process.exit(2); });
