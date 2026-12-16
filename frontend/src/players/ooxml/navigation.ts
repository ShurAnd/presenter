import type { OoxmlAdapter } from './adapter';
import type {
  ActionOutcome,
  OoxmlOperationOutcome,
  OoxmlPlayerOperation,
  SemanticNavigationObservation,
  SemanticNavigationOutcome,
  SemanticNavigationPosition,
} from './types';

export interface NavigationResult {
  outcome: OoxmlOperationOutcome;
  navigation?: SemanticNavigationObservation;
  media?: import('./types').OoxmlMediaObservation;
  error?: string;
}

function position(
  slide: number | null,
  step: number | null,
  animationRunning: boolean | null,
  stepCount: number | null,
): SemanticNavigationPosition {
  return {
    ...(slide === null ? {} : { slide: slide + 1 }),
    ...(step === null ? {} : { step }),
    ...(stepCount === null ? {} : { step_count: stepCount }),
    ...(animationRunning === null ? {} : { animation_running: animationRunning }),
  };
}

function semanticOutcome(kind: ActionOutcome['kind']): SemanticNavigationOutcome {
  switch (kind) {
    case 'triggerStarted':
      return 'trigger_started';
    case 'mediaApplied':
      return 'media_action_applied';
    case 'animationStarted':
      return 'animation_started';
    case 'animationCompleted':
      return 'animation_completed';
    case 'animationReverted':
      return 'previous_step';
    case 'slideChanged':
      return 'slide_changed';
    case 'endOfShow':
      return 'end_of_show';
    case 'held':
      return 'held';
    case 'cancelled':
      return 'cancelled';
    case 'unsupported':
    case 'rejected':
      return 'unsupported';
    case 'error':
      return 'failed';
  }
}

function navigationFor(
  adapter: OoxmlAdapter,
  result: ActionOutcome,
): SemanticNavigationObservation {
  const state = adapter.getState();
  const afterStepCount = result.afterSlide === state.slideIndex ? state.stepCount : null;
  return {
    outcome: semanticOutcome(result.kind),
    ...(result.executionMs === undefined
      ? {}
      : { execution_ms: Math.max(0, Math.round(result.executionMs)) }),
    before: position(
      result.beforeSlide,
      result.beforeStep,
      result.beforeAnimationRunning,
      result.beforeSlide === state.slideIndex ? state.stepCount : null,
    ),
    after: position(
      result.afterSlide,
      result.afterStep,
      result.afterAnimationRunning,
      afterStepCount,
    ),
  };
}

export async function performOoxmlOperation(
  adapter: OoxmlAdapter,
  operation: OoxmlPlayerOperation,
): Promise<NavigationResult> {
  try {
    if (operation.action === 'open' || operation.action === 'rebind') {
      return { outcome: 'completed' };
    }
    if (operation.action === 'close') {
      await adapter.close();
      return { outcome: 'completed' };
    }
    if (!adapter.getState().loaded) return { outcome: 'busy', error: 'PPTX ещё загружается' };
    const result =
      operation.action === 'next'
        ? await adapter.nextStep()
        : operation.action === 'previous'
          ? await adapter.previousStep()
          : operation.action === 'activate_trigger' && operation.trigger
            ? await adapter.activateTrigger(operation.trigger)
            : operation.action === 'media_control' && operation.media && operation.media_control
              ? await adapter.controlMedia(operation.media, operation.media_control)
              : operation.target_slide && operation.target_slide > 0
              ? await adapter.goToSlide(operation.target_slide - 1, operation.suppress_auto_media === true)
              : null;
    if (!result) return { outcome: 'failed', error: 'Некорректное действие OOXML Player' };
    const navigation = navigationFor(adapter, result);
    if (result.kind === 'cancelled') {
      return { outcome: 'cancelled', navigation, error: result.reason };
    }
    if (result.kind === 'error' || result.kind === 'unsupported' || result.kind === 'rejected') {
      return {
        outcome: 'failed',
        navigation,
        ...(result.media ? { media: result.media } : {}),
        error: result.reason ?? `OOXML navigation: ${result.kind}`,
      };
    }
    return { outcome: 'completed', navigation, ...(result.media ? { media: result.media } : {}) };
  } catch (error) {
    return {
      outcome: 'failed',
      error: error instanceof Error ? error.message : String(error),
    };
  }
}
