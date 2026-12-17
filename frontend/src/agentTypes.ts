export interface AgentLifecycle {
  state: string;
  confirmed_stopped: boolean;
  unconfirmed: string[];
}

export interface AgentVideo {
  generation: string;
  operation_id: string;
  seek_operation_id: string;
  show_id: string;
  material_sha256: string;
  state: string;
  duration: number | null;
  position: number | null;
  muted_desired: boolean;
  muted_confirmed: boolean | null;
  mute_error: string | null;
  playback_error: string | null;
}

export interface AgentMedia {
  shape_id: number;
  name: string;
  video: boolean;
  state: string | null;
  position: number | null;
  duration: number | null;
}

export interface AgentSnapshot {
  api_version: number;
  role: 'agent';
  runtime_instance_id: string;
  revision: string;
  lifecycle: AgentLifecycle;
  device: {
    name: string;
    agent_id: string;
    profile: string | null;
    controller_name: string;
    address: string;
    port: number;
    pinned: boolean;
    trusted: boolean;
    enrollment_saved: boolean;
    certificate_sha256: string;
    certificate_not_after: string;
    pptx_display_mode: string;
    pse_runtime_instance_id: string;
  };
  connection: {
    state: string;
    note: string;
    status: string;
    session_id: string;
    auto_reconnect: boolean;
    worker_active: boolean;
    closing_workers: number;
    last_activity_seconds: number | null;
    identify_name: string | null;
  };
  cache: {
    available: boolean;
    count: number;
    bytes: number;
    limit: number;
    clear_requested: boolean;
    clearing: boolean;
    error: string;
  };
  transfer: { name: string; sent: number; total: number } | null;
  import: {
    running: boolean;
    progress: { phase: string; done: number; total: number; bytes: number; message: string } | null;
    summary: {
      added: number;
      already: number;
      failed: number;
      raster_added: number;
      raster_failed: number;
      bytes: number;
      cancelled: boolean;
      errors: string[];
    } | null;
    error: string | null;
  };
  presentation: {
    session_id: string;
    operation_id: string;
    show_id: string;
    phase: string;
    file: { name: string; sha256: string; size: number } | null;
    error: string | null;
    focus: string;
    confirmed: boolean;
    current_slide: number | null;
    total_slides: number | null;
    click_index: number | null;
    click_count: number | null;
    semantic_step: number | null;
    semantic_step_count: number | null;
    semantic_animation_running: boolean | null;
    engine_generation: string;
    media: AgentMedia[] | null;
    state_seq: string;
    display_mode: string;
    video: AgentVideo | null;
    active: boolean;
  };
  scene: {
    state: {
      kind: string;
      revision: string;
      timer: {
        countdown: boolean;
        total: number;
        elapsed_ms: string;
        running: boolean;
        revision: string;
      } | null;
    } | null;
    ready: boolean;
  };
  chairman: {
    authority: { show_id: string; presentation_sha256: string; authority_epoch: string } | null;
    video_ready: boolean;
    media_ready: boolean;
    input_mode: 'observation' | 'preparing' | 'explicit' | 'unavailable' | string;
    pending_intents: number;
    last_intent_result: string | null;
  };
  show_return: {
    show_id: string;
    intent_seq: string;
    file: { name: string; sha256: string; size: number };
    position: number | null;
    total: number | null;
    display_mode: string;
    phase: string;
    error: string | null;
    requested: boolean;
  } | null;
  enrollment_candidate: {
    controller_name: string;
    address: string;
    port: number;
    certificate_sha256: string;
    certificate_not_after: string;
    enrollment_name: string;
    expires_at: number | null;
    max_registrations: number;
    warning: string;
  } | null;
  dark: boolean;
  lab_mode: boolean;
  diagnostics: string[];
}

export interface AgentCommandReceipt {
  request_id: string;
  status: string;
  error: { code: string; message: string; retryable: boolean } | null;
}

export interface AgentSubscriptionStart {
  snapshot: AgentSnapshot;
  subscription_id: string;
  cursor: string;
}

export interface AgentEventBatch {
  events: Array<{ sequence: string; revision: string; kind: string }>;
  snapshot: AgentSnapshot | null;
  resync_required: boolean;
}
