import type { ApplicationClient } from './api';
import type { EventBatch, Snapshot, SubscriptionStart } from './types';

export type SnapshotListener = (snapshot: Snapshot) => void;
export type ErrorListener = (error: unknown) => void;

const POLL_MS = 200;
const BACKOFF_MIN_MS = 500;
const BACKOFF_MAX_MS = 5000;

function revision(value: string): bigint {
  try {
    return BigInt(value);
  } catch {
    return 0n;
  }
}

function isUnknownSubscription(error: unknown): boolean {
  const value =
    typeof error === 'string'
      ? error
      : error && typeof error === 'object'
        ? JSON.stringify(error)
        : String(error);
  return value.toLowerCase().includes('unknown_subscription');
}

/**
 * Bounded snapshot store for the operator GUI.
 *
 * - initial snapshot and subscription are atomically aligned by the backend;
 * - StateChanged triggers a pull, not a full snapshot per event;
 * - EventGap/resync_required performs a full snapshot resync;
 * - stale asynchronous responses cannot overwrite a newer subscription;
 * - stop()/start() are idempotent and safe before subscribe resolves;
 * - polling uses bounded exponential backoff after errors.
 */
export class SnapshotStore {
  private subscription: SubscriptionStart | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private stopped = true;
  private epoch = 0;
  private resyncSequence = 0;
  private startPromise: Promise<Snapshot> | null = null;
  private backoff = BACKOFF_MIN_MS;
  private needsResync = false;
  private readonly snapshotListeners = new Set<SnapshotListener>();
  private readonly errorListeners = new Set<ErrorListener>();

  constructor(private readonly client: ApplicationClient) {}

  get current(): Snapshot | null {
    return this.subscription?.snapshot ?? null;
  }

  get running(): boolean {
    return !this.stopped && this.subscription !== null;
  }

  onSnapshot(listener: SnapshotListener): () => void {
    this.snapshotListeners.add(listener);
    if (this.current) {
      listener(this.current);
    }
    return () => this.snapshotListeners.delete(listener);
  }

  onError(listener: ErrorListener): () => void {
    this.errorListeners.add(listener);
    return () => this.errorListeners.delete(listener);
  }

  async start(): Promise<Snapshot> {
    if (!this.stopped && this.current) {
      return this.current;
    }
    if (this.startPromise) {
      return this.startPromise;
    }
    this.stopped = false;
    const epoch = ++this.epoch;
    const promise = this.resync(epoch)
      .then(() => {
        if (this.stopped || epoch !== this.epoch || !this.current) {
          throw new Error('snapshot store stopped');
        }
        this.backoff = BACKOFF_MIN_MS;
        this.schedule(0, epoch);
        return this.current;
      })
      .catch((error) => {
        if (!this.stopped && epoch === this.epoch) {
          this.emitError(error);
          const delay = this.backoff;
          this.backoff = Math.min(this.backoff * 2, BACKOFF_MAX_MS);
          this.schedule(delay, epoch);
        }
        throw error;
      })
      .finally(() => {
        if (this.startPromise === promise) {
          this.startPromise = null;
        }
      });
    this.startPromise = promise;
    return promise;
  }

  stop(): void {
    this.stopped = true;
    this.epoch += 1;
    this.resyncSequence += 1;
    this.startPromise = null;
    this.backoff = BACKOFF_MIN_MS;
    this.needsResync = false;
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    const previous = this.subscription;
    this.subscription = null;
    if (previous) {
      void this.client.unsubscribe(previous.subscription_id);
    }
  }

  /** Force a fresh snapshot without replacing the event subscription. */
  async refresh(): Promise<void> {
    if (this.stopped) {
      return;
    }
    const epoch = this.epoch;
    await this.pullSnapshot(epoch);
  }

  private async resync(epoch: number): Promise<void> {
    const sequence = ++this.resyncSequence;
    const next = await this.client.snapshotAndSubscribe(256);
    if (
      this.stopped ||
      epoch !== this.epoch ||
      sequence !== this.resyncSequence
    ) {
      void this.client.unsubscribe(next.subscription_id);
      return;
    }
    const previous = this.subscription;
    this.subscription = next;
    if (previous && previous.subscription_id !== next.subscription_id) {
      void this.client.unsubscribe(previous.subscription_id);
    }
    this.needsResync = false;
    this.emit(next.snapshot);
  }

  private async pullSnapshot(epoch: number): Promise<void> {
    if (this.stopped || epoch !== this.epoch || !this.subscription) {
      return;
    }
    const sequence = this.resyncSequence;
    const next = await this.client.snapshot();
    if (
      this.stopped ||
      epoch !== this.epoch ||
      sequence !== this.resyncSequence ||
      !this.subscription
    ) {
      return;
    }
    if (revision(next.revision) < revision(this.subscription.snapshot.revision)) {
      return;
    }
    this.subscription = { ...this.subscription, snapshot: next };
    this.emit(next);
  }

  private schedule(delay: number, epoch: number): void {
    if (this.stopped || epoch !== this.epoch) {
      return;
    }
    if (this.timer !== null) {
      clearTimeout(this.timer);
    }
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.tick(epoch);
    }, delay);
  }

  private async tick(epoch: number): Promise<void> {
    if (this.stopped || epoch !== this.epoch) {
      return;
    }
    if (!this.subscription) {
      try {
        await this.resync(epoch);
        if (this.stopped || epoch !== this.epoch) {
          return;
        }
        this.backoff = BACKOFF_MIN_MS;
        this.schedule(0, epoch);
      } catch (error) {
        if (this.stopped || epoch !== this.epoch) {
          return;
        }
        this.emitError(error);
        const delay = this.backoff;
        this.backoff = Math.min(this.backoff * 2, BACKOFF_MAX_MS);
        this.schedule(delay, epoch);
      }
      return;
    }
    try {
      if (this.needsResync) {
        await this.resync(epoch);
        if (this.stopped || epoch !== this.epoch) {
          return;
        }
        this.backoff = BACKOFF_MIN_MS;
        this.schedule(0, epoch);
        return;
      }
      const batch: EventBatch = await this.client.pollEvents(
        this.subscription.subscription_id,
        64,
      );
      if (this.stopped || epoch !== this.epoch || !this.subscription) {
        return;
      }
      let needsSnapshot = false;
      for (const envelope of batch.events) {
        if (envelope.event.type === 'event_gap' || batch.resync_required) {
          this.needsResync = true;
          await this.resync(epoch);
          if (this.stopped || epoch !== this.epoch) {
            return;
          }
          this.backoff = BACKOFF_MIN_MS;
          this.schedule(0, epoch);
          return;
        }
        if (
          envelope.event.type === 'state_changed' ||
          envelope.event.type === 'runtime_stopped'
        ) {
          needsSnapshot = true;
        }
      }
      if (needsSnapshot) {
        await this.pullSnapshot(epoch);
      }
      this.backoff = BACKOFF_MIN_MS;
      this.schedule(POLL_MS, epoch);
    } catch (error) {
      if (this.stopped || epoch !== this.epoch) {
        return;
      }
      if (isUnknownSubscription(error)) {
        this.needsResync = true;
      }
      this.emitError(error);
      const delay = this.backoff;
      this.backoff = Math.min(this.backoff * 2, BACKOFF_MAX_MS);
      this.schedule(delay, epoch);
    }
  }

  private emit(snapshot: Snapshot): void {
    for (const listener of this.snapshotListeners) {
      listener(snapshot);
    }
  }

  private emitError(error: unknown): void {
    for (const listener of this.errorListeners) {
      listener(error);
    }
  }
}
