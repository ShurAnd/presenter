import assert from 'node:assert/strict';
import type { PlaybackDto } from '../src/types';
import type { AdapterState, OoxmlPlayerSession } from '../src/players/ooxml/types';

const values = new Map<string, string>();
Object.defineProperty(globalThis, 'sessionStorage', {
  value: {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  },
});
const { makeOoxmlResourceRef } = await import('../src/players/ooxml/resources');
const { observationFor } = await import('../src/players/ooxml/lifecycle');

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
console.log('OOXML_SELFTEST OK identities=js_safe resource=stable unknown_step_count=omitted semantic=before_after');
