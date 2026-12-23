import type { JsId } from '../../types';

export type OoxmlPlayerAction =
  | 'open'
  | 'close'
  | 'next'
  | 'previous'
  | 'go_to_slide'
  | 'activate_trigger'
  | 'media_control'
  | 'rebind';
export type OoxmlPlayerPhase =
  | 'loading'
  | 'ready'
  | 'playing'
  | 'closing'
  | 'closed'
  | 'failed';
export type OoxmlOperationOutcome = 'completed' | 'failed' | 'cancelled' | 'busy';
export type OoxmlPlayerCleanupResult =
  | { result: 'released' }
  | { result: 'failed'; error: string };
export type OoxmlCapability = 'supported' | 'partial' | 'unsupported' | 'not_verified';

export interface OoxmlCapabilities {
  render: OoxmlCapability;
  basic_navigation: OoxmlCapability;
  animation_playback: OoxmlCapability;
  animation_step_completion: OoxmlCapability;
  previous_step: OoxmlCapability;
  go_to_slide: OoxmlCapability;
  embedded_media: OoxmlCapability;
  internal_hyperlinks: OoxmlCapability;
  triggers: OoxmlCapability;
}

export interface OoxmlPlayerOperation {
  effect_id: JsId;
  authority_epoch?: JsId;
  action: OoxmlPlayerAction;
  engine_generation: JsId;
  group_id: JsId;
  show_id?: JsId;
  from_group_id?: JsId;
  material_id?: JsId;
  material_sha256: string;
  target_slide?: number;
  target_click?: number;
  suppress_auto_media?: boolean;
  trigger?: TriggerIdentity;
  media?: MediaIdentity;
  media_control?: EmbeddedMediaControl;
  standalone?: boolean;
}

export type HyperlinkTrigger = 'click' | 'hover';
export type ExternalLinkKind =
  | 'http'
  | 'local_file'
  | 'network_path'
  | 'external_presentation'
  | 'unsupported';

export interface TextFragmentIdentity {
  paragraph_index: number;
  run_index: number;
}

export interface HyperlinkActionIdentity {
  relationship_id?: string;
  action: string;
  trigger: HyperlinkTrigger;
  text?: TextFragmentIdentity;
  occurrence: number;
}

export interface InteractiveRegionId {
  presentation_sha256: string;
  slide_id: number;
  slide_number: number;
  shape_id: number;
  action: HyperlinkActionIdentity;
}

export type HyperlinkTarget =
  | { kind: 'slide'; slide_id: number; slide_number: number }
  | { kind: 'first_slide' }
  | { kind: 'last_slide' }
  | { kind: 'next_slide' }
  | { kind: 'previous_slide' }
  | { kind: 'last_viewed_slide' }
  | { kind: 'external'; target: string; classification: ExternalLinkKind }
  | { kind: 'unsupported' };

export interface InteractiveRegion {
  id: InteractiveRegionId;
  target: HyperlinkTarget;
  source_shape_index: number;
}

export interface TriggerIdentity {
  presentation_sha256: string;
  slide_id: number;
  slide_number: number;
  shape_id: number;
  sequence_id: number;
  group_index: number;
}

export type TriggerVisibility = 'reveal' | 'hide' | 'unknown';

export interface TriggerEffect {
  effect_id: number;
  target_shape_id: number;
  preset_class: string;
  preset_id?: number;
  visibility: TriggerVisibility;
}

export interface InteractiveTrigger {
  id: TriggerIdentity;
  source_shape_index: number;
  restartable: boolean;
  source_initially_hidden: boolean;
  effects: TriggerEffect[];
}

export interface MediaIdentity {
  presentation_sha256: string;
  slide_id: number;
  slide_number: number;
  shape_id: number;
  relationship_id: string;
  action_id?: number;
}

export type EmbeddedMediaKind = 'video' | 'audio';
export type EmbeddedMediaStartMode = 'auto' | 'click' | 'sequence' | 'unknown';
export type EmbeddedMediaControl = 'play' | 'pause' | 'resume' | 'stop' | 'restart' | 'mute' | 'unmute';

export interface EmbeddedMedia {
  id: MediaIdentity;
  kind: EmbeddedMediaKind;
  start_mode: EmbeddedMediaStartMode;
  source_shape_index: number;
  target: string;
  media_relationship_id?: string;
  volume?: number;
}

export interface MediaTelemetry {
  media: EmbeddedMedia;
  elementId: string;
  playing: boolean;
  positionMs: number;
  durationMs?: number;
  muted: boolean;
  volume: number;
  readyState: number;
  ended: boolean;
}

