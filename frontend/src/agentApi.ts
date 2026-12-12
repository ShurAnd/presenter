import { invoke } from '@tauri-apps/api/core';
import type {
  AgentCommandReceipt,
  AgentEventBatch,
  AgentSnapshot,
  AgentSubscriptionStart,
} from './agentTypes';

function token(): string {
  const bytes = new Uint8Array(10);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (value) => value.toString(16).padStart(2, '0')).join('');
}

export class AgentClient {
  readonly sessionId = `agent-win-${token()}`;
  private sequence = 0;
  private runtimeInstanceId = '';

  async snapshot(): Promise<AgentSnapshot> {
    const snapshot = await invoke<AgentSnapshot>('agent_snapshot');
    this.runtimeInstanceId = snapshot.runtime_instance_id;
    return snapshot;
  }

  async subscribe(): Promise<AgentSubscriptionStart> {
    const start = await invoke<AgentSubscriptionStart>('agent_snapshot_and_subscribe');
    this.runtimeInstanceId = start.snapshot.runtime_instance_id;
    return start;
  }

  async poll(subscriptionId: string): Promise<AgentEventBatch> {
    return invoke<AgentEventBatch>('agent_poll_events', { subscriptionId });
  }

  async unsubscribe(subscriptionId: string): Promise<void> {
    await invoke('agent_unsubscribe_events', { subscriptionId });
  }

  async ready(snapshot: AgentSnapshot): Promise<void> {
    await invoke('agent_frontend_ready', {
      report: {
        api_version: snapshot.api_version,
        runtime_instance_id: snapshot.runtime_instance_id,
        snapshot_revision: snapshot.revision,
        lifecycle: snapshot.lifecycle.state,
      },
    });
  }

  async submit(command: Record<string, unknown>): Promise<AgentCommandReceipt> {
    if (!this.runtimeInstanceId) await this.snapshot();
    this.sequence += 1;
    return invoke<AgentCommandReceipt>('agent_submit_command', {
      request: {
        api_version: 1,
        runtime_instance_id: this.runtimeInstanceId,
        request_id: `agent-${Date.now()}-${this.sequence}-${token()}`,
        frontend_session_id: this.sessionId,
        client_sequence: String(this.sequence),
        command,
      },
    });
  }

  async result(requestId: string): Promise<AgentCommandReceipt> {
    return invoke<AgentCommandReceipt>('agent_command_result', { requestId });
  }

  async pickEnrollment(): Promise<string | null> {
    return invoke<string | null>('agent_pick_enrollment');
  }

  async pickCacheFiles(): Promise<string[]> {
    return invoke<string[]>('agent_pick_cache_files');
  }
}
