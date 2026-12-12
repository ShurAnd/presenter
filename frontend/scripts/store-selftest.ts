import { SnapshotStore } from '../src/store.js';
import type { ApplicationClient } from '../src/api.js';
import type { EventBatch, Snapshot, SubscriptionStart } from '../src/types.js';

declare const process: { exitCode: number };

function makeSnapshot(revision: number): Snapshot {
  return {
    api_version: 1,
    runtime_instance_id: '1',
    revision: String(revision),
    lifecycle: 'running',
    mode: 'controller',
    materials: { revision: '1', items: [] },
    event: {
      revision: '1',
      event_id: '1',
      name: '',
      dirty: false,
      saved_revision: '0',
      state: 'idle',
    },
    selected_targets: [],
    participation: { revision: '1', auto_plan_active: false, disabled_agent_ids: [], agents: [] },
    playback: {
      group_id: '0',
      local_playback_enabled: true,
      material_sha256: '',
      engine: 'none',
      engine_generation: '0',
      authority_epoch: '0',
      phase: 'idle',
      standalone: false,
      pending_open: false,
      closing: false,
      suppressed: false,
      desired: { single: false },
      pending_operations: 0,
    },
    navigation: {
      next: { available: false },
      previous: { available: false },
      go_to: { available: false },
    },
    preview: {
      revision: '1',
      generation: '0',
      mode: 'none',
      material_sha256: '',
      name: '',
      cache_ready: false,
      ready: false,
      thumbnails: [],
    },
    fleet: {
      attached: false,
      generation: '0',
      server_running: false,
      server_address: '',
      server_error: '',
      backpressure: false,
      pending_forward: 0,
      event_overflows: '0',
      agents: [],
    },
    sync: {
      active: false,
      revision: '0',
      lifecycle: 'stopped',
      controller_generation: '0',
      desired_materials: 0,
      active_transfers: 0,
      errors: 0,
      capable_agents: 0,
      online_agents: 0,
      known_agents: 0,
      stop_posted: false,
      stop_confirmed: true,
    },
    audio: {
      insert_state:'stopped', insert_position_seconds:0, insert_duration_seconds:0,
      revision: '0',
      tracks: [],
      state: 'idle',
      position_seconds: 0,
      duration_seconds: 0,
      list: false,
      repeat: false,
      volume: 50,
      can_seek: { available: false },
    },
    scene: {
      revision: '0',
      targets: {},
      local_screen: 'none',
      local_timer: {
        countdown: false,
        total_seconds: 0,
        elapsed_ms: '0',
        remaining_ms: '0',
        running: false,
      },
      pending: 0,
      unconfirmed: 0,
      errors: 0,
      message: '',
    },
    vinteo: {
      insecure:false, connection_timeout:'5', request_timeout:'10', poll_interval:'3',
      revision: '0',
      generation: '0',
      enabled: false,
      base_url: '',
      username: '',
      call_protocol: '',
      favorites: [],
      has_password: false,
      has_stored_password: false,
      has_session_password: false,
      save_password: false,
      password_prompt: false,
      connected: false,
      availability: 'unknown',
      confirmed: false,
      hardware_tested: false,
      auth: 'idle',
      call_state: 'idle',
      call_peer: '',
      call_participant: '',
      participants: 0,
      stale: false,
      pending: 'none',
      unresolved_origins: 0,
      status: '',
      can_call: { available: false },
      can_hang_up: { available: false },
      can_check: { available: false },
      can_acknowledge: false,
    },
    offline: {
      revision: '0',
      generation: '0',
      state: 'idle',
      selected_materials: 0,
      include_original: false,
      include_raster: false,
      warnings: [],
      cancel_requested: false,
      raster_ready: 0,
      raster_total: 0,
      import_supported: false,
    },
    recovery: {
      enabled: false,
      prompt_available: false,
      finish_pending: false,
      write_disabled: false,
      tracking: false,
    },
    operations: [],
    readiness: {
      can_start: { available: false },
      can_close: { available: false },
      can_next: { available: false },
      can_previous: { available: false },
      can_seek: { available: false },
      can_restore: { available: false },
      can_synchronize: { available: false },
      can_call: { available: false },
      can_hang_up: { available: false },
    },
    metrics: {
      iterations: '0',
      commands: '0',
      observations: '0',
      deadline_fires: '0',
      snapshots: '0',
      event_gaps: '0',
    },
  };
}

class FakeClient {
  subscriptions = 0;
  unsubscribed: string[] = [];
  polls = 0;
  snapshotCalls = 0;
  deferStart: { promise: Promise<void>; resolve: () => void } | null = null;
  failResync = 0;
  failPollOnce = false;
  batches: EventBatch[] = [];
  snapshots = new Map<string, { revision: number; delayMs: number }>();

  private start(revision: number): SubscriptionStart {
    const id = `sub-${this.subscriptions}`;
    return {
      subscription_id: id,
      cursor: '0',
      snapshot: makeSnapshot(revision),
    };
  }

