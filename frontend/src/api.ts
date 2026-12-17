import { invoke } from '@tauri-apps/api/core';
import type {
  OoxmlPlayerObservation,
  OoxmlPlayerOperation,
  OoxmlPlayerSession,
  OoxmlResourceRef,
} from './players/ooxml/types';
import type { FleetSetupCommand, FleetSetupOutcome, FleetSetupSnapshot } from './fleetSetupTypes';
import type {
  CommandReceipt,
  EventBatch,
  FrontendReadyReport,
  LifecycleStatus,
  PreviewRef,
  Snapshot,
  SubscriptionStart,
} from './types';

export const API_VERSION = 1;

function randomToken(): string {
  const bytes = new Uint8Array(12);
  crypto.getRandomValues(bytes);
  return Array.from(bytes, (value) => value.toString(16).padStart(2, '0')).join('');
}

function sessionId(): string {
  const key = 'presentator.frontend.session';
  let value = sessionStorage.getItem(key);
  if (!value) {
    value = `win-${randomToken()}`;
    sessionStorage.setItem(key, value);
  }
  return value;
}

let clientSequence = Number(
  sessionStorage.getItem('presentator.frontend.sequence') ?? '0',
);

function nextSequence(): string {
  clientSequence += 1;
  sessionStorage.setItem('presentator.frontend.sequence', String(clientSequence));
  return String(clientSequence);
}

export class ApplicationClient {
  readonly sessionId = sessionId();
  private runtimeInstanceId?: string;

  private async runtimeInstance(): Promise<string> {
    if (!this.runtimeInstanceId) {
      const snapshot = await this.initialSnapshot();
      this.runtimeInstanceId = snapshot.runtime_instance_id;
    }
    return this.runtimeInstanceId;
  }

  async version(): Promise<number> {
    return invoke<number>('api_version');
  }

  async frontendReady(report: FrontendReadyReport): Promise<void> {
    await invoke('frontend_ready', { report });
  }

  async lifecycle(): Promise<LifecycleStatus> {
    return invoke<LifecycleStatus>('lifecycle_status');
  }

  async initialSnapshot(): Promise<Snapshot> {
    const snapshot = await invoke<Snapshot>('initial_snapshot');
    this.runtimeInstanceId = snapshot.runtime_instance_id;
    return snapshot;
  }

  async snapshotAndSubscribe(capacity = 256): Promise<SubscriptionStart> {
    const start = await invoke<SubscriptionStart>('snapshot_and_subscribe', { capacity });
    this.runtimeInstanceId = start.snapshot.runtime_instance_id;
    return start;
  }

  async snapshot(): Promise<Snapshot> {
    const snapshot = await invoke<Snapshot>('snapshot');
    this.runtimeInstanceId = snapshot.runtime_instance_id;
    return snapshot;
  }

  async pollEvents(subscriptionId: string, limit = 64): Promise<EventBatch> {
    return invoke<EventBatch>('poll_events', { subscriptionId, limit });
  }

  async unsubscribe(subscriptionId: string): Promise<boolean> {
    return invoke<boolean>('unsubscribe_events', { subscriptionId });
  }

