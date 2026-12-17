export type JsId = string;

export interface ApiError {
  code: string;
  message: string;
  retryable: boolean;
}

export interface Readiness {
  available: boolean;
  reason?: string;
}

export interface MaterialAgentReadiness {
  state: string;
  ready: boolean;
  online: boolean;
  known: boolean;
  recheck: boolean;
  error?: string;
}

export interface TransferState {
  status: string;
  progress: number;
  error?: string;
}

export interface Material {
  id: JsId;
  revision: JsId;
  name: string;
  kind: string;
  status: string;
  pages: number;
  repeat: boolean;
  sha256?: string;
  size?: JsId;
  hash_generation: JsId;
  native_ready: boolean;
  raster_ready: boolean;
  raster_slides: number;
  transfer: TransferState;
  agents: Record<string, MaterialAgentReadiness>;
  selected_for_preview: boolean;
  shown: boolean;
}

export interface MaterialsDto {
  revision: JsId;
  items: Material[];
  active_material_id?: JsId;
}

export interface ParticipationAgent {
  agent_id: string;
  name: string;
  connected: boolean;
  authorized: boolean;
  ready: boolean;
  readiness_state?: string;
  show_enabled: boolean;
  participating: boolean;
  showing: boolean;
  close_pending: boolean;
  close_confirmed: boolean;
  close_unconfirmed: boolean;
  actual_state_known: boolean;
  pending_change?: 'enabling' | 'disabling';
  pending: boolean;
  phase?: string;
  display_mode?: string;
  actual_display_mode?: string;
  current_position?: Position;
  current_slide?: number;
  playback_state: string;
  position_seconds?: number;
  muted?: boolean;
  embedded_muted_by_shape?: Record<string, boolean>;
  embedded_media_mute?: boolean;
  error?: string;
  restore_available: boolean;
}

export interface ParticipationDto {
  revision: JsId;
  auto_plan_active: boolean;
  disabled_agent_ids: string[];
  agents: ParticipationAgent[];
}

export interface Position {
  slide?: number;
  click?: number;
  click_count?: number;
  single: boolean;
}

export interface Participant {
  agent_id: string;
  session_id: JsId;
  show_id: JsId;
  display_mode: string;
  actual_display_mode?: string;
  online: boolean;
  phase: string;
  observed_position?: Position;
  locally_closed: boolean;
  recovering: boolean;
  pending: boolean;
  slide_sync: boolean;
  animation_sync: boolean;
  native_action: boolean;
  video_seek: boolean;
  embedded_media: boolean;
  embedded_media_mute?: boolean;
  error?: string;
}

export interface RestoreResult {
  outcome: 'already_healthy' | 'restored' | 'in_progress' | 'unavailable' | 'impossible' | 'unconfirmed';
  detail: string;
}

export interface ActiveShow {
  group_id: JsId;
  intent_seq: JsId;
  material_id?: JsId;
  material_name: string;
  material_sha256: string;
  material_size: JsId;
  kind?: string;
  target: Position;
  total_slides?: number;
  closing: boolean;
  restoring: boolean;
  restore_results?: Record<string, RestoreResult>;
  participants: Record<string, Participant>;
  retired_count: number;
  pending_confirmations: number;
  dispatch_failures: number;
  started_elapsed_ms?: JsId;
  platform_error?: string;
  chairman_agent_id?: string;
  chairman_status?: string;
}

export interface EmergencyResetTarget {
  agent_id: string;
  session_id: JsId;
  show_id: JsId;
  operation_id: JsId;
  state: 'running' | 'confirmed' | 'unconfirmed' | 'unavailable' | 'failed' | string;
  error?: string;
}

export interface EmergencyReset {
  id: JsId;
  group_id: JsId;
  agent_id?: string;
  state: 'running' | 'confirmed' | 'partial' | 'unconfirmed' | 'unavailable' | 'failed' | string;
  targets: EmergencyResetTarget[];
}

export interface PlaybackDto {
  group_id: JsId;
  material_id?: JsId;
  local_playback_enabled: boolean;
  material_sha256: string;
  engine: string;
  engine_generation: JsId;
  authority_epoch: JsId;
  phase: string;
  standalone: boolean;
  forced_display_mode?: 'native' | 'pse' | 'raster';
  pending_open: boolean;
  closing: boolean;
  suppressed: boolean;
  desired: Position;
  observed?: Position;
  video?: VideoTelemetryDto;
  observed_elapsed_ms?: JsId;
  pending_operations: number;
  pending_local_navigation?: number;
  current_navigation?: NavigationOutcomeDto;
  last_navigation?: NavigationOutcomeDto;
  navigation_history?: NavigationOutcomeDto[];
  agent_navigation?: AgentNavigationDto[];
  error?: string;
}

