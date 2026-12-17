import { useState, useEffect, useRef, useLayoutEffect, lazy, Suspense } from 'react';
import { usePreviewResource } from './usePreviewResource';
import { previewResourceKey } from './preview';
import { Button, client, Icon, Slider, tr, useUI } from './common';
import type { Material } from './types';
import type { Commands } from './commands';

const OoxmlPlayer = lazy(() =>
  import('./players/ooxml/OoxmlPlayer').then((module) => ({ default: module.OoxmlPlayer })),
);

// Only mounted tiles own URLs. Removing a queued tile cancels its job.
const queue = new Set<() => Promise<void>>();
let running = 0;
function pump() {
  while (running < 3 && queue.size) {
    const task = queue.values().next().value!;
    queue.delete(task);
    running++;
    void task().finally(() => {
      running--;
      pump();
    });
  }
}
function Tile({
  id,
  sha,
  page,
  mode = 'thumb',
}: {
  id: string;
  sha: string;
  page: number;
  mode?: 'thumb' | 'pdf' | 'video';
}) {
  const [url, set] = useState(''),
    [failed, fail] = useState(false),
    [retry, reload] = useState(0);
  useEffect(() => {
    let alive = true,
      blob = '',
      attempt = 0,
      timer: number | undefined;
    async function task() {
      try {
        const bytes = await client.thumbnailBytes(id, sha, page, mode === 'pdf');
        if (alive) {
          blob = URL.createObjectURL(new Blob([bytes]));
          set(blob);
        }
      } catch {
        if (alive) {
          if (++attempt < (mode === 'video' ? 16 : 4))
            timer = window.setTimeout(
              () => {
                queue.add(task);
                pump();
              },
              Math.min(2000, attempt * 850),
            );
          else fail(true);
        }
      }
    }
    queue.add(task);
    pump();
    return () => {
      alive = false;
      clearTimeout(timer);
      queue.delete(task);
      if (blob) URL.revokeObjectURL(blob);
    };
  }, [id, sha, page, retry, mode]);
  return failed ? (
    <span
      className="bad"
      title="Повторить загрузку"
      onClick={(e) => {
        e.stopPropagation();
        fail(false);
        set('');
        reload(retry + 1);
      }}
    >
      ↻{' '}
      {mode === 'pdf'
        ? 'Повторить загрузку страницы'
        : mode === 'video'
          ? 'Повторить загрузку кадра'
          : 'Нет эскиза'}
    </span>
  ) : url ? (
    <img src={url} alt={'Страница ' + page} onError={() => fail(true)} />
  ) : (
    <>{mode === 'pdf' ? 'Загрузка страницы…' : mode === 'video' ? 'Подготовка кадра…' : '…'}</>
  );
}
function Strip({
  m,
  page,
  total,
  go,
  enabled,
}: {
  m: Material;
  page: number;
  total: number;
  go: (n: number) => void;
  enabled: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [range, update] = useState([0, 0]);
  useLayoutEffect(() => {
    const el = ref.current!;
    function measure() {
      if (!el.clientWidth) return;
      const start = Math.max(0, Math.floor(el.scrollLeft / 112) - 1);
      update([start, Math.min(total, start + Math.ceil(el.clientWidth / 112) + 3)]);
    }
    function reveal() {
      if (el.clientWidth) {
        el.scrollLeft = (page - 0.5) * 112 - el.clientWidth / 2;
        measure();
      }
    }
    const obs = new ResizeObserver(reveal);
    obs.observe(el);
    reveal();
    el.addEventListener('scroll', measure);
    return () => {
      obs.disconnect();
      el.removeEventListener('scroll', measure);
    };
  }, [page, total]);
  return (
    <div
      ref={ref}
      className="strip"
      onWheel={(e) => {
        if (!e.shiftKey) e.currentTarget.scrollLeft += e.deltaY;
      }}
    >
      <div style={{ width: 112 * total, paddingLeft: range[0] * 112 }}>
        {Array.from({ length: range[1] - range[0] }, (_, i) => {
          const n = range[0] + i + 1;
          return (
            <button
              key={n}
              disabled={!enabled}
              title={enabled ? 'Перейти к ' + n : 'Переход недоступен'}
              aria-current={page === n}
              onClick={() => go(n)}
            >
              <Tile id={m.id} sha={m.sha256!} page={n} />
              <b>{n}</b>
            </button>
          );
        })}
      </div>
    </div>
  );
}
function NativeVideoSurface({ active }: { active: boolean }) {
  const { s, report } = useUI();
  const ref = useRef<HTMLDivElement>(null);
  const [surfaceId] = useState(() => {
    const bytes = new Uint32Array(2);
    crypto.getRandomValues(bytes);
    return `video-${bytes[0].toString(16)}-${bytes[1].toString(16)}`;
  });
  const p = s.playback;
  useEffect(() => {
    if (p.engine !== 'video' || p.phase === 'idle' || p.engine_generation === '0') return;
    const element = ref.current;
    if (!element) return;
    let disposed = false;
    let frame: number | undefined;
    let pending = Promise.resolve();
    const publish = (visible: boolean) => {
      const rect = element.getBoundingClientRect();
      const request = {
        surfaceId,
        generation: p.engine_generation,
        groupId: p.group_id,
        materialSha256: p.material_sha256,
        bounds: {
          x: rect.left,
          y: rect.top,
          width: rect.width,
          height: rect.height,
          scale: window.devicePixelRatio || 1,
        },
        visible,
      };
      pending = pending
        .then(() => client.updateVideoSurface(request))
        .catch(() => {
          if (!disposed && visible) report('Не удалось разместить встроенное видео');
        });
    };
    const schedule = () => {
      if (frame !== undefined) cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        frame = undefined;
        publish(active && p.phase !== 'closing');
      });
    };
    const observer = new ResizeObserver(schedule);
    observer.observe(element);
    window.addEventListener('resize', schedule);
    schedule();
    return () => {
      disposed = true;
      observer.disconnect();
      window.removeEventListener('resize', schedule);
      if (frame !== undefined) cancelAnimationFrame(frame);
      pending = pending
        .then(() =>
          client.updateVideoSurface({
            surfaceId,
            generation: p.engine_generation,
            groupId: p.group_id,
            materialSha256: p.material_sha256,
            bounds: { x: 0, y: 0, width: 0, height: 0, scale: 1 },
            visible: false,
          }),
        )
        .catch(() => {});
    };
  }, [active, p.engine, p.engine_generation, p.group_id, p.material_sha256, p.phase, surfaceId]);
  return (
    <div ref={ref} className="native-video-surface" aria-label="Встроенное видео">
      {!p.video && <span>Подготовка видео…</span>}
    </div>
  );
}

