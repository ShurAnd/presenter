import type { OoxmlAdapter } from './adapter';
import type { OoxmlOperationOutcome, OoxmlPlayerOperation } from './types';

export interface NavigationResult {
  outcome: OoxmlOperationOutcome;
  error?: string;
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
          : operation.target_slide && operation.target_slide > 0
            ? await adapter.goToSlide(operation.target_slide - 1)
            : null;
    if (!result) return { outcome: 'failed', error: 'Некорректный GoToSlide' };
    if (result.kind === 'cancelled') return { outcome: 'cancelled', error: result.reason };
    if (result.kind === 'error' || result.kind === 'unsupported' || result.kind === 'rejected') {
      return {
        outcome: 'failed',
        error: result.reason ?? `OOXML navigation: ${result.kind}`,
      };
    }
    return { outcome: 'completed' };
  } catch (error) {
    return {
      outcome: 'failed',
      error: error instanceof Error ? error.message : String(error),
    };
  }
}
