import { invoke } from '@tauri-apps/api/core';
import type { ApplicationClient } from './api';
import type {
  OoxmlInteractionResult,
  OoxmlPlayerObservation,
  OoxmlPlayerOperation,
  OoxmlPlayerSession,
  OoxmlResourceRef,
} from './players/ooxml/types';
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
  private pseRuntimeInstanceId = '';

  private pseRuntime(): string {
    if (!this.pseRuntimeInstanceId) throw new Error('PSE RuntimeInstanceId ещё не получен');
    return this.pseRuntimeInstanceId;
  }

  async snapshot(): Promise<AgentSnapshot> {
    const snapshot = await invoke<AgentSnapshot>('agent_snapshot');
    this.runtimeInstanceId = snapshot.runtime_instance_id;
    this.pseRuntimeInstanceId = snapshot.device.pse_runtime_instance_id;
    return snapshot;
  }

  async subscribe(): Promise<AgentSubscriptionStart> {
    const start = await invoke<AgentSubscriptionStart>('agent_snapshot_and_subscribe');
    this.runtimeInstanceId = start.snapshot.runtime_instance_id;
    this.pseRuntimeInstanceId = start.snapshot.device.pse_runtime_instance_id;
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

  async setPseStage(active: boolean): Promise<void> {
    await invoke('agent_pse_stage', { active });
  }

  async reportPseError(message: string): Promise<void> {
    await invoke('agent_pse_frontend_error', { message: message.slice(0, 2048) });
  }

  async ooxmlAttach(input: Parameters<ApplicationClient['ooxmlAttach']>[0]): Promise<OoxmlPlayerSession> {
    return invoke('agent_pse_attach', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        engine_generation: input.generation,
        group_id: input.groupId,
        material_id: input.materialId,
        material_sha256: input.materialSha256,
      },
    });
  }

  async ooxmlPending(playerInstance: string): Promise<OoxmlPlayerOperation[]> {
    return invoke('agent_pse_pending', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: playerInstance,
      },
    });
  }

  async ooxmlDetach(
    playerInstance: string,
    cleanup?: import('./players/ooxml/types').OoxmlPlayerCleanupResult,
  ): Promise<void> {
    await invoke('agent_pse_detach', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: playerInstance,
      },
      cleanup,
    });
  }

  async ooxmlObserve(observation: OoxmlPlayerObservation): Promise<void> {
    await invoke('agent_pse_observe', { observation });
  }

  async ooxmlResourceBytes(_playerInstance: string, resource: OoxmlResourceRef): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('agent_pse_resource', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: _playerInstance,
        resource,
      },
    });
  }

  async ooxmlActivate(input: Parameters<ApplicationClient['ooxmlActivate']>[0]): Promise<OoxmlInteractionResult> {
    return invoke('agent_pse_activate', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: input.playerInstance,
        activation_id: input.activationId,
        engine_generation: input.generation,
        group_id: input.groupId,
        show_id: input.showId,
        authority_epoch: input.authorityEpoch,
        region: input.region,
        confirmed: input.confirmed,
      },
    });
  }

  async ooxmlActivateTrigger(input: Parameters<ApplicationClient['ooxmlActivateTrigger']>[0]): Promise<OoxmlInteractionResult> {
    return invoke('agent_pse_activate_trigger', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: input.playerInstance,
        activation_id: input.activationId,
        engine_generation: input.generation,
        group_id: input.groupId,
        show_id: input.showId,
        authority_epoch: input.authorityEpoch,
        trigger: input.trigger,
      },
    });
  }

  async ooxmlMediaControl(input: Parameters<ApplicationClient['ooxmlMediaControl']>[0]): Promise<OoxmlInteractionResult> {
    return invoke('agent_pse_media_control', {
      request: {
        api_version: 1,
        runtime_instance_id: this.pseRuntime(),
        player_instance: input.playerInstance,
        activation_id: input.activationId,
        engine_generation: input.generation,
        group_id: input.groupId,
        show_id: input.showId,
        authority_epoch: input.authorityEpoch,
        media: input.media,
        control: input.control,
      },
    });
  }

  async ooxmlLifecycle(event: string, generation: string): Promise<void> {
    await invoke('agent_pse_frontend_error', { message: `lifecycle=${event} generation=${generation}` });
  }

  async ooxmlProbeRegions(
    _playerInstance: string,
    _regions: Parameters<ApplicationClient['ooxmlProbeRegions']>[1],
  ): Promise<void> {}
}
