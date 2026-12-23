import { useEffect, useRef, useState } from 'react';
import { client } from '../../common';
import type { ApplicationClient } from '../../api';
import type { ParticipationAgent, PlaybackDto } from '../../types';

export type OoxmlPlayback = Pick<PlaybackDto,
  'material_id' | 'material_sha256' | 'engine_generation' | 'group_id' | 'authority_epoch' | 'phase'
>;

type OoxmlTransport = Pick<ApplicationClient,
  | 'ooxmlLifecycle'
  | 'ooxmlDetach'
  | 'ooxmlObserve'
  | 'ooxmlActivate'
  | 'ooxmlActivateTrigger'
  | 'ooxmlMediaControl'
  | 'ooxmlProbeRegions'
  | 'ooxmlAttach'
  | 'ooxmlPending'
  | 'ooxmlResourceBytes'
>;
import { OoxmlAdapter } from './adapter';
import { attachOoxmlPlayer, detachOoxmlAfterCleanup, errorMessage, isCancellation, isStaleObservationError, observationFor } from './lifecycle';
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
  agents = [],
  transport = client,
  controls = true,
}: {
  playback: OoxmlPlayback;
  runtimeInstanceId: string;
  active: boolean;
  onNext: () => void;
  agents?: ParticipationAgent[];
  transport?: OoxmlTransport;
  controls?: boolean;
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
  const [muteAgentId, setMuteAgentId] = useState('');
  const muteAgentRef = useRef('');

  muteAgentRef.current = muteAgentId;
  activeRef.current = active;
  closingRef.current = playback.phase === 'closing';
  nextRef.current = onNext;
  authorityRef.current = playback.authority_epoch;

  useEffect(() => {
    const engine = adapter.current;
    if (playback.phase === 'closing' && engine) {
      void engine.close().catch((cause) => setError(errorMessage(cause)));
    }
  }, [playback.phase]);

  useEffect(() => {
    if (!host.current || !playback.material_id) return;
    let alive = true;
    let closed = false;
    let isPresented = false;
    let session: OoxmlPlayerSession | null = null;
    let openPromise: Promise<void>;
    let cleanupPromise: Promise<void> | null = null;
    const mountStartedAt = performance.now();
    void transport.ooxmlLifecycle('mount', playback.engine_generation).catch(() => {});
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
    engine.onInteractiveRegion = (region) => {
      if (!activeRef.current || !isPresented || !session) return;
      const currentSession = session;
      const activationId = crypto.randomUUID();
      void (async () => {
        try {
          const activate = (confirmed: boolean) =>
            transport.ooxmlActivate({
              playerInstance: currentSession.player_instance,
              activationId,
              generation: identity.generation,
              groupId: identity.groupId,
              showId: currentSession.show_id,
              authorityEpoch: authorityRef.current,
              region,
              confirmed,
            });
          let result = await activate(false);
          if (result.status === 'confirmation_required') {
            if (result.external_kind !== 'http') {
              window.alert(externalWarning(result.external_kind, result.target));
              return;
            }
            const confirmed = window.confirm(
              `Открыть внешнюю ссылку в браузере?\n\n${result.target ?? ''}`,
            );
            if (!confirmed) return;
            result = await activate(true);
          }
          if (result.status === 'blocked') {
            window.alert(externalWarning(result.external_kind, result.target));
          }
        } catch (cause) {
          if (alive && !closed) setError(errorMessage(cause));
        }
      })();
    };
    engine.onInteractiveTrigger = (trigger) => {
      if (!activeRef.current || !isPresented || !session) return;
      const currentSession = session;
      void transport.ooxmlActivateTrigger({
        playerInstance: currentSession.player_instance,
        activationId: crypto.randomUUID(),
        generation: identity.generation,
        groupId: identity.groupId,
        showId: currentSession.show_id,
        authorityEpoch: authorityRef.current,
        trigger,
      }).catch((cause) => {
        if (alive && !closed) setError(errorMessage(cause));
      });
    };
    engine.onMediaInteraction = (media, control) => {
      if (!activeRef.current || !isPresented || !session) return;
      const currentSession = session;
      const scopedAgent = (control === 'mute' || control === 'unmute') ? muteAgentRef.current : '';
      const request: Promise<unknown> = scopedAgent
        ? client.embeddedMediaControl(media.id.slide_number, media.id.shape_id, control as 'mute' | 'unmute', scopedAgent)
        : transport.ooxmlMediaControl({
          playerInstance: currentSession.player_instance,
          activationId: crypto.randomUUID(),
          generation: identity.generation,
          groupId: identity.groupId,
          showId: currentSession.show_id,
          authorityEpoch: authorityRef.current,
          media: media.id,
          control,
        });
      void request.catch((cause) => {
        if (alive && !closed) setError(errorMessage(cause));
      });
    };
    engine.onProbeRegions = (regions) => {
      if (!session?.probe_hyperlinks) return;
      void transport.ooxmlProbeRegions(session.player_instance, regions).catch((cause) => {
        setError(`OOXML probe regions: ${errorMessage(cause)}`);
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
        trigger?: import('./types').TriggerIdentity;
        media?: import('./types').OoxmlMediaObservation;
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
        await transport.ooxmlObserve(observation);
      } catch (cause) {
        if (alive && !closed && !isStaleObservationError(cause)) {
          setError(errorMessage(cause));
        }
      }
    };
    const unsubscribe = engine.subscribe((mediaOnly) => {
      if (!alive) return;
      const current = engine.getState();
      setState(current);
      if (!mediaOnly && isPresented && !closed) {
        void report(current.animationRunning ? 'playing' : 'ready');
      }
    });
    const cleanup = (): Promise<void> => {
      if (cleanupPromise) return cleanupPromise;
      const playerInstance = session?.player_instance;
      if (!playerInstance) return Promise.resolve();
      cleanupPromise = detachOoxmlAfterCleanup(engine, transport, playerInstance).catch((cause) => {
        void transport.ooxmlLifecycle(
          `detach_failed:${errorMessage(cause).slice(0, 512)}`,
          identity.generation,
        ).catch(() => {});
      });
      return cleanupPromise;
    };

    const execute = async (operation: OoxmlPlayerOperation) => {
      if (!alive || closed || !session) return;
      session.authority_epoch = operation.authority_epoch ?? authorityRef.current;
      session.show_id = operation.show_id ?? session.show_id;
      if (operation.action === 'close') {
        try {
          await engine.close();
          closed = true;
          await report('closed', { effectId: operation.effect_id, outcome: 'completed' });
        } catch (cause) {
          closed = true;
          await report('failed', {
            effectId: operation.effect_id,
            outcome: 'failed',
            error: errorMessage(cause),
          });
        }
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
            trigger: operation.trigger,
            media: result.media,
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
        if (session) {
          session.authority_epoch = close.authority_epoch ?? authorityRef.current;
          session.show_id = close.show_id ?? session.show_id;
        }
        closed = true;
        try {
          await engine.close();
          await report('closed', { effectId: close.effect_id, outcome: 'completed' });
        } catch (cause) {
          await report('failed', {
            effectId: close.effect_id,
            outcome: 'failed',
            error: errorMessage(cause),
          });
        }
        return;
      }
      for (const operation of operations) await execute(operation);
    };

    const run = async () => {
      try {
        session = await attachOoxmlPlayer(transport, identity, () => alive && !closed);
        void transport.ooxmlLifecycle(`attached:${Math.round(performance.now() - mountStartedAt)}ms`, identity.generation).catch(() => {});
        if (!alive) {
          await cleanup();
          return;
        }
        openPromise = (async () => {
          await report('loading');
          const target = session!.operations.find((operation) => operation.action === 'open');
          const bytes = await loadOoxmlBytes(
            transport,
            runtimeInstanceId,
            session!.player_instance,
            playback,
          );
          void transport.ooxmlLifecycle(`resource:${Math.round(performance.now() - mountStartedAt)}ms`, identity.generation).catch(() => {});
          if (!alive || closed) throw new DOMException('PPTX closed', 'AbortError');
          await engine.open(
            bytes,
            target?.target_slide ?? session!.restore_slide,
            target?.target_click ?? session!.restore_click,
            session!.interactive_regions ?? [],
            session!.interactive_triggers ?? [],
            session!.embedded_media ?? [],
          );
          if (!alive || closed) {
            await engine.close();
            throw new DOMException('PPTX closed', 'AbortError');
          }
          isPresented = true;
          setPresented(true);
          void transport.ooxmlLifecycle(`first_frame:${Math.round(performance.now() - mountStartedAt)}ms`, identity.generation).catch(() => {});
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
            const operations = await transport.ooxmlPending(session.player_instance);
            await executeBatch(operations);
          } catch (cause) {
            if (alive && !closed && !isStaleObservationError(cause)) {
          setError(errorMessage(cause));
        }
          }
          if (alive && !closed) {
            await new Promise<void>((resolve) => window.setTimeout(resolve, 75));
          }
        }
      } catch (cause) {
        void transport.ooxmlLifecycle('run_failed', identity.generation).catch(() => {});
        void transport.ooxmlLifecycle(`error:${errorMessage(cause).slice(0, 512)}`, identity.generation).catch(() => {});
        if (alive && !closed && !isCancellation(cause)) {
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
      void transport.ooxmlLifecycle('cleanup', identity.generation).catch(() => {});
      alive = false;
      closed = true;
      unsubscribe();
      engine.onCanvasActivate = null;
      engine.onExternalLinkBlocked = null;
      engine.onInteractiveRegion = null;
      engine.onInteractiveTrigger = null;
      engine.onMediaInteraction = null;
      engine.onProbeRegions = null;
      void cleanup();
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
      data-ooxml-media-state={presented
        ? state?.media.map((media) => `${media.media.id.slide_id}:${media.media.id.shape_id}:${media.playing}:${media.positionMs}`).join('|')
        : undefined}
    >
      <div ref={host} className="ooxml-viewer-host" aria-label="PPTX проигрыватель" />
      {controls && active && presented && state && state.media.length > 0 && (
        <div className="ooxml-media-controls" aria-label="Управление встроенным медиа">
          {state.media.map((media) => (
            <div className="ooxml-media-control-row" key={`${media.media.id.slide_id}:${media.media.id.shape_id}:${media.media.id.relationship_id}`}>
              <span>
                {media.media.kind === 'video' ? 'Видео' : 'Аудио'} · {formatMediaTime(media.positionMs)}
                {media.durationMs !== undefined ? ` / ${formatMediaTime(media.durationMs)}` : ''}
              </span>
              <button type="button" onClick={() => adapter.current?.onMediaInteraction?.(media.media, media.playing ? 'pause' : 'resume')}>
                {media.playing ? 'Пауза' : media.positionMs > 0 ? 'Продолжить' : 'Воспроизвести'}
              </button>
              <button type="button" onClick={() => adapter.current?.onMediaInteraction?.(media.media, 'stop')}>
                Стоп
              </button>
              <button type="button" onClick={() => adapter.current?.onMediaInteraction?.(media.media, 'restart')}>
                С начала
              </button>
              <button type="button" onClick={() => {
                const selected = agents.find((agent) => agent.agent_id === muteAgentId);
                const muted = muteAgentId
                  ? selected?.embedded_muted_by_shape?.[String(media.media.id.shape_id)] === true
                  : media.muted;
                adapter.current?.onMediaInteraction?.(media.media, muted ? 'unmute' : 'mute');
              }}>
                {muteAgentId ? 'Mute / Unmute Agent' : media.muted ? 'Включить звук' : 'Выключить звук'}
              </button>
              {agents.some((agent) => agent.connected && agent.showing && agent.actual_display_mode === 'native' && agent.embedded_media_mute === true) && (
                <select aria-label="Область mute" value={muteAgentId} onChange={(event) => setMuteAgentId(event.target.value)}>
                  <option value="">Operator + Native group</option>
                  {agents.filter((agent) => agent.connected && agent.showing && agent.actual_display_mode === 'native' && agent.embedded_media_mute === true).map((agent) => (
                    <option key={agent.agent_id} value={agent.agent_id}>{agent.name}</option>
                  ))}
                </select>
              )}
            </div>
          ))}
        </div>
      )}
      {controls && !presented && !error && <span className="ooxml-status">Загрузка PPTX…</span>}
      {error && (
        <span className="ooxml-status bad" role="alert">
          {error}
        </span>
      )}
    </div>
  );
}

function formatMediaTime(milliseconds: number): string {
  const seconds = Math.max(0, Math.floor(milliseconds / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

function externalWarning(
  kind: import('./types').ExternalLinkKind | undefined,
  target: string | undefined,
): string {
  const classification = matchExternalKind(kind);
  return `${classification}\n\n${target ?? 'Цель не подтверждена'}\n\nОткрытие разрешено только для HTTP/HTTPS после явного подтверждения.`;
}

function matchExternalKind(kind: import('./types').ExternalLinkKind | undefined): string {
  switch (kind) {
    case 'local_file':
      return 'Ссылка указывает на локальный файл.';
    case 'network_path':
      return 'Ссылка указывает на сетевой путь.';
    case 'external_presentation':
      return 'Ссылка указывает на внешнюю презентацию.';
    default:
      return 'Такой тип внешней ссылки или действия не поддерживается.';
  }
}