function Video() {
  const { s, send } = useUI(),
    v = s.playback.video;
  const [waiting, wait] = useState<number>(),
    [missed, miss] = useState(false);
  useEffect(() => {
    if (waiting === undefined) return;
    const id = setTimeout(() => {
      wait(undefined);
      miss(true);
    }, 6000);
    return () => clearTimeout(id);
  }, [waiting]);
  useEffect(() => {
    if (v && waiting !== undefined && Math.abs(v.position_seconds - waiting) < 1) wait(undefined);
  }, [v, waiting]);
  const control = (control: Commands['video_control']['control']) =>
    send('video_control', { agent_id: null, control });
  return (
    <div className="block">
      <div className="row wrap">
        {(['start', 'pause', 'resume', 'stop', 'restart'] as const).map((cmd, i) => (
          <button key={cmd} onClick={() => control(cmd)}>
            {['▶︎ Пуск', 'Ⅱ Пауза', 'Продолжить', '■ Стоп', '↻ Сначала'][i]}
          </button>
        ))}
        {[true, false].map((muted) => (
          <button key={String(muted)} onClick={() => control({ set_muted: { muted } })}>
            {muted ? 'Без звука' : 'Со звуком'}
          </button>
        ))}
      </div>
      <div className="row wrap">
        <small>
          {v
            ? 'Видео · ' +
              (v.playing ? 'Играет' : v.stopped ? 'Стоп' : 'Пауза') +
              (v.muted ? ' · Без звука' : '')
            : 'Нет локальной телеметрии'}{' '}
          {waiting !== undefined
            ? ' · Ожидание позиции'
            : missed
              ? ' · Позиция не подтверждена'
              : !v?.seek_available
                ? ' · Перемотка недоступна'
                : ''}
        </small>
        {v && (
          <Slider
            label="Перемотка видео"
            enabled={v.seek_available}
            max={v.duration_seconds}
            value={v.position_seconds}
            apply={(seconds) => {
              miss(false);
              wait(seconds);
              void control({ seek: { seconds } }).then((ok) => {
                if (!ok) wait(undefined);
              });
            }}
          />
        )}
      </div>
    </div>
  );
}
export function Preview({ active, m, live }: { active: boolean; m?: Material; live: boolean }) {
  const { s, send, report } = useUI(),
    p = s.preview,
    nav = s.navigation,
    g = s.active_show;
  const [zoom, Z] = useState(1),
    [offset, move] = useState([0, 0]),
    [browse, set] = useState(() =>
      !live && m && p.target_material_id === m.id ? (p.page ?? 1) : 1,
    ),
    [retry, reload] = useState(0);
  const drag = useRef<number[]>([]);
  const numericBuffer = useRef('');
  const [numericInput, setNumericInput] = useState('');
  const clearNumericInput = () => {
    numericBuffer.current = '';
    setNumericInput('');
  };
  const video = m?.kind === 'video',
    slides = m?.kind === 'powerpoint' || m?.kind === 'pdf',
    ooxml = live && m?.kind === 'powerpoint' && /\.(pptx|ppsx)$/i.test(m.name);
  const total = Math.max(
    1,
    m?.pages || 0,
    live ? g?.total_slides || 0 : 0,
    p.thumbnails.find((t) => t.material_id === m?.id)?.expected_pages || 0,
  );
  const page = live
    ? (s.playback.observed?.slide ??
      (p.target_material_id === m?.id ? p.page : undefined) ??
      1)
    : Math.min(
        m && p.target_material_id === m.id ? (p.page ?? browse) : browse,
        total,
      );
  const stoppedVideo = video && live && s.playback.video?.stopped === true;
  const resource =
    m &&
    !video &&
    !ooxml &&
    p.target_material_id === m.id &&
    p.resource?.material_sha256 === m.sha256 &&
    (!slides || (p.resource?.page ?? 1) === page)
      ? (p.resource ?? null)
      : null;
  const preview = usePreviewResource(client, resource);
  const valid = resource && preview.key === previewResourceKey(resource);
  const canGo = !!slides && (!live || nav.go_to.available);
  const syncResults = Object.values(g?.restore_results ?? {});
  const syncResult = syncResults.find((result) => result.outcome === 'in_progress')
    ?? syncResults.find((result) => ['unconfirmed', 'impossible', 'unavailable'].includes(result.outcome))
    ?? syncResults.find((result) => result.outcome === 'restored')
    ?? syncResults[0];
  const syncText = syncResult?.outcome === 'in_progress'
    ? 'Синхронизация…'
    : syncResult?.outcome === 'restored'
      ? 'Синхронизировано'
      : syncResult?.outcome === 'already_healthy'
        ? 'Уже синхронизировано'
        : syncResult
          ? 'Фаза не подтверждена'
          : '';
  function go(n: number) {
    if (!Number.isInteger(n) || n < 1 || n > total) {
      report(`Недопустимый номер ${Number.isFinite(n) ? n : ''}: доступно 1–${total}`);
      return;
    }
    if (!canGo) {
      report(tr(nav.go_to.reason || 'operation_pending'));
      return;
    }
    if (live) void send('go_to_slide', { slide: n });
    else set(n);
  }
  function step(next: boolean) {
    if (live) {
      if (next ? nav.next.available : nav.previous.available) void send(next ? 'next' : 'previous');
    } else go(page + (next ? 1 : -1));
  }
  useEffect(() => {
    if (live || !m?.sha256 || (!slides && m.kind !== 'image')) return;
    if (p.selected_material_id !== m.id || p.target_material_id !== m.id || p.page !== page) {
      void send('select_preview_material', {
        material_id: m.id,
        slide: slides ? page : 1,
      });
    }
  }, [live, m?.id, m?.sha256, m?.kind, slides, page, p.selected_material_id, p.target_material_id, p.page, send]);
  useEffect(() => {
    clearNumericInput();
    if (!active) return;
    window.addEventListener('blur', clearNumericInput);
    return () => window.removeEventListener('blur', clearNumericInput);
  }, [active, live, m?.id]);
  useEffect(() => {
    if (!active || (!slides && !video)) return;
    function key(e: KeyboardEvent) {
      if (
        e.defaultPrevented ||
        e.ctrlKey ||
        e.altKey ||
        e.metaKey ||
        e.isComposing ||
        (e.target as HTMLElement)?.closest('input,textarea,select,[contenteditable],dialog')
      )
        return;
      if (slides && /^[0-9]$/.test(e.key)) {
        e.preventDefault();
        if (numericBuffer.current.length < 9) {
          numericBuffer.current += e.key;
          setNumericInput(numericBuffer.current);
        }
        return;
      }
      if (slides && e.key === 'Backspace' && numericBuffer.current) {
        e.preventDefault();
        numericBuffer.current = numericBuffer.current.slice(0, -1);
        setNumericInput(numericBuffer.current);
        return;
      }
      if (slides && e.key === 'Escape' && numericBuffer.current) {
        e.preventDefault();
        clearNumericInput();
        return;
      }
      if (slides && (e.key === 'Enter' || e.code === 'NumpadEnter') && numericBuffer.current) {
        e.preventDefault();
        const target = Number(numericBuffer.current);
        clearNumericInput();
        if (!e.repeat) go(target);
        return;
      }
      if (slides && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        e.preventDefault();
        step(e.key === 'ArrowRight');
      } else if (slides && live && e.code === 'Space') {
        e.preventDefault();
        if (!e.repeat && nav.next.available) step(true);
      } else if (
        live &&
        video &&
        s.playback.video?.seek_available &&
        (e.key === 'ArrowRight' || e.key === 'ArrowLeft')
      ) {
        e.preventDefault();
        if (!e.repeat) {
          const position = s.playback.video.position_seconds;
          void send('video_control', {
            agent_id: null,
            control: {
              seek: {
                seconds: Math.max(
                  0,
                  Math.min(
                    s.playback.video.duration_seconds,
                    position + (e.key === 'ArrowRight' ? 10 : -10),
                  ),
                ),
              },
            },
          });
        }
      }
      if (e.code === 'Space' && live && video && s.playback.video) {
        e.preventDefault();
        if (!e.repeat)
          void send('video_control', {
            agent_id: null,
            control: s.playback.video.playing
              ? 'pause'
              : s.playback.video.stopped
                ? 'start'
                : 'resume',
          });
      }
    }
    window.addEventListener('keydown', key, true);
    return () => window.removeEventListener('keydown', key, true);
  });
  function scale(n: number) {
    Z(Math.min(4, Math.max(1, n)));
    if (n <= 1) move([0, 0]);
  }
  const error = p.error || preview.error;
  return (
    <article className="center">
      <div className="row block">
        <strong className="grow cut" title={m?.name}>
          {m?.name || g?.material_name || 'Предпросмотр'}
        </strong>
        <small>
          {tr(m?.kind)} ·{' '}
          {live
            ? g
              ? g.closing
                ? 'Закрытие'
                : g.restoring
                  ? 'Восстановление'
                  : 'Группа · ожиданий ' + g.pending_confirmations
              : 'Проигрыватель · ' + tr(s.playback.phase)
            : 'Просмотр'}
          {video && !live ? ' · Миниатюра' : m?.kind === 'powerpoint' && !ooxml ? ' · Статика' : ''}
        </small>
      </div>
      <div
        className="canvas"
        style={{ cursor: zoom > 1 ? 'grab' : 'default' }}
        onPointerDown={(e) => {
          if (zoom > 1) {
            drag.current = [e.clientX - offset[0], e.clientY - offset[1]];
            e.currentTarget.setPointerCapture(e.pointerId);
          }
        }}
        onPointerMove={(e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId) && drag.current.length)
            move([e.clientX - drag.current[0], e.clientY - drag.current[1]]);
        }}
      >
        <div
          style={{
            transform: 'translate(' + offset[0] + 'px,' + offset[1] + 'px) scale(' + zoom + ')',
          }}
        >
          {ooxml ? (
            <Suspense fallback={<span>Загрузка OOXML Player…</span>}>
              <OoxmlPlayer
                playback={s.playback}
                runtimeInstanceId={s.runtime_instance_id}
                active={active}
                onNext={() => step(true)}
                agents={s.participation.agents}
              />
            </Suspense>
          ) : video && live && !stoppedVideo ? (
            <NativeVideoSurface active={active} />
          ) : resource && valid && preview.url ? (
            <img
              draggable={false}
              src={preview.url}
              alt="Текущий слайд"
              onLoad={() => void client.presentPreview(resource).catch(() => {})}
            />
          ) : (!resource || preview.error) &&
            m?.sha256 &&
            (slides || video || m.kind === 'image') ? (
            <Tile
              key={page + '-' + retry}
              id={m.id}
              sha={m.sha256}
              page={video ? 1 : page}
              mode={video ? 'video' : m.kind === 'pdf' ? 'pdf' : 'thumb'}
            />
          ) : m ? (
            'Загрузка превью…'
          ) : (
            'Выберите материал слева'
          )}
        </div>
      </div>
      {!video && !ooxml && m?.kind !== 'pdf' && (error || preview.loading || (m && !resource)) && (
        <small className="cut" title={error || ''}>
          {error
            ? 'Ошибка полного превью'
            : resource
              ? 'Подготовка полного превью…'
              : 'Эскиз · подготовка полного превью…'}{' '}
          {error && (
            <button
              onClick={() => {
                reload(retry + 1);
                preview.reload();
              }}
            >
              Повторить
            </button>
          )}
        </small>
      )}
      <div className="row controls wrap">
        {!(video && live) && <div className="row tight">
          <button onClick={() => scale(zoom - 0.25)}>−</button>
          <button title="Сбросить" onClick={() => scale(1)}>
            {zoom * 100}%
          </button>
          <button onClick={() => scale(zoom + 0.25)}>+</button>
          {['←', '↑', '↓', '→'].map((x, i) => (
            <Button
              key={x}
              title="Перемещение при увеличении"
              ready={zoom > 1}
              action={() => move([offset[0] + [-40, 0, 0, 40][i], offset[1] + [0, -40, 40, 0][i]])}
            >
              {x}
            </Button>
          ))}
          <button onClick={() => scale(1)}>Вписать</button>
        </div>}
        {slides && (
          <div className="row nav">
            <Button title="Назад" ready={live ? nav.previous : page > 1} action={() => step(false)}>
              ←
            </Button>
            <input
              key={page}
              aria-label="Страница"
              type="number"
              disabled={!canGo}
              min="1"
              max={total}
              defaultValue={page}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  go(e.currentTarget.valueAsNumber);
                  e.currentTarget.blur();
                }
              }}
              onBlur={(e) => (e.currentTarget.value = String(page))}
            />{' '}
            / {total}
            {numericInput && <small role="status" aria-label="Набираемый номер">→ {numericInput}</small>}
            <Button title="Далее" ready={live ? nav.next : page < total} action={() => step(true)}>
              →
            </Button>
            {ooxml && (
              <>
                <Button
                  title="Синхронизировать показ с Operator"
                  ready={s.readiness.can_synchronize}
                  action={() => send('synchronize')}
                >
                  <Icon name="sync" />
                  <span>Синхронизировать</span>
                </Button>
                {syncResult && (
                  <small
                    className={syncResult.outcome === 'in_progress' ? 'muted' : syncResult.outcome === 'restored' || syncResult.outcome === 'already_healthy' ? 'ok' : 'warn'}
                    title={syncResult.detail}
                  >
                    {syncText}
                  </small>
                )}
              </>
            )}
          </div>
        )}
        {video && live && s.playback.video && (
          <div className="row nav" aria-label="Перемотка видео стрелками">
            <Button
              title="Назад на 10 секунд"
              ready={s.playback.video.seek_available && s.playback.video.position_seconds > 0}
              action={() =>
                send('video_control', {
                  agent_id: null,
                  control: {
                    seek: {
                      seconds: Math.max(0, s.playback.video!.position_seconds - 10),
                    },
                  },
                })
              }
            >
              ←
            </Button>
            <small>10 с</small>
            <Button
              title="Вперёд на 10 секунд"
              ready={s.playback.video.seek_available}
              action={() =>
                send('video_control', {
                  agent_id: null,
                  control: {
                    seek: {
                      seconds: Math.min(
                        s.playback.video!.duration_seconds,
                        s.playback.video!.position_seconds + 10,
                      ),
                    },
                  },
                })
              }
            >
              →
            </Button>
          </div>
        )}
      </div>
      {video && live && <Video />}
      {slides && m.sha256 && (
        <Strip key={retry} m={m} page={page} total={total} enabled={canGo} go={go} />
      )}
    </article>
  );
}