export interface NavigationOutcomeDto {
  operation_id: JsId;
  effect_id: JsId;
  engine_generation: JsId;
  outcome: string;
  before: {
    slide?: number;
    step?: number;
    step_count?: number;
    animation_running?: boolean;
  };
  after: {
    slide?: number;
    step?: number;
    step_count?: number;
    animation_running?: boolean;
  };
  native_action_count: number;
  synchronization: string;
  source?: 'operator' | 'chairman_explicit' | string;
  source_agent_id?: string;
  intent_id?: JsId;
  source_sequence?: JsId;
  controller_sequence?: JsId;
  target_revision?: JsId;
}

export interface AgentNavigationDto {
  agent_id: string;
  session_id: JsId;
  show_id: JsId;
  display_mode: 'native' | 'pse' | 'raster';
  operation_id?: JsId;
  navigation_intent_id?: JsId;
  phase: string;
  queue_depth: number;
  target_slide?: number;
  observed: NavigationOutcomeDto['before'];
  semantic_native_mapping_known: boolean;
  requires_reconciliation: boolean;
  visual_phase_unknown: boolean;
  correction_attempts: number;
  last_outcome?: string;
  last_ack_ms?: JsId;
}

export interface VideoTelemetryDto {
  position_seconds: number;
  duration_seconds: number;
  playing: boolean;
  stopped: boolean;
  muted?: boolean;
  seek_available: boolean;
}

export interface NavigationDto {
  next: Readiness;
  previous: Readiness;
  go_to: Readiness;
  total_slides?: number;
}

export interface PreviewRef {
  resource_id: string;
  runtime_instance_id: JsId;
  preview_generation: JsId;
  material_id?: JsId;
  material_sha256: string;
  page?: number;
  kind?: string;
  engine_generation?: JsId;
}

export interface ThumbnailMetadata {
  material_id: JsId;
  name: string;
  kind: string;
  sha256?: string;
  expected_pages: number;
  priority: string;
}

export interface PreviewDto {
  revision: JsId;
  generation: JsId;
  mode: string;
  selected_material_id?: JsId;
  target_material_id?: JsId;
  material_sha256: string;
  name: string;
  kind?: string;
  page?: number;
  cache_ready: boolean;
  ready: boolean;
  presented: boolean;
  error?: string;
  resource?: PreviewRef;
  thumbnails: ThumbnailMetadata[];
}

export interface AgentDto {
  agent_id: string;
  name: string;
  state: string;
  session_id: JsId;
  protocol_version: number;
  app_version: string;
  ping_ms?: JsId;
  last_error: string;
  capabilities: {
    powerpoint: boolean;
    pdf: boolean;
    video: boolean;
    image: boolean;
    file_transfer: boolean;
    slide_sync: boolean;
    slide_animations: boolean;
    embedded_media: boolean;
    embedded_media_mute?: boolean;
    raster_show: boolean;
    video_show: boolean;
    video_seek: boolean;
    chairman_control: boolean;
    chairman_ack: boolean;
    native_action: boolean;
    scene_control: boolean;
    remote_materials: string[];
  };
}

export interface FleetDto {
  attached: boolean;
  generation: JsId;
  server_running: boolean;
  server_address: string;
  server_error: string;
  backpressure: boolean;
  pending_forward: number;
  event_overflows: JsId;
  agents: AgentDto[];
}

export interface SyncDto {
  active: boolean;
  revision: JsId;
  lifecycle: string;
  controller_generation: JsId;
  worker_generation?: JsId;
  desired_materials: number;
  active_transfers: number;
  errors: number;
  capable_agents: number;
  online_agents: number;
  known_agents: number;
  last_error?: string;
  stop_posted: boolean;
  stop_confirmed: boolean;
}

export interface AudioTrack {
  id: JsId;
  name: string;
}

export interface AudioDto {
  revision: JsId;
  tracks: AudioTrack[];
  current_id?: JsId;
  state: string;
  position_seconds: number;
  duration_seconds: number;
  insert_id?: JsId;
  insert_state: string;
  insert_position_seconds: number;
  insert_duration_seconds: number;
  list: boolean;
  repeat: boolean;
  volume: number;
  message?: string;
  can_seek: Readiness;
}

export interface TimerDto {
  countdown: boolean;
  total_seconds: number;
  elapsed_ms: JsId;
  remaining_ms: JsId;
  running: boolean;
}

export interface SceneTarget {
  confirmed?: string;
  pending: boolean;
  locally_closed: boolean;
  unconfirmed: boolean;
  error?: string;
}

export interface SceneDto {
  revision: JsId;
  kind?: string;
  targets: Record<string, SceneTarget>;
  local_screen: string;
  local_timer: TimerDto;
  pending: number;
  unconfirmed: number;
  errors: number;
  message: string;
}

export interface VinteoDto {
  revision: JsId;
  generation: JsId;
  enabled: boolean;
  base_url: string;
  username: string;
  insecure: boolean;
  connection_timeout: string;
  request_timeout: string;
  poll_interval: string;
  call_protocol: string;
  favorites: Array<{ name: string; address: string }>;
  has_password: boolean;
  has_stored_password: boolean;
  has_session_password: boolean;
  save_password: boolean;
  password_prompt: boolean;
  connected: boolean;
  availability: string;
  confirmed: boolean;
  hardware_tested: boolean;
  auth: string;
  call_state: string;
  call_peer: string;
  call_participant: string;
  participants: number;
  stale: boolean;
  pending: string;
  pending_elapsed_ms?: JsId;
  unresolved_origins: number;
  status: string;
  error?: string;
  can_call: Readiness;
  can_hang_up: Readiness;
  can_check: Readiness;
  can_acknowledge: boolean;
}

