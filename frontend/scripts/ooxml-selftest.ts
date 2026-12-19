import assert from 'node:assert/strict';
import type { PlaybackDto } from '../src/types';
import type { OoxmlAdapter } from '../src/players/ooxml/adapter';
import type { AdapterState, OoxmlPlayerOperation, OoxmlPlayerSession } from '../src/players/ooxml/types';

const values = new Map<string, string>();
Object.defineProperty(globalThis, 'sessionStorage', {
  value: {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  },
});
const { makeOoxmlResourceRef } = await import('../src/players/ooxml/resources');
const { attachOoxmlPlayer, observationFor } = await import('../src/players/ooxml/lifecycle');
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
console.log('OOXML_SELFTEST OK identities=js_safe resource=stable unknown_step_count=omitted semantic=before_after last_viewed_auto_media_suppressed=scoped attach_retry=bounded');
