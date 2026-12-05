#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-or-later
// Takes the screenshots of docs/HANDBUCH.md (de) and docs/USER_GUIDE.md (en) from the browser demo (demo library, no real data).
//
//   ./dev.sh bash -c 'cd ui && npm run dev'          # in one terminal (port 1420)
//   node scripts/screenshots.mjs [url] [out dir] [de|en]
//   defaults: http://localhost:1420, docs/images (de) or docs/images/en (en), de
//
// Drives a headless Chromium (CHROMIUM env var, default `chromium`) over the DevTools protocol;
// needs Node 22+ (built-in WebSocket) and nothing else.

import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const URL_ = process.argv[2] || "http://localhost:1420";
const LANG = process.argv[4] || "de";
const OUT =
  process.argv[3] || (LANG === "de" ? "docs/images" : `docs/images/${LANG}`);
/** UI texts the script clicks on, and the file names, per language. */
const TEXT = {
  de: {
    read: "Datei lesen",
    readFolder: "Ordner lesen",
    drive: "Laufwerk",
    copy: "kopieren",
    analyze: "Analyse",
    tags: "Tags ergänzen",
    lookup: "nachschlagen",
    settings: "Einstellungen",
    tools: "Werkzeuge",
    duplicates: "Duplikate",
    findDup: "Duplikate suchen",
    quality: "Qualität",
    checkAll: "Alle Tracks prüfen",
    gigcues: "Gig-Cues",
    chooseStick: "Stick wählen",
    editRules: "Regeln bearbeiten",
    next: "Nächster Track",
  },
  en: {
    read: "Read file",
    readFolder: "Read folder",
    drive: "Drive letter",
    copy: "Copy audio",
    analyze: "Analyse",
    tags: "Complete tags",
    lookup: "Look up",
    settings: "Settings",
    tools: "Tools",
    duplicates: "Duplicates",
    findDup: "Find duplicates",
    quality: "Quality",
    checkAll: "Check all tracks",
    gigcues: "Gig cues",
    chooseStick: "Choose stick",
    editRules: "Edit rules",
    next: "Next track",
  },
}[LANG];
const NAMES = {
  de: {},
  en: {
    "01-uebersicht": "01-overview",
    "03-metadaten": "03-metadata",
    "04-spalten": "04-columns",
    "06-rueckgaengig": "06-undo",
    "07-musikordner": "07-folder",
    "09-analyse": "09-analysis",
    "10-einstellungen": "10-settings",
    "12-duplikate": "12-duplicates",
    "13-qualitaet": "13-quality",
    "16-set-planer": "16-set-planner",
  },
}[LANG];
if (!TEXT) throw new Error(`unknown language ${LANG}`);
const W = 1440;
const H = 900;
const PORT = 9333;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function connect() {
  for (let i = 0; i < 50; i++) {
    try {
      const pages = await (
        await fetch(`http://127.0.0.1:${PORT}/json/list`)
      ).json();
      const page = pages.find((p) => p.type === "page");
      if (page) return new WebSocket(page.webSocketDebuggerUrl);
    } catch {
      // not up yet
    }
    await sleep(200);
  }
  throw new Error("Chromium did not start");
}