  async snapshotAndSubscribe(_limit: number): Promise<SubscriptionStart> {
    this.subscriptions += 1;
    if (this.deferStart) {
      const deferred = this.deferStart;
      this.deferStart = null;
      await deferred.promise;
    }
    if (this.failResync > 0) {
      this.failResync -= 1;
      throw new Error('resync failed');
    }
    return this.start(this.subscriptions);
  }

  async unsubscribe(id: string): Promise<void> {
    this.unsubscribed.push(id);
  }

  async snapshot(): Promise<Snapshot> {
    this.snapshotCalls += 1;
    return makeSnapshot(100 + this.snapshotCalls);
  }

  async pollEvents(_id: string, _limit: number): Promise<EventBatch> {
    this.polls += 1;
    if (this.failPollOnce) {
      this.failPollOnce = false;
      throw { code: 'unknown_subscription', message: 'subscription lost' };
    }
    return (
      this.batches.shift() ?? {
        subscription_id: 'sub-0',
        cursor: '0',
        events: [],
        resync_required: false,
      }
    );
  }
}

function defer(): { promise: Promise<void>; resolve: () => void } {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

function require(condition: unknown, message: string): void {
  if (!condition) {
    throw new Error(message);
  }
}

async function wait(ms: number): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

async function startStopBeforeSubscribe(): Promise<void> {
  const client = new FakeClient();
  const deferred = defer();
  client.deferStart = deferred;
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  const start = store.start();
  store.stop();
  deferred.resolve();
  await start.catch(() => undefined);
  require(client.subscriptions === 1, 'start created no subscription');
  require(client.unsubscribed.length === 1, 'abandoned subscription was not released');
}

async function restartAndLateSnapshot(): Promise<void> {
  const client = new FakeClient();
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  await store.start();
  require(store.current?.revision === '1', 'initial snapshot missing');
  store.stop();
  await store.start();
  require(client.subscriptions === 2, 'restart reused a stopped subscription');
  require(store.current?.revision === '2', 'restart snapshot missing');

  const slow = store.refresh();
  await wait(20);
  const fast = store.refresh();
  await Promise.all([slow, fast]);
  require(store.current !== null, 'refresh lost current snapshot');
  const first = store.current.revision;
  await store.refresh();
  require(
    BigInt(store.current.revision) >= BigInt(first),
    'refresh revision moved backwards',
  );
  store.stop();
}

async function eventGapResync(): Promise<void> {
  const client = new FakeClient();
  client.batches.push({
    subscription_id: 'sub-1',
    cursor: '0',
    events: [
      {
        api_version: 1,
        runtime_instance_id: '1',
        sequence: '1',
        event: { type: 'event_gap' },
      },
    ],
    resync_required: false,
  });
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  await store.start();
  await wait(700);
  require(client.subscriptions >= 2, 'event gap did not resync');
  require(store.running, 'store stopped after resync');
  store.stop();
}

async function resyncFailureRecovery(): Promise<void> {
  const client = new FakeClient();
  client.batches.push({
    subscription_id: 'sub-1',
    cursor: '0',
    events: [
      {
        api_version: 1,
        runtime_instance_id: '1',
        sequence: '1',
        event: { type: 'event_gap' },
      },
    ],
    resync_required: true,
  });
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  let errors = 0;
  store.onError(() => {
    errors += 1;
  });
  await store.start();
  client.failResync = 1;
  await wait(2200);
  require(errors > 0, 'resync failure was not reported');
  require(client.subscriptions >= 3, 'store did not recover after resync failure');
  store.stop();
}

async function unknownSubscriptionResync(): Promise<void> {
  const client = new FakeClient();
  client.failPollOnce = true;
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  await store.start();
  await wait(900);
  require(client.subscriptions >= 2, 'unknown subscription did not trigger resync');
  require(store.running, 'store stopped after unknown subscription');
  store.stop();
}

async function initialStartFailureRecovery(): Promise<void> {
  const client = new FakeClient();
  client.failResync = 1;
  const store = new SnapshotStore(client as unknown as ApplicationClient);
  let errors = 0;
  store.onError(() => {
    errors += 1;
  });
  await store.start().catch(() => undefined);
  await wait(1800);
  require(errors > 0, 'initial start failure was not reported');
  require(store.running, 'store did not recover after initial start failure');
  store.stop();
}

async function main(): Promise<void> {
  await startStopBeforeSubscribe();
  await restartAndLateSnapshot();
  await eventGapResync();
  await resyncFailureRecovery();
  await unknownSubscriptionResync();
  await initialStartFailureRecovery();
  console.log('SNAPSHOT_STORE_SELFTEST OK');
}

void main().catch((error) => {
  console.error(`SNAPSHOT_STORE_SELFTEST FAIL: ${String(error)}`);
  process.exit(1);
});
