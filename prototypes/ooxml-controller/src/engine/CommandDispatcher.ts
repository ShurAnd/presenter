import type { ActionOutcome } from './OoxmlAdapter';

export type CommandKind =
  | 'open'
  | 'close'
  | 'next'
  | 'previous'
  | 'goToSlide'
  | 'thumbnail';

export interface CommandRecord {
  operationId: string;
  kind: CommandKind;
  detail?: string;
  acceptedAt: number;
  finishedAt?: number;
  result?: ActionOutcome | { kind: 'opened' | 'closed' };
  error?: string;
}

/** Mimics the future Fleet recipient: it records an accepted intent once. */
export class FleetSimulator {
  readonly accepted: CommandRecord[] = [];

  accept(record: CommandRecord): void {
    this.accepted.push(record);
  }
}

/**
 * One user input becomes one OperationId and one local engine call. The queue
 * keeps a normal fast click sequence from running two adapter calls at once;
 * it is deliberately not a replacement for the production Application API.
 */
export class CommandDispatcher {
  private seq = 0;
  private tail: Promise<unknown> = Promise.resolve();
  private listeners = new Set<(records: CommandRecord[]) => void>();
  private records: CommandRecord[] = [];

  constructor(readonly fleet: FleetSimulator) {}

  get history(): readonly CommandRecord[] {
    return this.records;
  }

  subscribe(listener: (records: CommandRecord[]) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  dispatch<T extends ActionOutcome | { kind: 'opened' | 'closed' }>(
    kind: CommandKind,
    detail: string | undefined,
    operation: () => Promise<T>,
  ): Promise<CommandRecord> {
    const operationId = `op-${++this.seq}`;
    const record: CommandRecord = {
      operationId,
      kind,
      detail,
      acceptedAt: performance.now(),
    };
    this.records.push(record);
    this.fleet.accept(record);
    this.notify();
    const task = this.tail.then(async () => {
      try {
        record.result = await operation();
      } catch (error) {
        record.error = error instanceof Error ? error.message : String(error);
      } finally {
        record.finishedAt = performance.now();
        this.notify();
      }
      return record;
    });
    this.tail = task.catch(() => undefined);
    return task;
  }

  private notify(): void {
    const snapshot = this.records.slice(-40);
    for (const listener of this.listeners) listener(snapshot);
  }
}
