import { useEffect, useRef, useState } from 'react';
import { client } from '../../common';
import type { PlaybackDto } from '../../types';
import { OoxmlAdapter } from './adapter';
import { errorMessage, isCancellation, isStaleObservationError, observationFor } from './lifecycle';
import { performOoxmlOperation } from './navigation';
import { loadOoxmlBytes } from './resources';
import type {
  AdapterState,
  OoxmlOperationOutcome,
  OoxmlPlayerOperation,
  OoxmlPlayerPhase,
  OoxmlPlayerSession,
} from './types';

export function OoxmlPlayer({
  playback,
  runtimeInstanceId,
  active,
  onNext,
}: {
  playback: PlaybackDto;
  runtimeInstanceId: string;
  active: boolean;
  onNext: () => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const adapter = useRef<OoxmlAdapter | null>(null);
  const activeRef = useRef(active);
  const closingRef = useRef(false);
  const nextRef = useRef(onNext);
  const authorityRef = useRef(playback.authority_epoch);
  const [error, setError] = useState('');
  const [state, setState] = useState<AdapterState | null>(null);
  const [presented, setPresented] = useState(false);

  activeRef.current = active;
  closingRef.current = playback.phase === 'closing';
  nextRef.current = onNext;
  authorityRef.current = playback.authority_epoch;

  useEffect(() => {
    if (playback.phase === 'closing') void adapter.current?.close();
  }, [playback.phase]);

  useEffect(() => {
    if (!host.current || !playback.material_id) return;
    let alive = true;
    let closed = false;
    let isPresented = false;
    let session: OoxmlPlayerSession | null = null;
    let openPromise: Promise<void>;
    const engine = new OoxmlAdapter();
    adapter.current = engine;
    engine.bind(host.current);
    engine.onCanvasActivate = () => {
      if (activeRef.current && isPresented) nextRef.current();
    };
    engine.onExternalLinkBlocked = () => {
      void report(engine.getState().animationRunning ? 'playing' : 'ready', {
        outcome: 'completed',
        error: 'external hyperlink blocked',
      });
    };
    const identity = {
      materialId: playback.material_id,
      materialSha256: playback.material_sha256,
      generation: playback.engine_generation,
      groupId: playback.group_id,
    };
    setError('');
    setPresented(false);
    setState(engine.getState());

    const report = async (
      phase: OoxmlPlayerPhase,
      operation?: {
        effectId?: string;
        outcome: OoxmlOperationOutcome;
        navigation?: import('./types').SemanticNavigationObservation;
        error?: string;
      },
    ) => {
      if (!alive || !session) return;
      const observation = observationFor(
        runtimeInstanceId,
        session,
        identity,
        engine.getState(),
        phase,
        operation,
      );
      if (!operation) observation.authority_epoch = authorityRef.current;
      try {
        await client.ooxmlObserve(observation);
      } catch (cause) {
        if (alive && !closed && !(closingRef.current && isStaleObservationError(cause))) {
          setError(errorMessage(cause));
        }
      }
    };
    const unsubscribe = engine.subscribe(() => {
      if (!alive) return;
      const current = engine.getState();
      setState(current);
      if (isPresented && !closed) {
        void report(current.animationRunning ? 'playing' : 'ready');
      }
    });

    const execute = async (operation: OoxmlPlayerOperation) => {
      if (!alive || closed || !session) return;
      session.authority_epoch = operation.authority_epoch ?? authorityRef.current;
      if (operation.action === 'close') {
        await engine.close();
        closed = true;
        await report('closed', { effectId: operation.effect_id, outcome: 'completed' });
        return;
      }
      try {
        await openPromise;
        if (!alive || closed) return;
        const result = await performOoxmlOperation(engine, operation);
        if (operation.action === 'rebind' && result.outcome === 'completed') {
          await report('ready', {
            effectId: operation.effect_id,
            outcome: result.outcome,
            navigation: result.navigation,
            error: result.error,
          });
          identity.groupId = operation.group_id;
        } else {
          await report(engine.getState().animationRunning ? 'playing' : 'ready', {
            effectId: operation.effect_id,
            outcome: result.outcome,
            navigation: result.navigation,
            error: result.error,
          });
        }
      } catch (cause) {
        const outcome: OoxmlOperationOutcome = isCancellation(cause) ? 'cancelled' : 'failed';
        await report(isCancellation(cause) ? 'closing' : 'failed', {
          effectId: operation.effect_id,
          outcome,
          error: errorMessage(cause),
        });
      }
    };

    const executeBatch = async (operations: OoxmlPlayerOperation[]) => {
      const close = operations.find((operation) => operation.action === 'close');
      if (close) {
        if (session) session.authority_epoch = close.authority_epoch ?? authorityRef.current;
        closed = true;
        await engine.close();
        await report('closed', { effectId: close.effect_id, outcome: 'completed' });
        return;
      }
      for (const operation of operations) await execute(operation);
    };

    const run = async () => {
      try {
        session = await client.ooxmlAttach({
          generation: identity.generation,
          groupId: identity.groupId,
          materialId: identity.materialId,
          materialSha256: identity.materialSha256,
        });
        if (!alive) {
          await client.ooxmlDetach(session.player_instance).catch(() => {});
          return;
        }
        openPromise = (async () => {
          await report('loading');
          const target = session!.operations.find((operation) => operation.action === 'open');
          const bytes = await loadOoxmlBytes(
            client,
            runtimeInstanceId,
            session!.player_instance,
            playback,
          );
          await engine.open(
            bytes,
            target?.target_slide ?? session!.restore_slide,
            target?.target_click ?? session!.restore_click,
          );
          if (!alive || closed) throw new DOMException('PPTX closed', 'AbortError');
          isPresented = true;
          setPresented(true);
          await report(engine.getState().animationRunning ? 'playing' : 'ready');
        })();
        void openPromise.catch(async (cause) => {
          if (alive && !closed && !isCancellation(cause)) {
            setError(errorMessage(cause));
            await report('failed', { outcome: 'failed', error: errorMessage(cause) });
          }
        });
        await executeBatch(session.operations);
        while (alive && !closed) {
          try {
            const operations = await client.ooxmlPending(session.player_instance);
            await executeBatch(operations);
          } catch (cause) {
            if (alive && !closed && !(closingRef.current && isStaleObservationError(cause))) {
          setError(errorMessage(cause));
        }
          }
          if (alive && !closed) {
            await new Promise<void>((resolve) => window.setTimeout(resolve, 75));
          }
        }
      } catch (cause) {
        if (alive && !isCancellation(cause)) {
          setError(errorMessage(cause));
          const open = session?.operations.find((operation) => operation.action === 'open');
          if (open) {
            await report('failed', {
              effectId: open.effect_id,
              outcome: 'failed',
              error: errorMessage(cause),
            });
          }
        }
      }
    };
    void run();

    return () => {
      alive = false;
      closed = true;
      unsubscribe();
      engine.onCanvasActivate = null;
      engine.onExternalLinkBlocked = null;
      const playerInstance = session?.player_instance;
      void engine.close().finally(() => {
        if (playerInstance) void client.ooxmlDetach(playerInstance).catch(() => {});
      });
      if (adapter.current === engine) adapter.current = null;
    };
  }, [playback.material_id, playback.material_sha256, playback.engine_generation, runtimeInstanceId]);

  return (
    <div
      className="ooxml-player"
      data-ooxml-player="true"
      data-ooxml-phase={error ? 'failed' : presented ? state?.phase : 'loading'}
      data-ooxml-slide={presented ? (state?.slideIndex ?? 0) + 1 : undefined}
      data-ooxml-step={presented ? state?.stepIndex : undefined}
    >
      <div ref={host} className="ooxml-viewer-host" aria-label="PPTX проигрыватель" />
      {!presented && !error && <span className="ooxml-status">Загрузка PPTX…</span>}
      {error && (
        <span className="ooxml-status bad" role="alert">
          {error}
        </span>
      )}
    </div>
  );
}
