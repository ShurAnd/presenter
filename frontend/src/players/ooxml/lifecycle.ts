import { API_VERSION, type ApplicationClient } from '../../api';
import type { AdapterState, OoxmlOperationOutcome, OoxmlPlayerCleanupResult, OoxmlPlayerObservation, OoxmlPlayerPhase, OoxmlPlayerSession, SemanticNavigationObservation } from './types';

export async function attachOoxmlPlayer(
  client: Pick<ApplicationClient, 'ooxmlAttach'>,
  identity: Parameters<ApplicationClient['ooxmlAttach']>[0],
  alive: () => boolean,
  timeoutMs = 60_000,
): Promise<OoxmlPlayerSession> {
  const deadline = Date.now() + timeoutMs;
  let delay = 25;
  while (alive()) {
    try {
      return await client.ooxmlAttach(identity);
    } catch (cause) {
      if ((!isStaleObservationError(cause) && !isBusyError(cause)) || Date.now() >= deadline) throw cause;
      await new Promise<void>((resolve) => setTimeout(resolve, delay));
      delay = Math.min(100, delay * 2);
    }
  }
  throw new DOMException('PPTX closed', 'AbortError');
}

export function observationFor(
  runtimeInstanceId: string,
  session: OoxmlPlayerSession,
  identity: { materialId: string; materialSha256: string; generation: string; groupId: string },
  state: AdapterState,
  phase: OoxmlPlayerPhase,
  operation?: {
    effectId?: string;
    outcome: OoxmlOperationOutcome;
    navigation?: SemanticNavigationObservation;
    trigger?: import('./types').TriggerIdentity;
    media?: import('./types').OoxmlMediaObservation;
    error?: string;
  },
): OoxmlPlayerObservation {
  const active = phase === 'ready' || phase === 'playing';
  return {
    api_version: API_VERSION,
    runtime_instance_id: runtimeInstanceId,
    player_instance: session.player_instance,
    material_id: identity.materialId,
    material_sha256: identity.materialSha256,
    engine_generation: identity.generation,
    group_id: identity.groupId,
    authority_epoch: session.authority_epoch,
    ...(operation
      ? {
          ...(operation.effectId
            ? { effect_id: operation.effectId, operation_outcome: operation.outcome }
            : {}),
          ...(operation.navigation ? { navigation: operation.navigation } : {}),
          ...(operation.trigger ? { trigger: operation.trigger } : {}),
          ...(operation.media ? { media: operation.media } : {}),
          ...(operation.error ? { error: operation.error.slice(0, 2048) } : {}),
        }
      : {}),
    phase,
    ...(active
      ? {
          observed_slide: state.slideIndex + 1,
          total_slides: state.slideCount,
          observed_step: state.stepIndex,
          ...(state.stepCount === null ? {} : { step_count: state.stepCount }),
          animation_running: state.animationRunning,
        }
      : {}),
  };
}

export async function detachOoxmlAfterCleanup(
  engine: { close: () => Promise<void> },
  transport: Pick<ApplicationClient, 'ooxmlDetach'>,
  playerInstance: string,
): Promise<void> {
  let cleanup: OoxmlPlayerCleanupResult;
  try {
    await engine.close();
    cleanup = { result: 'released' };
  } catch (cause) {
    cleanup = { result: 'failed', error: errorMessage(cause).slice(0, 2048) };
  }
  await transport.ooxmlDetach(playerInstance, cleanup);
}

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object') {
    const message = (error as { message?: unknown }).message;
    if (typeof message === 'string') return message;
    try {
      return JSON.stringify(error);
    } catch {
      return 'Неизвестная ошибка OOXML';
    }
  }
  return String(error);
}

export function isStaleObservationError(error: unknown): boolean {
  if (!error || typeof error !== 'object') return false;
  const code = (error as { code?: unknown }).code;
  return code === 'stale_identity' || code === 'cancelled' || code === 'runtime_stopped';
}

function isBusyError(error: unknown): boolean {
  return Boolean(error && typeof error === 'object' && (error as { code?: unknown }).code === 'busy');
}

export function isCancellation(error: unknown): boolean {
  return error instanceof Error && error.name === 'CancelledError';
}
