import assert from 'node:assert/strict';
import type { PlaybackDto } from '../src/types';
import type { OoxmlAdapter } from '../src/players/ooxml/adapter';
import type { PptxViewerInstance } from 'pptx-vanilla-viewer';
import type { AdapterState, OoxmlPlayerOperation, OoxmlPlayerSession } from '../src/players/ooxml/types';

const values = new Map<string, string>();
Object.defineProperty(globalThis, 'sessionStorage', {
  value: {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  },
});
const { makeOoxmlResourceRef } = await import('../src/players/ooxml/resources');
const { attachOoxmlPlayer, detachOoxmlAfterCleanup, observationFor } = await import('../src/players/ooxml/lifecycle');
const { performOoxmlOperation } = await import('../src/players/ooxml/navigation');

const playback = {
  material_id: '18446744073709551615',
  material_sha256: 'a'.repeat(64),
  engine_generation: '9007199254740993',
  group_id: '9007199254740995',
} as PlaybackDto;
const resource = makeOoxmlResourceRef('117777000000000001', playback);
assert.equal(
  resource.resource_id,
  `ooxml1:117777000000000001:18446744073709551615:${'a'.repeat(64)}:9007199254740993:9007199254740995`,
);
assert.equal(resource.material_id, '18446744073709551615');
assert.equal(resource.engine_generation, '9007199254740993');

const session: OoxmlPlayerSession = {
  player_instance: 'ooxml-test-1',
  authority_epoch: '7',
  show_id: '11',
  operations: [],
  capabilities: {
    render: 'supported',
    basic_navigation: 'supported',
    animation_playback: 'supported',
    animation_step_completion: 'supported',
    previous_step: 'partial',
    go_to_slide: 'supported',
    embedded_media: 'not_verified',
    internal_hyperlinks: 'unsupported',
    triggers: 'not_verified',
  },
};
const state: AdapterState = {
  generation: 1,
  loaded: true,
  loading: false,
  slideIndex: 1,
  slideCount: 2,
  stepIndex: 3,
  stepCount: null,
  phase: 'running',
  animationRunning: true,
  isComplete: false,
  isAtEnd: false,
  presenting: true,
  lastAction: 'animationStarted',
};
const observation = observationFor(
  '117777000000000001',
  session,
  {
    materialId: playback.material_id!,
    materialSha256: playback.material_sha256,
    generation: playback.engine_generation,
    groupId: playback.group_id,
  },
  state,
  'playing',
);
assert.equal(observation.observed_slide, 2);
assert.equal(observation.observed_step, 3);
assert.equal('step_count' in observation, false);
assert.equal(observation.engine_generation, '9007199254740993');
assert.equal(observation.material_id, '18446744073709551615');
const semantic = observationFor(
  '117777000000000001',
  session,
  {
    materialId: playback.material_id!,
    materialSha256: playback.material_sha256,
    generation: playback.engine_generation,
    groupId: playback.group_id,
  },
  state,
  'ready',
  {
    effectId: '9007199254740997',
    outcome: 'completed',
    navigation: {
      outcome: 'animation_completed',
      before: { slide: 2, step: 3, animation_running: true },
      after: { slide: 2, step: 3, animation_running: false },
      execution_ms: 4,
    },
  },
);
assert.equal(semantic.effect_id, '9007199254740997');
assert.equal(semantic.navigation?.outcome, 'animation_completed');
assert.equal(semantic.navigation?.before.animation_running, true);
assert.equal(semantic.navigation?.after.animation_running, false);
assert.equal(semantic.navigation?.execution_ms, 4);
const suppressions: boolean[] = [];
const navigationAdapter = {
  getState: () => ({ ...state, slideIndex: 7 }),
  goToSlide: async (index: number, suppressAutoMedia = false) => {
    suppressions.push(suppressAutoMedia);
    return {
      kind: 'slideChanged' as const,
      generation: 1,
      beforeSlide: 14,
      afterSlide: index,
      beforeStep: 0,
      afterStep: 0,
      beforeAnimationRunning: false,
      afterAnimationRunning: false,
    };
  },
} as unknown as OoxmlAdapter;
const lastViewedOperation: OoxmlPlayerOperation = {
  effect_id: '9007199254740999',
  action: 'go_to_slide',
  engine_generation: playback.engine_generation,
  group_id: playback.group_id,
  material_sha256: playback.material_sha256,
  target_slide: 8,
  suppress_auto_media: true,
};
const lastViewed = await performOoxmlOperation(navigationAdapter, lastViewedOperation);
assert.equal(lastViewed.outcome, 'completed');
assert.equal(lastViewed.navigation?.after.slide, 8);
await performOoxmlOperation(navigationAdapter, {
  ...lastViewedOperation,
  suppress_auto_media: undefined,
});
assert.deepEqual(suppressions, [true, false]);
let attachAttempts = 0;
const attachedSession = await attachOoxmlPlayer({
  ooxmlAttach: async () => {
    attachAttempts += 1;
    if (attachAttempts === 1) throw { code: 'stale_identity' };
    return session;
  },
}, {
  generation: playback.engine_generation,
  groupId: playback.group_id,
  materialId: playback.material_id!,
  materialSha256: playback.material_sha256,
}, () => true);
assert.equal(attachedSession, session);
assert.equal(attachAttempts, 2);
let busyAttempts = 0;
await attachOoxmlPlayer({
  ooxmlAttach: async () => {
    busyAttempts += 1;
    if (busyAttempts === 1) throw { code: 'busy' };
    return session;
  },
}, {
  generation: playback.engine_generation,
  groupId: playback.group_id,
  materialId: playback.material_id!,
  materialSha256: playback.material_sha256,
}, () => true);
assert.equal(busyAttempts, 2);
await assert.rejects(attachOoxmlPlayer({
  ooxmlAttach: async () => session,
}, {
  generation: playback.engine_generation,
  groupId: playback.group_id,
  materialId: playback.material_id!,
  materialSha256: playback.material_sha256,
}, () => false), { name: 'AbortError' });
let expiredAttempts = 0;
await assert.rejects(attachOoxmlPlayer({
  ooxmlAttach: async () => {
    expiredAttempts += 1;
    throw { code: 'stale_identity' };
  },
}, {
  generation: playback.engine_generation,
  groupId: playback.group_id,
  materialId: playback.material_id!,
  materialSha256: playback.material_sha256,
}, () => true, 0), { code: 'stale_identity' });
assert.equal(expiredAttempts, 1);