export interface OfflineProgress {
  phase: string;
  done: number;
  total: number;
  bytes: JsId;
  message: string;
}

export interface OfflineDto {
  revision: JsId;
  generation: JsId;
  state: string;
  destination?: string;
  selected_materials: number;
  include_original: boolean;
  include_raster: boolean;
  warnings: string[];
  progress?: OfflineProgress;
  error?: string;
  cancel_requested: boolean;
  raster_ready: number;
  raster_total: number;
  import_supported: boolean;
}

export interface RecoveryDto {
  enabled: boolean;
  prompt_available: boolean;
  finish_pending: boolean;
  load_error?: string;
  source_error?: string;
  chairman_hint?: string;
  material_item_id?: JsId;
  write_disabled: boolean;
  store_error?: string;
  last_saved_at_unix_ms?: JsId;
  tracking: boolean;
}

export interface OperationDto {
  id: { runtime_instance_id: JsId; sequence: JsId };
  kind: string;
  label: string;
  state: string;
  message: string;
}

export interface ShutdownDto {
  confirmed: boolean;
  resources_confirmed: boolean;
  unconfirmed_reasons: string[];
  recovery_flush_error?: string;
  material_save_error?: string;
  cancelled_commands: number;
  unflushed_forward_events: number;
  playback_unconfirmed: boolean;
  audio_release_confirmed: boolean;
  sync_release_confirmed: boolean;
  preview_requests_cancelled: number;
  raster_plan_cancelled: boolean;
  offline_export_state: string;
  vinteo_release_confirmed: boolean;
  vinteo_unresolved_operations: number;
  scene_pending_targets: number;
  scene_unconfirmed_targets: number;
}

export interface InterfaceReadiness {
  can_start: Readiness;
  can_close: Readiness;
  can_next: Readiness;
  can_previous: Readiness;
  can_seek: Readiness;
  can_restore: Readiness;
  can_synchronize: Readiness;
  can_call: Readiness;
  can_hang_up: Readiness;
}

export interface Snapshot {
  api_version: number;
  runtime_instance_id: JsId;
  revision: JsId;
  lifecycle: string;
  mode: string;
  materials: MaterialsDto;
  event: {
    revision: JsId;
    event_id: JsId;
    name: string;
    dirty: boolean;
    saved_revision: JsId;
    state: string;
    state_error?: string;
    selected_material_id?: JsId;
  };
  active_show?: ActiveShow;
  selected_targets: string[];
  participation: ParticipationDto;
  playback: PlaybackDto;
  navigation: NavigationDto;
  preview: PreviewDto;
  fleet: FleetDto;
  sync: SyncDto;
  audio: AudioDto;
  scene: SceneDto;
  vinteo: VinteoDto;
  offline: OfflineDto;
  recovery: RecoveryDto;
  emergency: EmergencyReset[];
  operations: OperationDto[];
  shutdown?: ShutdownDto;
  readiness: InterfaceReadiness;
  metrics: {
    iterations: JsId;
    commands: JsId;
    observations: JsId;
    deadline_fires: JsId;
    snapshots: JsId;
    event_gaps: JsId;
  };
}

export interface CommandReceipt {
  api_version: number;
  runtime_instance_id: JsId;
  request_id: string;
  command_id?: JsId;
  status: string;
  operation?: { runtime_instance_id: JsId; sequence: JsId };
  dispatch?: ShowDispatch;
  snapshot_revision?: JsId;
  error?: ApiError;
}

export interface ShowDispatch {
  sent: number;
  failed: number;
  open_sent: number;
  open_failed: number;
  close_sent: number;
  close_failed: number;
}

export interface EventEnvelope {
  api_version: number;
  runtime_instance_id: JsId;
  sequence: JsId;
  snapshot_revision?: JsId;
  event: { type: string; params?: unknown };
}

export interface EventBatch {
  subscription_id: JsId;
  cursor: JsId;
  events: EventEnvelope[];
  resync_required: boolean;
}

export interface SubscriptionStart {
  snapshot: Snapshot;
  subscription_id: JsId;
  cursor: JsId;
}

export interface LifecycleStatus {
  api_version: number;
  runtime_instance_id?: JsId;
  lifecycle: string;
  stop_requested: boolean;
  confirmed_stopped: boolean;
  shutdown_confirmed: boolean;
  unconfirmed: boolean;
  shutdown?: ShutdownDto;
}

export interface FrontendReadyReport {
  api_version: number;
  runtime_instance_id: JsId;
  snapshot_revision: JsId;
  lifecycle: string;
}
