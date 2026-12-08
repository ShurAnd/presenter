# Presentator Architecture v2 — OOXML/Tauri feasibility prototype

This is an isolated package №2 spike. It is **not** a Presentator Controller and not
connected to production modules, Fleet, COM, the current operator PowerPoint or the
Agent runtime.

**Result: decision C — controlled pilot only.** Rendering, forward animation steps,
triggers, embedded media, Tauri/WebView2, offline assets and the one-EXE Variant B
work. A public in-container show API, step state/events and step-level Previous are
missing; three rapid Next clicks at 120 ms applied 2 of 3 steps. Full report:
`docs/architecture-v2/13_OOXML_FEASIBILITY.md`.

## What is here

- `src/engine/OoxmlAdapter.ts` — the only layer that touches the player package.
- `src/engine/CommandDispatcher.ts` — one user input → one OperationId → one local
  call, with a Fleet-recipient simulator.
- `src/App.tsx` — small React shell: local PPTX picker, stage, thumbnail strip,
  Previous/Next/GoTo, slide counter, animation indicator, diagnostics.
- `src-tauri/` — Tauri 2 shell with a minimal capability set.
- `fixtures/` — PPTX evidence corpus, including the generated Wheel,
  effect and interactive-trigger decks.
- `scripts/` — reproducible PowerPoint COM fixture generators (development only).
- `licenses/` — upstream Apache-2.0, NOTICE and third-party notices.
- `THIRD_PARTY.md` — dependency licence summary.

## Run

Requirements to run the built executable: Windows 10/11 with Microsoft Edge
WebView2 Runtime. Node.js is **not** required.

```powershell
cd prototypes\ooxml-controller
npm ci
npm run build
npx tauri build --no-bundle
.\src-tauri\target\release\presentator-ooxml-prototype.exe
```

Development server (Node.js needed only for development):

```powershell
npm run dev
npx tauri dev
```

## One-EXE lifecycle checks

The same executable has four explicit modes:

```powershell
presentator-ooxml-prototype.exe --mode=controller   # Tauri + WebView2 shell
presentator-ooxml-prototype.exe --mode=egui         # minimal egui/eframe window
presentator-ooxml-prototype.exe --mode=egui --auto-close
presentator-ooxml-prototype.exe --mode=agent        # headless no Tauri/WebView2
```

`--mode=controller` and `--mode=egui` are separate launches of the same binary
(the preferred Variant B). This minimal check does not claim that the production
Agent runtime or its ShutdownBarrier has been ported.

## Pinned player

- `pptx-vanilla-viewer` **4.10.1**
- `ooxml-core` **2.14.1**
- `ooxml-ui` **2.13.1**
- OOXML source commit **f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996**
- Tauri **2.13.0**, `tauri-build` **2.8.0**, CLI **2.13.0**
- React **19.3.1**, Vite **8.4.2**, TypeScript **7.0.2**

The upstream player is Apache-2.0. Its LICENSE, NOTICE and third-party notice are in
`licenses/`. The fixture sources are listed in `fixtures/README.md`.

## Important finding

The official vanilla player’s public API enters real browser Fullscreen. Its
`next()`/`prev()` use build-aware presentation stepping only when the internal
`presenting` store flag is set. The prototype sets that flag to keep the show inside
the central container. This is a **prototype-only internal dependency**, not a
supported public API. Production adoption needs an upstream public
“present in container / advance build” API or a documented minimal patch.

The public component handle (`pptx-react-viewer`) exposes `goNext` as slide+1, not
animation-step-aware; the vanilla instance used here is the closest official surface
with build-aware `next()`. The adapter reports this as `partial-internal`.

## Findings that matter

- `next()` is animation-step-aware only while the internal `presenting` flag is on;
  the public `enterPresentation()` enters real browser Fullscreen. No public
  in-container show API exists.
- No public step index/count/events. The prototype reads
  `renderer.presentationPlayback.isComplete()` for diagnostics only.
- `prev()` is slide-level. On the same slide it returns `held`; the second Wheel
  overlay stays visible. A step-level Previous needs a new timeline backtrack.
- Interactive triggers work: `fixtures/trigger-click.pptx` keeps the oval hidden,
  ignores a canvas click and reveals the oval when the button is clicked.
- Embedded audio and video decode and play from `blob:` URLs; external control of
  play/pause/stop is not exposed.
- Any hyperlink URL outside `ppaction:` is blocked by `onHyperlinkClick`
  returning `false`; no new windows or external requests were observed.
- Rapid Next: 3 clicks at 120 ms applied 2 of 3 animation steps; all OperationIds
  were logged, but the engine swallowed one. A key hold revealed all three steps
  and then cycled end-of-show/held without a crash.

## Security and limits

- Tauri capabilities: only `core:default`; no filesystem, shell or arbitrary IPC.
- CSP set in both `tauri.conf.json` and `index.html`; scripts are self-only,
  images/media allow `data:`/`blob:`, styles allow inline CSS needed by the slide
  renderer.
- PPTX is read through `<input type="file">` only; no filesystem plugin.
- Prototype guard: 256 MB maximum, extension check and ZIP magic check. Corrupted
  files show an error and keep the previous deck.
- No Node.js, CDN, Google Fonts or telemetry at runtime.

## Measurements (test machine)

Windows 10 19045, i7-8700K, 15.9 GB RAM, WebView2 158.0.4370.61.

- Release EXE: 17 289 216 bytes; SHA-256
  `D554C902D4ABCCF79B18914E297AE84E901A35086A8E97547A4E9240F5EC8E2E`.
- Frontend dist: 15 125 914 bytes; main JS 8 775.99 kB minified (2 599.30 kB gzip).
- Window ready 408 ms; first contentful paint 728 ms.
- Wheel PPTX open 446 ms to name, 502 ms to first thumbnail.
- 36.8 MB / 12-slide deck open 1 168 ms to name, 1 386 ms to first thumbnail.
- 10 open/close cycles: 190–311 ms per open.
- App WS 24.4 MB; WebView2 descendants sum 452.6 MB after close (shared pages are
  counted per process); idle CPU 0 % over 5 s.
- Wheel animation ≈47.4 fps in headless Edge; not a desktop Tauri benchmark.
- One EXE: `agent` no Tauri/WebView2, egui auto-close 638 ms, controller opens and
  closes cleanly; repeated launches leave no processes.

## Not included

No `node_modules`, Rust `target`, user presentations, secrets, production Controller
changes, Fleet changes, or the old operator PowerPoint modifications.