const successfulCleanup: string[] = [];
await detachOoxmlAfterCleanup({
  close: async () => { successfulCleanup.push('close'); },
}, {
  ooxmlDetach: async (playerInstance, cleanup) => {
    successfulCleanup.push(`detach:${playerInstance}:${cleanup?.result}`);
  },
}, 'player-success');
assert.deepEqual(successfulCleanup, ['close', 'detach:player-success:released']);

const failedCleanup: Array<{ player: string; cleanup: unknown }> = [];
await detachOoxmlAfterCleanup({
  close: async () => { throw new Error('viewer.destroy failed'); },
}, {
  ooxmlDetach: async (playerInstance, cleanup) => {
    failedCleanup.push({ player: playerInstance, cleanup });
  },
}, 'player-failed');
assert.equal(failedCleanup.length, 1);
assert.deepEqual(failedCleanup[0], {
  player: 'player-failed',
  cleanup: { result: 'failed', error: 'viewer.destroy failed' },
});

const { OoxmlAdapter } = await import('../src/players/ooxml/adapter');
const adapter = new OoxmlAdapter();
const adapterInternals = adapter as unknown as {
  viewer: { destroy: () => void } | null;
  host: {
    querySelectorAll: () => unknown[];
    replaceChildren: () => void;
  } | null;
};
adapterInternals.host = {
  querySelectorAll: () => [],
  replaceChildren: () => {},
};
adapterInternals.viewer = {
  destroy: () => { throw new Error('viewer.destroy direct failure'); },
};
await assert.rejects(adapter.close(), /viewer\.destroy direct failure/);
await assert.rejects(adapter.close(), /viewer\.destroy direct failure/);

