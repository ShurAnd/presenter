import type { ActionOutcome } from './OoxmlAdapter';

export type CommandKind = 'open' | 'close' | 'next' | 'previous' | 'complete' | 'goToSlide' | 'thumbnail';

export type CommandStatus =
  | 'queued'
  | 'running'
  | 'completed'
  | 'rejected'
  | 'cancelled'
  | 'queueFull';

export type CommandResult =
  | ActionOutcome
  | { kind: 'opened' | 'closed' | 'queueFull' | 'cancelled' };

export interface CommandRecord {
  operationId: string;
  generation: number;
  kind: CommandKind;
  detail?: string;
  status: CommandStatus;
  acceptedAt: number;
  startedAt?: number;
  finishedAt?: number;
  result?: CommandResult;
  error?: string;
  reason?: string;
}

const QUEUE_CAPACITY = 32;
const HISTORY_LIMIT = 200;

/** Mimics the future Fleet recipient; accepted intent and final result are separate. */
export class FleetSimulator {
  readonly accepted: CommandRecord[] = [];
  readonly settled: CommandRecord[] = [];

  accept(record: CommandRecord): void {
    this.accepted.push(record);
    trim(this.accepted);
  }

  settle(record: CommandRecord): void {
    this.settled.push(record);
    trim(this.settled);
  }
}

function trim<T>(values: T[]): void {
  if (values.length > HISTORY_LIMIT) values.splice(0, values.length - HISTORY_LIMIT);
}

interface QueuedCommand {
  record: CommandRecord;
  operation: () => Promise<CommandResult>;
  resolve: (record: CommandRecord) => void;
}

/**
 * Bounded FIFO dispatcher. It serializes adapter calls, not visual animation
 * completion: a Next that starts a three-second effect completes as soon as the
 * adapter confirms the start, so the next Next can seek it immediately.
 */
export class CommandDispatcher {
  private seq = 0;
  private queue: QueuedCommand[] = [];
  private running: QueuedCommand | null = null;
  private cancelRunning = false;
  private records: CommandRecord[] = [];
  private listeners = new Set<(records: CommandRecord[]) => void>();
  private acceptedTotal = 0;
  private completedTotal = 0;
  private rejectedTotal = 0;

  constructor(readonly fleet: FleetSimulator) {}

  get history(): readonly CommandRecord[] {
    return this.records;
  }

  get depth(): number {
    return this.queue.length + (this.running ? 1 : 0);
  }

  get totals(): { accepted: number; completed: number; rejected: number } {
    return {
      accepted: this.acceptedTotal,
      completed: this.completedTotal,
      rejected: this.rejectedTotal,
    };
  }

  subscribe(listener: (records: CommandRecord[]) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  dispatch(
    kind: CommandKind,
    detail: string | undefined,
    generation: number,
    operation: () => Promise<CommandResult>,
  ): Promise<CommandRecord> {
    const operationId = `g${generation}-op-${++this.seq}`;
    const record: CommandRecord = {
      operationId,
      generation,
      kind,
      detail,
      status: 'queued',
      acceptedAt: performance.now(),
    };
    if (this.queue.length >= QUEUE_CAPACITY) {
      record.status = 'queueFull';
      record.result = { kind: 'queueFull' };
      record.reason = `Очередь заполнена (${QUEUE_CAPACITY})`;
      record.finishedAt = performance.now();
      this.rejectedTotal += 1;
      this.pushHistory(record);
      this.notify();
      return Promise.resolve(record);
    }
    this.acceptedTotal += 1;
    this.pushHistory(record);
    this.fleet.accept(record);
    this.notify();
    return new Promise<CommandRecord>((resolve) => {
      this.queue.push({ record, operation, resolve });
      void this.pump();
    });
  }

  /** Cancel every queued operation; a running callable is marked and ignored. */
  cancelPending(reason: string): number {
    let cancelled = 0;
    const queued = this.queue;
    this.queue = [];
    for (const command of queued) {
      this.cancelRecord(command.record, reason);
      command.resolve(command.record);
      cancelled += 1;
    }
    if (this.running && this.running.record.status === 'running') {
      this.cancelRunning = true;
      // The adapter's generation check also rejects stale results. Do not
      // resolve the running promise here: it must settle when the call returns.
    }
    this.notify();
    return cancelled;
  }

  /** Cancel queued/running commands belonging to one presentation generation. */
  cancelGeneration(generation: number, reason: string): number {
    let cancelled = 0;
    const keep: QueuedCommand[] = [];
    for (const command of this.queue) {
      if (command.record.generation === generation) {
        this.cancelRecord(command.record, reason);
        command.resolve(command.record);
        cancelled += 1;
      } else {
        keep.push(command);
      }
    }
    this.queue = keep;
    if (this.running?.record.generation === generation) {
      this.cancelRunning = true;
    }
    this.notify();
    return cancelled;
  }

  private async pump(): Promise<void> {
    if (this.running || this.queue.length === 0) return;
    const command = this.queue.shift()!;
    this.running = command;
    this.cancelRunning = false;
    command.record.status = 'running';
    command.record.startedAt = performance.now();
    this.notify();
    try {
      const result = await command.operation();
      if (this.cancelRunning) {
        this.cancelRecord(command.record, 'Операция устарела');
      } else {
        command.record.result = result;
        command.record.status = 'completed';
        this.completedTotal += 1;
      }
    } catch (error) {
      if (this.cancelRunning) {
        this.cancelRecord(command.record, 'Операция устарела');
      } else {
        command.record.status = 'rejected';
        command.record.error = error instanceof Error ? error.message : String(error);
        this.rejectedTotal += 1;
      }
    } finally {
      command.record.finishedAt = performance.now();
      this.running = null;
      this.cancelRunning = false;
      this.fleet.settle(command.record);
      command.resolve(command.record);
      this.notify();
      if (this.queue.length > 0) void this.pump();
    }
  }

  private cancelRecord(record: CommandRecord, reason: string): void {
    record.status = 'cancelled';
    record.result = { kind: 'cancelled' };
    record.reason = reason;
    record.finishedAt = performance.now();
    this.rejectedTotal += 1;
    this.fleet.settle(record);
  }

  private pushHistory(record: CommandRecord): void {
    this.records.push(record);
    trim(this.records);
  }

  private notify(): void {
    const snapshot = this.records.slice(-40);
    for (const listener of this.listeners) listener(snapshot);
  }
}