export interface OoxmlMediaObservation {
  media: MediaIdentity;
  control: EmbeddedMediaControl;
  playing: boolean;
  position_ms?: number;
  duration_ms?: number;
  muted?: boolean;
}

export interface OoxmlPlayerSession {
  player_instance: string;
  authority_epoch: JsId;
  show_id: JsId;
  restore_slide?: number;
  restore_click?: number;
  operations: OoxmlPlayerOperation[];
  capabilities: OoxmlCapabilities;
  interactive_regions?: InteractiveRegion[];
  interactive_triggers?: InteractiveTrigger[];
  embedded_media?: EmbeddedMedia[];
  probe_hyperlinks?: boolean;
}

export interface OoxmlProbeRegion {
  shape_id: number;
  slide_id?: number;
  slide_number?: number;
  matched: boolean;
  action: string;
  target: string;
  text: string;
  x: number;
  y: number;
  trigger?: TriggerIdentity;
  media?: MediaIdentity;
}

export type OoxmlInteractionStatus =
  | 'accepted'
  | 'duplicate'
  | 'held'
  | 'confirmation_required'
  | 'blocked';

export interface OoxmlInteractionResult {
  status: OoxmlInteractionStatus;
  external_kind?: ExternalLinkKind;
  target?: string;
}

export type SemanticNavigationOutcome =
  | 'trigger_started'
  | 'media_action_applied'
  | 'animation_started'
  | 'animation_completed'
  | 'slide_changed'
  | 'previous_step'
  | 'held'
  | 'end_of_show'
  | 'unsupported'
  | 'failed'
  | 'cancelled'
  | 'unconfirmed';

export interface SemanticNavigationPosition {
  slide?: number;
  step?: number;
  step_count?: number;
  animation_running?: boolean;
}

export interface SemanticNavigationObservation {
  outcome: SemanticNavigationOutcome;
  before: SemanticNavigationPosition;
  after: SemanticNavigationPosition;
  execution_ms?: number;
}

export interface OoxmlPlayerObservation {
  api_version: number;
  runtime_instance_id: JsId;
  player_instance: string;
  material_id: JsId;
  material_sha256: string;
  engine_generation: JsId;
  group_id: JsId;
  authority_epoch: JsId;
  effect_id?: JsId;
  operation_outcome?: OoxmlOperationOutcome;
  phase: OoxmlPlayerPhase;
  observed_slide?: number;
  total_slides?: number;
  observed_step?: number;
  step_count?: number;
  animation_running?: boolean;
  navigation?: SemanticNavigationObservation;
  trigger?: TriggerIdentity;
  media?: OoxmlMediaObservation;
  error?: string;
}

export interface OoxmlResourceRef {
  resource_id: string;
  runtime_instance_id: JsId;
  material_id: JsId;
  material_sha256: string;
  engine_generation: JsId;
  group_id: JsId;
}

export type EnginePhase =
  | 'idle'
  | 'loading'
  | 'ready'
  | 'running'
  | 'complete'
  | 'seeded'
  | 'error'
  | 'closed';

export type ActionKind =
  | 'triggerStarted'
  | 'mediaApplied'
  | 'animationStarted'
  | 'animationCompleted'
  | 'animationReverted'
  | 'slideChanged'
  | 'endOfShow'
  | 'held'
  | 'rejected'
  | 'cancelled'
  | 'unsupported'
  | 'error';

export interface AdapterState {
  generation: number;
  loaded: boolean;
  loading: boolean;
  slideIndex: number;
  slideCount: number;
  stepIndex: number;
  stepCount: number | null;
  phase: EnginePhase;
  animationRunning: boolean;
  isComplete: boolean;
  isAtEnd: boolean;
  presenting: boolean;
  lastAction: string;
  lastOutcome?: ActionOutcome;
  media: MediaTelemetry[];
}

export interface ActionOutcome {
  kind: ActionKind;
  generation: number;
  beforeSlide: number | null;
  afterSlide: number | null;
  beforeStep: number | null;
  afterStep: number | null;
  beforeAnimationRunning: boolean | null;
  afterAnimationRunning: boolean | null;
  executionMs?: number;
  reason?: string;
  media?: OoxmlMediaObservation;
}

export interface PresentationSnapshot {
  stepIndex: number;
  stepCount: number | null;
  phase: 'idle' | 'ready' | 'running' | 'complete' | 'seeded';
  animationRunning: boolean;
  isComplete: boolean;
  isSeededCompleted: boolean;
  slideIndex: number;
  slideCount: number;
  presenting: boolean;
  endOfShow: boolean;
}
