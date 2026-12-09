# Vendored `pptx-vanilla-viewer`

This directory is a **source-built local copy** of the vanilla OOXML viewer used
by the Presentator package №2.1 prototype.

- Upstream: ChristopherVR/ooxml.
- Commit: `f9cd986f0c9b7e9c76f77aa9f4f57fd50ecb2996`.
- Package version: `4.10.1` (local build marked `4.10.1-presentator.1`).
- License: Apache-2.0; see `LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES`.

## Why vendored

`pptx-vanilla-viewer` needs local source changes for:

- a truthful step/runtime state (`stepIndex`, `stepCount`, `phase`,
  `animationRunning`);
- step-level Previous with a real visual restore;
- a local in-container presentation entry and `getPresentationState()`.

The npm package is still installed in the prototype for its **published
TypeScript types**; Vite aliases the runtime to `dist/index.js` here. The npm
package is not patched and `node_modules` is never edited by hand.

## Source layout

The source was copied from:

- `viewers/pptx/packages/vanilla/src/**`
- `viewers/pptx/LICENSE`, `NOTICE`, `THIRD-PARTY-LICENSES`
- `viewers/pptx/packages/locales` was built separately into
  `../pptx-viewer-locales/dist/index.js` (upstream commit, unmodified).

Test files (`*.test.ts`, `*.spec.ts`) were removed from this vendored source;
they are not used by the runtime. No other upstream package or office engine
(Word/Excel/Visio) is vendored.

## Local changes

Patches against the upstream commit are in `patches/`:

1. `0001-presentation-playback.patch` — adds `getState()`, `retreat()`,
   `completeCurrentStep()`, real CSS-running detection, the tracked controller
   wrapper, and a single controller proxy that records **every** started group
   (manual, auto-entry and auto-chain). The proxy uses the existing
   `markAnimationGroupActive()` so automatic effects are visible to Next/state.
2. `0002-viewer-controls.patch` — Previous asks the playback for a step-level
   backtrack before slide navigation.
3. `0003-PptxViewer.patch` — local public API:
   `enterInContainerPresentation()`, `getPresentationState()`,
   `completeCurrentStep()`, `getDeckThumbnailModel()`.
4. `0004-tracked-animation-controller.patch` — new wrapper that tracks played
   groups and rebuilds earlier visual states without replaying media/triggers.
5. `0005-upstream-advance-main-sequence.patch` — the clean upstream fix for the
   last-active-animation bug. The runtime prototype currently applies the
   equivalent behavior through `../../src/vendor/ooxml-ui-pptx.ts`; the patch is
   provided for upstream adoption and for a future source build of `ooxml-ui`.

The prototype's `src/vendor/ooxml-ui-pptx.ts` is a small source-level shim over
the installed `ooxml-ui/pptx`: when a seek is pending it calls the upstream
`advanceMainSequence` through a proxy whose `hasMoreSteps()` is true for that one
call. The upstream seek branch — including opacity/timer/media cleanup — remains
authoritative. It is not a minified-JS edit.

## Rebuild

```powershell
cd prototypes\ooxml-controller\vendor\pptx-vanilla-viewer
npm ci
npm run build
```

`dist/` is committed so a clean `npm ci` in the prototype reproduces the
runtime without network access. Rebuild after applying source changes and
commit the new `dist/`.

The prototype's Vite config maps `pptx-vanilla-viewer` to
`vendor/pptx-vanilla-viewer/dist/index.js`.

## Updating upstream

1. Check out the new upstream commit.
2. Re-copy `viewers/pptx/packages/vanilla/src` and the license files.
3. Re-apply or rebase `patches/0001`–`0004` (and 0005 to `ooxml-ui` if building
   that package).
4. Rebuild locales if their source changed.
5. `npm ci && npm run build`.
6. Re-run the package 2.1 control matrix before using it in production.