  async submit(command: unknown): Promise<CommandReceipt> {
    const sequence = nextSequence();
    return invoke<CommandReceipt>('submit_command', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        request_id: `req-${Date.now()}-${sequence}-${randomToken().slice(0, 6)}`,
        frontend_session_id: this.sessionId,
        client_sequence: sequence,
        command,
      },
    });
  }

  async submitSecret(command: unknown): Promise<CommandReceipt> {
    const sequence = nextSequence();
    return invoke<CommandReceipt>('submit_secret_command', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        request_id: `sec-${Date.now()}-${sequence}-${randomToken().slice(0, 6)}`,
        frontend_session_id: this.sessionId,
        client_sequence: sequence,
        command,
      },
    });
  }

  async commandResult(requestId: string): Promise<CommandReceipt> {
    return invoke<CommandReceipt>('command_result', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        request_id: requestId,
      },
    });
  }

  async cancel(commandId: string): Promise<unknown> {
    return invoke('cancel_command', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        command_id: commandId,
      },
    });
  }

  async ooxmlAttach(input: {
    generation: string;
    groupId: string;
    materialId: string;
    materialSha256: string;
  }): Promise<OoxmlPlayerSession> {
    return invoke<OoxmlPlayerSession>('ooxml_player_attach', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        engine_generation: input.generation,
        group_id: input.groupId,
        material_id: input.materialId,
        material_sha256: input.materialSha256,
      },
    });
  }

  async ooxmlPending(playerInstance: string): Promise<OoxmlPlayerOperation[]> {
    return invoke<OoxmlPlayerOperation[]>('ooxml_player_pending', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        player_instance: playerInstance,
      },
    });
  }

  async ooxmlDetach(playerInstance: string): Promise<void> {
    await invoke('ooxml_player_detach', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        player_instance: playerInstance,
      },
    });
  }

  async ooxmlActivate(input: {
    playerInstance: string;
    activationId: string;
    generation: string;
    groupId: string;
    showId: string;
    authorityEpoch: string;
    region: import('./players/ooxml/types').InteractiveRegionId;
    confirmed: boolean;
  }): Promise<import('./players/ooxml/types').OoxmlInteractionResult> {
    return invoke('ooxml_player_activate', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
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

  async ooxmlActivateTrigger(input: {
    playerInstance: string;
    activationId: string;
    generation: string;
    groupId: string;
    showId: string;
    authorityEpoch: string;
    trigger: import('./players/ooxml/types').TriggerIdentity;
  }): Promise<import('./players/ooxml/types').OoxmlInteractionResult> {
    return invoke('ooxml_player_activate_trigger', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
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

  async ooxmlMediaControl(input: {
    playerInstance: string;
    activationId: string;
    generation: string;
    groupId: string;
    showId: string;
    authorityEpoch: string;
    media: import('./players/ooxml/types').MediaIdentity;
    control: import('./players/ooxml/types').EmbeddedMediaControl;
  }): Promise<import('./players/ooxml/types').OoxmlInteractionResult> {
    return invoke('ooxml_player_media_control', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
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
    await invoke('ooxml_probe_lifecycle', { event, generation });
  }

  async ooxmlProbeRegions(
    playerInstance: string,
    regions: import('./players/ooxml/types').OoxmlProbeRegion[],
  ): Promise<void> {
    await invoke('ooxml_probe_regions', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        player_instance: playerInstance,
        regions,
      },
    });
  }

  async ooxmlObserve(observation: OoxmlPlayerObservation): Promise<void> {
    await invoke('ooxml_player_observe', { observation });
  }

  async ooxmlResourceBytes(
    playerInstance: string,
    resource: OoxmlResourceRef,
  ): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('ooxml_resource_bytes', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        player_instance: playerInstance,
        resource,
      },
    });
  }

  async previewBytes(resource: unknown): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('preview_resource_bytes', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        resource,
      },
    });
  }

  async presentPreview(resource: PreviewRef): Promise<void> {
    await invoke('preview_resource_presented', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        resource,
      },
    });
  }

  async updateVideoSurface(input: {
    surfaceId: string;
    generation: string;
    groupId: string;
    materialSha256: string;
    bounds: { x: number; y: number; width: number; height: number; scale: number };
    visible: boolean;
  }): Promise<void> {
    await invoke('update_video_surface', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        surface_id: input.surfaceId,
        generation: input.generation,
        group_id: input.groupId,
        material_sha256: input.materialSha256,
        bounds: input.bounds,
        visible: input.visible,
      },
    });
  }

  async thumbnailBytes(
    materialId: string,
    materialSha256: string,
    page: number,
    fullPdf = false,
  ): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('thumbnail_resource_bytes', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        material_id: materialId,
        material_sha256: materialSha256,
        page,
        ...(fullPdf ? { full_pdf: true } : {}),
      },
    });
  }

  async startShow(materialId: string): Promise<CommandReceipt> {
    return this.submit({ type: 'start_show', params: { material_id: materialId } });
  }

  async startShowSelected(
    materialId: string,
    targets: Array<{ agent_id: string; display_mode?: string }>,
  ): Promise<CommandReceipt> {
    return this.submit({
      type: 'start_show_selected',
      params: { material_id: materialId, targets },
    });
  }

  async setAgentShowEnabled(agentId: string, enabled: boolean): Promise<CommandReceipt> {
    return this.submit({
      type: 'set_agent_show_enabled',
      params: { agent_id: agentId, enabled },
    });
  }

  async setAllAgentsShowEnabled(enabled: boolean): Promise<CommandReceipt> {
    return this.submit({ type: 'set_all_agents_show_enabled', params: { enabled } });
  }

  async closeShow(): Promise<CommandReceipt> {
    return this.submit({ type: 'close_show', params: {} });
  }

  async forceFinish(): Promise<CommandReceipt> {
    return this.submit({ type: 'force_finish', params: {} });
  }

  async forceResetShow(): Promise<CommandReceipt> {
    return this.submit({ type: 'force_reset_show', params: {} });
  }

  async forceResetAgentShow(agentId: string): Promise<CommandReceipt> {
    return this.submit({ type: 'force_reset_agent_show', params: { agent_id: agentId } });
  }

  async next(): Promise<CommandReceipt> {
    return this.submit({ type: 'next', params: {} });
  }

  async previous(): Promise<CommandReceipt> {
    return this.submit({ type: 'previous', params: {} });
  }

  async goToSlide(slide: number): Promise<CommandReceipt> {
    return this.submit({ type: 'go_to_slide', params: { slide } });
  }

  async synchronize(): Promise<CommandReceipt> {
    return this.submit({ type: 'synchronize', params: {} });
  }

  async restoreAll(): Promise<CommandReceipt> {
    return this.submit({ type: 'restore_all', params: {} });
  }

  async restoreDevice(agentId: string): Promise<CommandReceipt> {
    return this.submit({ type: 'restore_device', params: { agent_id: agentId } });
  }

  async videoControl(
    control: 'start' | 'pause' | 'resume' | 'stop' | 'restart' | { seek: { seconds: number } },
    agentId?: string,
  ): Promise<CommandReceipt> {
    return this.submit({
      type: 'video_control',
      params: { agent_id: agentId ?? null, control },
    });
  }

  async embeddedMediaControl(
    slide: number,
    shapeId: number,
    control: 'mute' | 'unmute',
    agentId: string,
  ): Promise<CommandReceipt> {
    return this.submit({
      type: 'embedded_media_control',
      params: { slide, shape_id: shapeId, control, agent_id: agentId },
    });
  }

  async showScene(kind: 'background' | 'clock' | 'timer'): Promise<CommandReceipt> {
    return this.submit({ type: 'show_scene', params: { kind } });
  }

  async closeScene(): Promise<CommandReceipt> {
    return this.submit({ type: 'close_scene', params: {} });
  }

  async setTimer(countdown: boolean, seconds: number): Promise<CommandReceipt> {
    return this.submit({ type: 'set_timer', params: { countdown, seconds } });
  }

  async runTimer(run: boolean): Promise<CommandReceipt> {
    return this.submit({ type: 'run_timer', params: { run } });
  }

  async prepareRaster(materialId: string): Promise<CommandReceipt> {
    return this.submit({ type: 'prepare_raster', params: { material_id: materialId } });
  }

  async selectPreviewMaterial(materialId: string | null, slide?: number): Promise<CommandReceipt> {
    return this.submit({
      type: 'select_preview_material',
      params: { material_id: materialId, slide },
    });
  }

  async startFleet(maxParallel = 2, rateMbit = 0): Promise<CommandReceipt> {
    return this.submit({
      type: 'start_fleet',
      params: { input: { sync: { max_parallel: maxParallel, rate_mbit: rateMbit } } },
    });
  }

  async stopFleet(): Promise<CommandReceipt> {
    return this.submit({ type: 'stop_fleet', params: {} });
  }

  async fleetSetupSnapshot(): Promise<FleetSetupSnapshot> {
    return invoke<FleetSetupSnapshot>('fleet_setup_snapshot', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        payload: null,
      },
    });
  }

  async fleetSetupExecute(command: FleetSetupCommand): Promise<FleetSetupOutcome> {
    return invoke<FleetSetupOutcome>('fleet_setup_execute', {
      request: {
        api_version: API_VERSION,
        runtime_instance_id: await this.runtimeInstance(),
        payload: command,
      },
    });
  }

  async continueRecovery(finish: boolean): Promise<CommandReceipt> {
    return this.submit({ type: 'continue_recovery', params: { finish } });
  }

  async discardRecovery(): Promise<CommandReceipt> {
    return this.submit({ type: 'discard_recovery', params: {} });
  }

  async offlineExport(
    destination: string,
    materialIds: string[],
    includeOriginal: boolean,
    includeRaster: boolean,
  ): Promise<CommandReceipt> {
    return this.submit({
      type: 'offline_export',
      params: {
        destination,
        material_ids: materialIds,
        include_original: includeOriginal,
        include_raster: includeRaster,
      },
    });
  }

  async cancelOfflineExport(generation?: string): Promise<CommandReceipt> {
    return this.submit({
      type: 'cancel_offline_export',
      params: { generation: generation ?? null },
    });
  }

  async pickMaterialFiles(kind?: "audio" | "event"): Promise<string[]> {
    return invoke<string[]>('pick_material_files', {kind: kind ?? null});
  }

  async pickSavePath(defaultName: string): Promise<string | null> {
    return invoke<string | null>('pick_save_path', { defaultName });
  }

  async shutdown(): Promise<LifecycleStatus> {
    return invoke<LifecycleStatus>('request_shutdown');
  }
}