function client(ws) {
  let id = 0;
  const waiting = new Map();
  ws.onmessage = (m) => {
    const msg = JSON.parse(m.data);
    const w = waiting.get(msg.id);
    if (!w) return;
    waiting.delete(msg.id);
    if (msg.error) w.reject(new Error(msg.error.message));
    else w.resolve(msg.result);
  };
  return (method, params = {}) =>
    new Promise((resolve, reject) => {
      waiting.set(++id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
}

const profile = mkdtempSync(join(tmpdir(), "opencrate-shots-"));
const browser = spawn(
  process.env.CHROMIUM ?? "chromium",
  [
    "--headless=new",
    `--remote-debugging-port=${PORT}`,
    `--user-data-dir=${profile}`,
    "--hide-scrollbars",
    "--lang=de-DE",
    `--window-size=${W},${H}`,
    "about:blank",
  ],
  { stdio: "ignore" },
);

try {
  const ws = await connect();
  await new Promise((r) => (ws.onopen = r));
  const send = client(ws);
  await send("Emulation.setDeviceMetricsOverride", {
    width: W,
    height: H,
    deviceScaleFactor: 1,
    mobile: false,
  });

  /** Runs `fn` (source of an async arrow function) in the page with the helpers below. */
  const run = async (fn) => {
    const helpers = `
      const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
      const $ = (s) => document.querySelector(s);
      const $$ = (s) => [...document.querySelectorAll(s)];
      const byText = (sel, text) => $$(sel).find((e) => e.textContent.trim().includes(text));
      const click = async (el, wait = 250) => { if (!el) throw new Error('element not found'); el.click(); await sleep(wait); };
      const menuAt = async (el, dx = 20, dy = 10) => {
        const r = el.getBoundingClientRect();
        el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + dx, clientY: r.top + dy }));
        await sleep(250);
      };
      const key = async (k, opts = {}) => { window.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, ...opts })); await sleep(300); };
      const input = async (el, value) => {
        el.value = value;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        await sleep(150);
      };`;
    const r = await send("Runtime.evaluate", {
      expression: `(async () => { ${helpers}; return await (${fn})(); })()`,
      awaitPromise: true,
      returnByValue: true,
    });
    if (r.exceptionDetails)
      throw new Error(r.exceptionDetails.exception?.description ?? "error");
    return r.result.value;
  };

  const shot = async (name, clip) => {
    await sleep(300);
    const r = await send("Page.captureScreenshot", {
      format: "png",
      ...(clip ? { clip: { ...clip, scale: 1 } } : {}),
    });
    writeFileSync(
      join(OUT, `${NAMES[name] ?? name}.png`),
      Buffer.from(r.data, "base64"),
    );
    console.log(`${NAMES[name] ?? name}.png`);
  };
  /** Bounding box of an element, for clipped screenshots. */
  const box = (sel, pad = 0) =>
    run(`async () => {
      const r = $(${JSON.stringify(sel)}).getBoundingClientRect();
      return { x: Math.max(0, r.left - ${pad}), y: Math.max(0, r.top - ${pad}),
               width: r.width + 2 * ${pad}, height: r.height + 2 * ${pad} };
    }`);

  const fresh = async () => {
    await send("Page.navigate", { url: URL_ });
    await sleep(800);
    await run(`async () => {
      localStorage.clear();
      localStorage.setItem('opencrate.locale', '${LANG}');
      localStorage.setItem('opencrate.settings', JSON.stringify({
        columns: ['index', 'cover', 'color', 'title', 'artist', 'album', 'bpm', 'key', 'energy', 'duration', 'rating', 'status'],
      }));
    }`);
    await send("Page.reload");
    await sleep(1200);
  };

  mkdirSync(OUT, { recursive: true });
  await fresh();

  // Library with a loaded track.
  await run(`async () => {
    await click($$('.row')[5], 600);
    // Move the playhead into the track (Shift+→ jumps 16 beats).
    for (let i = 0; i < 8; i++) await key('ArrowRight', { code: 'ArrowRight', shiftKey: true });
  }`);
  await shot("01-uebersicht");
  await shot("02-track-panel", await box(".panel"));

  // Metadata editor.
  await run(
    `async () => { await key('i', { ctrlKey: true }); await sleep(400); }`,
  );
  await shot("03-metadaten");
  await run(`async () => { await key('i', { ctrlKey: true }); }`);

  // Column menu on the table header.
  await run(`async () => { await menuAt($('.thead'), 380, 12); }`);
  const head = await box(".content");
  await shot("04-spalten", { x: head.x, y: head.y, width: 640, height: 470 });
  await run(
    `async () => { document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); await sleep(200); }`,
  );

  // Playlists: open a playlist and the tree's context menu.
  await fresh();
  await run(`async () => {
    await click(byText('.node', 'Friday Set'), 500);
    await menuAt(byText('.node', 'Warm Up'), 150, 10);
  }`);
  await shot("05-playlists", { x: 0, y: 0, width: 900, height: 480 });

  // Undo: rate a track, undo it.
  await fresh();
  await run(`async () => {
    await click($$('.row')[2], 500);
    const stars = $$('.row')[2].querySelectorAll('.stars button');
    await click(stars[4], 400);
    await key('z', { ctrlKey: true });
  }`);
  await shot("06-rueckgaengig", { x: 0, y: H - 110, width: W, height: 110 });

  // Music folder import with preview (the first card).
  await fresh();
  await run(`async () => {
    await click(byText('.sidebar nav .item', 'Import'), 400);
    await input($('.view .field input'), '/home/dj/Music/New');
    await click(byText('.actions .primary', '${TEXT.readFolder}'), 1200);
  }`);
  await shot("07-musikordner");

  // Import from Mixxx with preview.
  await fresh();
  await run(`async () => {
    await click(byText('.sidebar nav .item', 'Import'), 400);
    await click(byText('.card', 'Mixxx'), 300);
    const path = $('.view .field input');
    if (!path.value) await input(path, '/home/dj/.mixxx/mixxxdb.sqlite');
    await click(byText('.actions .primary', '${TEXT.read}'), 1200);
  }`);
  await shot("07-import");

  // Export to a stick for Traktor on Windows.
  await run(`async () => {
    await click(byText('.sidebar nav .item', 'Export'), 400);
    await click(byText('.card', 'Traktor'), 200);
    const party = byText('.lists label', 'Friday Set');
    await click(party.querySelector('input'), 200);
    await input($('.view .field .line input'), '/media/dj/STICK');
    const vol = byText('.view label.field', '${TEXT.drive}')?.querySelector('input');
    if (vol) await input(vol, 'E:');
    const copy = byText('.view label.check', '${TEXT.copy}')?.querySelector('input');
    if (copy && !copy.checked) await click(copy, 200);
    // The preview updates by itself.
    await sleep(1000);
  }`);
  await shot("08-export");

  // Analysis and settings.
  await run(
    `async () => { await click(byText('.sidebar nav .item', '${TEXT.analyze}'), 400); }`,
  );
  await shot("09-analyse");
  await run(
    `async () => { await click(byText('.sidebar nav .item', '${TEXT.settings}'), 500); }`,
  );
  await shot("10-einstellungen");

  // Tags from MusicBrainz: look up the incomplete tracks, show the suggestions.
  await fresh();
  await run(`async () => {
    await click(byText('.sidebar nav .item', '${TEXT.tags}'), 400);
    await click(byText('.actions .primary', '${TEXT.lookup}'), 200);
    for (let i = 0; i < 100 && !$('.results'); i++) await sleep(300);
    await sleep(300);
  }`);
  await shot("11-tags");

  // Tools: duplicates found in the demo library.
  await fresh();
  await run(`async () => {
    await click(byText('.sidebar nav .item', '${TEXT.tools}'), 400);
    await click(byText('.view .tabs button', '${TEXT.duplicates}'), 300);
    await click(byText('.view .actions button', '${TEXT.findDup}'), 600);
  }`);
  await shot("12-duplikate");

  // Tools: quality check of the demo library.
  await run(`async () => {
    await click(byText('.view .tabs button', '${TEXT.quality}'), 300);
    await click(byText('.view .actions button', '${TEXT.checkAll}'), 200);
    for (let i = 0; i < 100 && !$('.results'); i++) await sleep(200);
    await sleep(300);
  }`);
  await shot("13-qualitaet");

  // Tools: cues taken back from a played stick (demo data).
  await fresh();
  await run(`async () => {
    await click(byText('.sidebar nav .item', '${TEXT.tools}'), 400);
    await click(byText('.view .tabs button', '${TEXT.gigcues}'), 300);
    await click(byText('.view .actions button', '${TEXT.chooseStick}'), 200);
    for (let i = 0; i < 100 && !$('.gig'); i++) await sleep(200);
    await sleep(300);
  }`);
  await shot("14-gig-cues");

  // Smart playlist with its rule editor (demo list "House 120–126").
  await fresh();
  await run(`async () => {
    const node = byText('.tree .node', 'House 120');
    await click(node, 500);
    const r = node.getBoundingClientRect();
    node.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: r.left + 20, clientY: r.top + 10 }));
    await sleep(250);
    await click(byText('.menu button, [role=menuitem]', '${TEXT.editRules}'), 600);
  }`);
  await shot("15-smart-playlist");

  // Set planner after an analysed track, energy going up.
  await fresh();
  await run(`async () => {
    const rows = [...document.querySelectorAll('.table .row')];
    const row = rows.find((r) => r.querySelector('.energy')) || rows[0];
    row.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    await sleep(600);
    await click(byText('.toolbar button', '${TEXT.next}'), 600);
    await click(document.querySelector('.toolbar .plan button'), 600);
  }`);
  await shot("16-set-planer");

  ws.close();
} finally {
  browser.kill();
  await sleep(300);
  rmSync(profile, { recursive: true, force: true });
}
