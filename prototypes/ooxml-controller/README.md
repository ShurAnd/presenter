# Presentator Architecture v2 — OOXML/Tauri prototype (package 2.1)

Isolated spike; not a Presentator Controller and not connected to production
modules, Fleet, COM, the current operator PowerPoint or the Agent runtime.

**Package 2.1 result:** a reproducible local build of the vanilla OOXML viewer
now exposes a truthful step/runtime state, fixes the last-animation Next
behavior, supports a basic step-level Previous, and uses a bounded
generation-aware command queue. Internal slide hyperlinks remain an upstream
parser limitation. Full report:
`docs/architecture-v2/14_OOXML_PLAYER_CONTROL.md`.

## What is here

- `src/engine/OoxmlAdapter.ts` — the only layer that touches the player runtime;
  stable open/close/next/previous/complete/goTo/state/capabilities/events API.
- `src/engine/CommandDispatcher.ts` — bounded FIFO (32), OperationId,
  presentation generation, cancellation, 200-entry history and a Fleet
  simulator that separates **accepted** from **settled**.
- `src/App.tsx` — React shell: local PPTX picker, stage, lazy thumbnail strip,
  Previous/Next/GoTo, step/phase/queue diagnostics.
- `src/vendor/ooxml-ui-pptx.ts` — source-level override of the shared
  `advanceMainSequence` seek/early-return bug.
- `src/types/` — local API augmentations for the vendored viewer.
- `vendor/pptx-vanilla-viewer/` — vendored upstream TypeScript source, local
  patches, committed build and build instructions.
- `vendor/pptx-viewer-locales/` — upstream locale bundle needed for the build.
- `fixtures/` — evidence corpus, including long-animation, 35/105-slide,
  Wheel, trigger, media, internal-link и Shared Chairman three-Appear decks.
- `scripts/` — reproducible PowerPoint COM fixture generators (development only).
- `licenses/`, `THIRD_PARTY.md` — upstream and dependency licences.

## Build

```powershell
cd prototypes\ooxml-controller
npm ci
# only when the vendored viewer source changed:
npm --prefix vendor\pptx-vanilla-viewer ci
npm --prefix vendor\pptx-vanilla-viewer run build
npm run typecheck
npm run build
npx tauri build --no-bundle
```

The npm `pptx-vanilla-viewer@4.10.1` stays installed for its published types;
Vite aliases the **runtime** to `vendor/pptx-vanilla-viewer/dist/index.js`.
`node_modules` is never patched by hand.

## Run

Requirements: Windows 10/11 with Microsoft Edge WebView2 Runtime. Node.js is
**not** required at runtime.

```powershell
.\src-tauri\target\release\presentator-ooxml-prototype.exe --mode=controller
```

One EXE, four modes (Variant B — separate launches, not two GUI event loops in
one process):

```powershell
presentator-ooxml-prototype.exe --mode=controller
presentator-ooxml-prototype.exe --mode=egui
presentator-ooxml-prototype.exe --mode=egui --auto-close
presentator-ooxml-prototype.exe --mode=agent   # headless, no Tauri/WebView2
```

## Pinned player

- `pptx-vanilla-viewer` 4.10.1 source, local build `4.10.1-presentator.1`.
- `ooxml-core` 2.14.1, `ooxml-ui` 2.13.1.
- OOXML commit `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- Tauri 2.13.0, `tauri-build` 2.8.0, CLI 2.13.0.
- React 19.3.1, Vite 8.4.2, TypeScript 7.0.2.

The upstream player is Apache-2.0. Its LICENSE/NOTICE/third-party notice and
the local patches are in `vendor/pptx-vanilla-viewer/`.

## Confirmed fixes

- **Last animation + Next:** the next click now finishes the active group and
  stays on the slide; the following Next changes slide. The upstream function
  returned false before its seek branch because `hasMoreSteps()` means "groups
  after the active one". The local shim runs the upstream seek branch whenever
  a seek is pending; no sleeps/debounce and no temporary Next lock.
- **Automatically started groups:** a single proxy around the animation
  controller records every `advance()` result into the existing
  `markAnimationGroupActive()` — slide-entry auto-play, with/after previous,
  and the shared auto-advance chain. Next during an auto text fade completes it
  and stays; the next Next changes slide. No second animation control loop.
- **Rapid commands:** bounded queue, generation, explicit results. Three Next
  clicks at 120 ms produce `animationStarted`, `animationCompleted`,
  `animationStarted`; queue overflow returns `queueFull` with a reason.
- **Previous:** basic step-level backtrack restores the visual state before the
  last group. Appear/Disappear/Fade/Fly/Wipe/Zoom/Spin/Wheel/Motion Path were
  checked by visibility and step state. Media/triggers are not re-run by the
  restore; complex accumulated effects remain a documented limitation.
- **State:** `stepIndex`, exact `stepCount`, `phase`, `animationRunning`,
  `isComplete`; no invented values. State refreshes only when the phase/signature
  changes, so the GUI does not invalidate the animation every 120 ms.
- **Open/Close:** load rejection on error, 60 s bound, per-generation callbacks,
  idempotent close, stale generation ignored, viewer/thumbnail resources cleared.
- **Thumbnails:** all slides are present; DOM/rendering is lazy and paused while
  an animation runs. 35- and 105-slide decks show 9 ready thumbnails initially,
  18 after scrolling, and navigate to the last slide.
- **Input:** Next/Previous buttons and Arrow/Page keys share one availability
  policy; background/non-interactive stage clicks go through the dispatcher;
  trigger/hyperlink/media shapes stay with the engine. Internal hyperlink
  navigation itself is still inert because the parsed slide model does not
  expose the `hlinksldjump` target (upstream parser limitation).

## Measurements (test machine)

Windows 10 19045, i7-8700K, 15.9 GB RAM, WebView2 158.0.4370.61.

- Release EXE: 18 875 392 bytes; SHA-256
  `0C09125F3B3E6F6921FDB217159C20F533ADCF5E240C53B77515E90CB490907D`.
- Frontend main JS 12.56 MB minified; EXE grew because the vendored viewer is
  bundled locally.
- Window ready 146 ms, CDP ready 752 ms (warm start).
- Tauri WebView2 Wheel animation: 151 frames / 2.5 s (~60.4 fps), p50 16.7 ms,
  p95 16.9 ms, p99 16.9 ms, max 17 ms, 0 frames >33 ms, 5 DOM mutations.
- 105-slide deck: 105 thumbnail buttons, 9 rendered initially, 18 after scroll,
  navigation to slide 105 works.
- 10 open/close cycles: no errors, no leftover thumbnails; JS heap 46→78 MB.

## Security

- Tauri capabilities: only `core:default`; no filesystem, shell or arbitrary IPC.
- CSP in both `tauri.conf.json` and `index.html`.
- PPTX is read through `<input type="file">`; external URLs outside `ppaction:`
  are blocked; no external requests/CDN/telemetry at runtime.
- 256 MB guard, extension and ZIP magic checks; corrupted ZIP shows an error and
  keeps the previous deck.

## Not included

No `node_modules`, Rust `target`, user presentations, secrets or production
Controller/Fleet changes in the source archive.