const noopHandler: unknown = new Proxy(() => undefined, { get: () => noopHandler });
const makeElement = (owner?: unknown): HTMLElement => {
  const target: Record<PropertyKey, unknown> = {
    children: [],
    dataset: {},
    style: { setProperty: () => undefined },
    classList: { add: () => undefined, remove: () => undefined, toggle: () => undefined, contains: () => false },
    parentElement: null,
    parentNode: null,
    isConnected: false,
  };
  return new Proxy(target, {
    get: (object, key) => {
      if (key in object) return object[key];
      if (key === 'ownerDocument') return owner ?? null;
      if (key === 'appendChild' || key === 'insertBefore') return (child: unknown) => {
        (object.children as unknown[]).push(child);
        return child;
      };
      if (key === 'append') return (...children: unknown[]) => {
        (object.children as unknown[]).push(...children);
      };
      if (key === 'replaceChildren') return (...children: unknown[]) => {
        object.children = children;
      };
      if (key === 'querySelector') return () => makeElement(owner);
      if (key === 'querySelectorAll') return () => [];
      if (key === 'closest') return () => null;
      if (key === 'getBoundingClientRect') return () => ({ x: 0, y: 0, top: 0, left: 0, width: 0, height: 0, right: 0, bottom: 0 });
      if (key === 'getAttribute') return () => null;
      if (key === 'hasAttribute') return () => false;
      return () => undefined;
    },
  }) as unknown as HTMLElement;
};
Object.defineProperties(globalThis, {
  window: { configurable: true, value: { setTimeout, clearTimeout } },
  requestAnimationFrame: { configurable: true, value: (callback: FrameRequestCallback) => setTimeout(() => callback(performance.now()), 0) },
  MutationObserver: { configurable: true, value: class { observe() {} disconnect() {} } },
  ResizeObserver: { configurable: true, value: class { observe() {} disconnect() {} } },
});
const documentMouseMove = new Set<EventListener>();
const documentDouble: Record<PropertyKey, unknown> = {
  createElement: () => makeElement(documentDouble),
  createElementNS: () => makeElement(documentDouble),
  createTextNode: () => makeElement(documentDouble),
  createComment: () => makeElement(documentDouble),
  createDocumentFragment: () => makeElement(documentDouble),
  addEventListener: (type: string, listener: EventListener) => {
    if (type === 'mousemove') documentMouseMove.add(listener);
  },
  removeEventListener: (type: string, listener: EventListener) => {
    if (type === 'mousemove') documentMouseMove.delete(listener);
  },
  fullscreenElement: null,
};
documentDouble.head = makeElement(documentDouble);
documentDouble.body = makeElement(documentDouble);
documentDouble.documentElement = makeElement(documentDouble);

const activeWindowTimers = new Set<unknown>();
const originalWindowSetTimeout = window.setTimeout;
const originalWindowClearTimeout = window.clearTimeout;
window.setTimeout = ((handler: TimerHandler, timeout = 0, ...args: unknown[]) => {
  let timer: unknown;
  timer = originalWindowSetTimeout(() => {
    activeWindowTimers.delete(timer);
    if (typeof handler === 'function') handler(...args);
  }, timeout, ...args);
  activeWindowTimers.add(timer);
  return timer;
}) as typeof window.setTimeout;
window.clearTimeout = ((timer: number) => {
  activeWindowTimers.delete(timer);
  originalWindowClearTimeout(timer);
}) as typeof window.clearTimeout;

const pptxBytes = new Uint8Array([0x50, 0x4b, 0x03, 0x04]);
const constructorFailures: string[] = [];
const unhandledRejections: unknown[] = [];
const onUnhandledRejection = (reason: unknown) => { unhandledRejections.push(reason); };
process.on('unhandledRejection', onUnhandledRejection);
const constructorCase = async (id: string, run: () => Promise<void>) => {
  try {
    await run();
    console.log(`${id} PASS`);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    constructorFailures.push(`${id}: ${message}`);
    console.error(`${id} FAIL: ${message}`);
  }
};
let constructorEngine: OoxmlAdapter | null = null;
const constructorInternals = () => constructorEngine as unknown as {
  pendingLoad: unknown;
  stateTimer: number | null;
};
const makeOpenHost = (): HTMLElement => {
  const host = makeElement();
  const stage = makeElement() as unknown as {
    children: unknown[];
    getBoundingClientRect: () => Record<string, number>;
  };
  stage.children = [makeElement()];
  stage.getBoundingClientRect = () => ({ x: 0, y: 0, top: 0, left: 0, width: 1280, height: 720, right: 1280, bottom: 720 });
  (host as unknown as { querySelector: (selector: string) => unknown }).querySelector = (selector) => selector === '.pptxv-stage' ? stage : null;
  return host;
};
const makeSuccessfulEngine = () => {
  let destroyed = 0;
  const runtime = {
    slideIndex: 0,
    slideCount: 1,
    stepIndex: 0,
    stepCount: null,
    phase: 'ready',
    animationRunning: false,
    isComplete: false,
    isSeededCompleted: false,
    presenting: true,
    endOfShow: false,
  };
  const engine = new OoxmlAdapter((_host, options) => {
    const viewer = {
      destroy: () => { destroyed += 1; },
      getSlideCount: () => 1,
      getCurrentSlide: () => 0,
      getPresentationState: () => runtime,
      enterInContainerPresentation: () => undefined,
    } as unknown as PptxViewerInstance;
    queueMicrotask(() => options?.onLoad?.());
    return viewer;
  });
  engine.bind(makeOpenHost());
  return { engine, destroyed: () => destroyed };
};

