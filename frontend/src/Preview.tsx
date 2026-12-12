import { useState, useEffect, useRef, useLayoutEffect } from 'react';
import { usePreviewResource } from './usePreviewResource';
import { previewResourceKey } from './preview';
import { Button, client, Slider, tr, useUI } from './common';
import type { Material } from './types';
import type { Commands } from './commands';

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
function Tile({ id, sha, page }: { id: string; sha: string; page: number }) {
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
        const bytes = await client.thumbnailBytes(id, sha, page);
        if (alive) {
          blob = URL.createObjectURL(new Blob([bytes]));
          set(blob);
        }
      } catch {
        if (alive) {
          if (++attempt < 4)
            timer = window.setTimeout(() => {
              queue.add(task);
              pump();
            }, attempt * 850);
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
  }, [id, sha, page, retry]);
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
      ↻ Нет эскиза
    </span>
  ) : url ? (
    <img src={url} alt={'Страница ' + page} onError={() => fail(true)} />
  ) : (
    <>…</>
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
            ? 'Локально · ' +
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
  const { s, send } = useUI(),
    p = s.preview,
    nav = s.navigation,
    g = s.active_show;
  const [zoom, Z] = useState(1),
    [offset, move] = useState([0, 0]),
    [browse, set] = useState(1),
    [retry, reload] = useState(0);
  const drag = useRef<number[]>([]);
  const video = m?.kind === 'video',
    slides = m?.kind === 'powerpoint' || m?.kind === 'pdf';
  const total = Math.max(
    1,
    m?.pages || 0,
    live ? g?.total_slides || 0 : 0,
    p.thumbnails.find((t) => t.material_id === m?.id)?.expected_pages || 0,
  );
  const page = live
    ? ((p.target_material_id === m?.id ? p.page : undefined) ??
      g?.target.slide ??
      s.playback.observed?.slide ??
      1)
    : Math.min(browse, total);
  const resource =
    m &&
    p.target_material_id === m.id &&
    p.resource?.material_sha256 === m.sha256 &&
    (!slides || (p.resource?.page ?? 1) === page)
      ? (p.resource ?? null)
      : null;
  const preview = usePreviewResource(client, resource);
  const valid = resource && preview.key === previewResourceKey(resource);
  const canGo = !!slides && (!live || nav.go_to.available);
  function go(n: number) {
    if (!canGo || !Number.isInteger(n) || n < 1 || n > total) return;
    if (live) void send('go_to_slide', { slide: n });
    else set(n);
  }
  function step(next: boolean) {
    if (live) {
      if (next ? nav.next.available : nav.previous.available) void send(next ? 'next' : 'previous');
    } else go(page + (next ? 1 : -1));
  }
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
      if (slides && (e.key === 'ArrowRight' || e.key === 'ArrowLeft')) {
        e.preventDefault();
        step(e.key === 'ArrowRight');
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
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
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
              : 'Локально · ' + tr(s.playback.phase)
            : 'Просмотр'}
          {video ? ' · Миниатюра' : m?.kind === 'powerpoint' ? ' · Статика' : ''}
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
          {valid && preview.url ? (
            <img draggable={false} src={preview.url} alt="Текущий слайд" />
          ) : (!resource || preview.error) &&
            m?.sha256 &&
            (slides || video || m.kind === 'image') ? (
            <Tile key={page + '-' + retry} id={m.id} sha={m.sha256} page={page} />
          ) : m ? (
            'Загрузка превью…'
          ) : (
            'Выберите материал слева'
          )}
        </div>
      </div>
      {(error || (m && !resource)) && (
        <small className="cut" title={error || ''}>
          {error ? 'Ошибка превью' : 'Эскиз · полное превью недоступно'}{' '}
          <button
            onClick={() => {
              reload(retry + 1);
              preview.reload();
            }}
          >
            Обновить
          </button>
        </small>
      )}
      <div className="row controls wrap">
        <div className="row tight">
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
        </div>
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
            <Button title="Далее" ready={live ? nav.next : page < total} action={() => step(true)}>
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
