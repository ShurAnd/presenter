import type { JsId } from '../../types';

export type OoxmlPlayerAction =
  | 'open'
  | 'close'
  | 'next'
  | 'previous'
  | 'go_to_slide'
  | 'rebind';
export type OoxmlPlayerPhase =
  | 'loading'
  | 'ready'
  | 'playing'
  | 'closing'
  | 'closed'
  | 'failed';
export type OoxmlOperationOutcome = 'completed' | 'failed' | 'cancelled' | 'busy';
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
  from_group_id?: JsId;
  material_id?: JsId;
  material_sha256: string;
  target_slide?: number;
  target_click?: number;
  standalone?: boolean;
}

export interface OoxmlPlayerSession {
  player_instance: string;
  authority_epoch: JsId;
  restore_slide?: number;
  restore_click?: number;
  operations: OoxmlPlayerOperation[];
  capabilities: OoxmlCapabilities;
}

export type SemanticNavigationOutcome =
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