await constructorCase('C01', async () => {
  constructorEngine = new OoxmlAdapter(() => { throw new Error('constructor boom'); });
  constructorEngine.bind(makeElement());
  await assert.rejects(
    constructorEngine.open(pptxBytes),
    /constructor boom; PSE cleanup: OOXML viewer constructor did not return an instance; release unconfirmed/,
  );
});
await constructorCase('C02', async () => {
  assert.ok(constructorEngine);
  const results: unknown[] = [];
  await detachOoxmlAfterCleanup(constructorEngine, {
    ooxmlDetach: async (_playerInstance, cleanup) => { results.push(cleanup); },
  }, 'constructor-failure');
  assert.equal(results.length, 1);
  assert.equal((results[0] as { result: string }).result, 'failed');
  assert.match((results[0] as { error: string }).error, /release unconfirmed/);
});
await constructorCase('C03', async () => {
  assert.ok(constructorEngine);
  await assert.rejects(constructorEngine.close(), /release unconfirmed/);
});
await constructorCase('C05', async () => {
  assert.ok(constructorEngine);
  assert.equal(constructorInternals().pendingLoad, null);
  assert.equal(constructorInternals().stateTimer, null);
  assert.equal(activeWindowTimers.size, 0, 'constructor failure оставил load timer');
});
await constructorCase('C06', async () => {
  const { engine, destroyed } = makeSuccessfulEngine();
  await engine.open(pptxBytes);
  const results: unknown[] = [];
  await detachOoxmlAfterCleanup(engine, {
    ooxmlDetach: async (_playerInstance, cleanup) => { results.push(cleanup); },
  }, 'successful-open');
  assert.deepEqual(results, [{ result: 'released' }]);
  assert.equal(destroyed(), 1);
});
await constructorCase('C07', async () => {
  assert.ok(constructorEngine);
  await assert.rejects(constructorEngine.close(), /release unconfirmed/);
  const { engine } = makeSuccessfulEngine();
  await engine.open(pptxBytes);
  await engine.close();
  assert.equal(engine.getState().phase, 'closed');
});
await constructorCase('C04', async () => {
  await new Promise((resolve) => setTimeout(resolve, 25));
  assert.deepEqual(unhandledRejections, [], 'constructor failure создал unhandled rejection');
});
process.off('unhandledRejection', onUnhandledRejection);
assert.deepEqual(constructorFailures, []);

const { buildViewerChrome } = await import('../vendor/ooxml/pptx-vanilla-viewer/src/viewer/ui/chrome');
const chromeOptions = new Proxy({
  showToolbar: false,
  showThumbnails: false,
  showInspector: false,
  showFormatToolbar: false,
  showCompatibilityToasts: false,
  showNotes: false,
  editable: false,
  regions: undefined,
  hiddenActions: undefined,
  ribbonHandlers: noopHandler,
  presentationToolbarHandlers: {},
}, {
  get: (target, key) => key in target ? target[key as keyof typeof target] : noopHandler,
});
const chrome = buildViewerChrome(
  documentDouble as unknown as Document,
  ((key: string) => key) as Parameters<typeof buildViewerChrome>[1],
  chromeOptions as Parameters<typeof buildViewerChrome>[2],
);
chrome.setPresenting(true);
assert.equal(documentMouseMove.size, 1);
chrome.dispose();
assert.equal(documentMouseMove.size, 0, 'ViewerChrome.dispose оставил document.mousemove');
console.log('OOXML_SELFTEST OK identities=js_safe resource=stable unknown_step_count=omitted semantic=before_after last_viewed_auto_media_suppressed=scoped attach_retry=bounded cleanup_release=evidence destroy_exception=unconfirmed chrome_toolbar_release=confirmed');
