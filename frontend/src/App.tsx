import { useEffect, useRef, useState } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { SnapshotStore } from './store';
import type { CommandReceipt, Snapshot } from './types';
import { isMaterialPanelDrop, partitionDroppedFiles, type DropRect } from './dragDrop';
import { client, Context, type DialogName, type Send, Icon, tr, usePref } from './common';
import { Presentations } from './Presentations';
import { Player, Vinteo } from './Media';
import { Dialogs } from './Dialogs';

const store = new SnapshotStore(client);
// Serialize IPC submissions so a burst of key presses preserves client_sequence.
// The next submit never waits for engine confirmation.
let submitted = Promise.resolve();
async function submitOrdered(action: () => Promise<CommandReceipt>) {
  const pending = submitted.then(action);
  submitted = pending.then(
    () => {},
    () => {},
  );
  let result = await pending;
  for (const delay of [35, 75, 150, 300, 600, 1200, 2400]) {
    if (!['queued', 'pending'].includes(result.status)) break;
    await new Promise((resolve) => setTimeout(resolve, delay));
    result = await client.commandResult(result.request_id);
  }
  return result;
}
const tabs = ['Презентации', 'Плеер', 'ВКС'];
export default function App() {
  const [s, set] = useState<Snapshot | null>(null),
    [error, fail] = useState(''),
    [notice, report] = useState(''),
    [receipt, record] = useState<CommandReceipt>();
  const [dropActive, setDropActive] = useState(false);
  const [dropRect, setDropRect] = useState<DropRect | null>(null);
  const dropTarget = useRef<HTMLElement | null>(null);
  const [theme, change] = usePref('dark', 0),
    [tab, select] = useState(0),
    [dialog, open] = useState<DialogName | null>(null);
  const request = useRef({ text: '', action: (): void => {} });
  const dropSend = useRef<Send | undefined>(undefined);
  const sequence = useRef(0);
  useEffect(() => {
    let alive = true,
      reported = false;
    const stop = store.onSnapshot((next) => {
      if (!alive) return;
      set(next);
      fail('');
      if (!reported) {
        reported = true;
        void Promise.all([client.version(), client.lifecycle()])
          .then(([api_version, l]) => {
            if (alive)
              return client.frontendReady({
                api_version,
                runtime_instance_id: next.runtime_instance_id,
                snapshot_revision: next.revision,
                lifecycle: l.lifecycle,
              });
          })
          .catch(() => {
            reported = false;
            if (alive) fail('Ошибка подтверждения запуска');
          });
      }
    });
    const off = store.onError(() => fail('Нет обновлений · состояние может быть устаревшим'));
    void store.start().catch(() => {});
    return () => {
      alive = false;
      stop();
      off();
      store.stop();
    };
  }, []);
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWebviewWindow()
      .onDragDropEvent((event) => {
        if (disposed) return;
        const payload = event.payload;
        if (payload.type === 'enter' || payload.type === 'over' || payload.type === 'drop') {
          const rect = dropTarget.current?.getBoundingClientRect() ?? null;
          const inside = isMaterialPanelDrop(payload.position, rect, window.devicePixelRatio);
          setDropActive(payload.type === 'drop' ? false : inside);
          setDropRect(payload.type === 'drop' ? null : inside ? rect : null);
          if (payload.type === 'drop') {
            const files = partitionDroppedFiles(payload.paths);
            if (files.materials.length) {
              void dropSend.current?.('add_materials', {
                files: files.materials.map((path) => ({ path })),
              });
            }
            if (files.audio.length) {
              void dropSend.current?.('audio_add', {
                tracks: files.audio.map((path) => ({ path })),
              });
            }
          }
        } else if (payload.type === 'leave') {
          setDropActive(false);
          setDropRect(null);
        }
      })
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch(() => {
        if (!disposed) report('Перетаскивание файлов недоступно');
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
  useEffect(() => {
    if (notice) {
      const id = setTimeout(() => report(''), 6500);
      return () => clearTimeout(id);
    }
  }, [notice, receipt]);
  if (!s) return <main className="boot">{error || 'Подключение к Presentator…'}</main>;
  async function run(action: () => Promise<CommandReceipt>, secret = false, command = 'command') {
    if (secret) report('Передача параметров Vinteo…');
    const id = ++sequence.current;
    try {
      const r = await submitOrdered(action);
      const ok = !r.error && ['accepted', 'dispatched'].includes(r.status);
      if (!ok || id === sequence.current) {
        if (!secret) record(r);
        report(
          ['queued', 'pending'].includes(r.status)
            ? 'Результат ещё не подтверждён'
            : secret && !ok
              ? 'Запрос Vinteo отклонён'
              : r.error?.message || tr(r.status),
        );
      }
      void store.refresh().catch(() => fail('Не удалось обновить состояние'));
      return ok;
    } catch (reason) {
      const detail = reason && typeof reason === 'object' && 'message' in reason
        ? String((reason as { message: unknown }).message)
        : String(reason);
      console.error(`[ApplicationApi] command=${command} runtime=${s?.runtime_instance_id ?? 'unknown'} transport_error=${detail}`);
      report(secret ? `Запрос Vinteo: ${detail}` : `Команда ${command}: ${detail}`);
      return false;
    }
  }
  const send: Send = (type, ...args) =>
    run(() => client.submit(args.length ? { type, params: args[0] } : { type }), false, type);
  dropSend.current = send;
  const confirm = (text: string, action: () => void) => {
    request.current = { text, action };
    open('Подтверждение');
  };
  const a = s.audio,
    v = s.vinteo,
    live = s.active_show || (s.playback.standalone && s.playback.phase !== 'idle');
  return (
    <Context.Provider
      value={{
        s,
        send,
        run,
        report,
        open,
        dark: !!theme,
        toggle: () => change(theme ? 0 : 1),
        confirm,
        receipt,
        dropTarget,
      }}
    >
      <main className={theme ? 'dark' : ''}>
        {dropActive && dropRect && (
          <div
            className="material-drop-overlay"
            role="status"
            aria-live="polite"
            style={{
              left: dropRect.left,
              top: dropRect.top,
              width: dropRect.width,
              height: dropRect.height,
            }}
          >
            <section>
              <strong>Материалы</strong>
              <span>Отпустите файлы для добавления</span>
            </section>
          </div>
        )}
        <header className="row">
          <strong className="brand">
            <i>▶︎</i> Presentator
          </strong>
          {tabs.map((name, i) => (
            <button className="tab" aria-pressed={tab === i} key={name} onClick={() => select(i)}>
              <Icon name={(['screen', 'music', 'camera'] as const)[i]} />
              {name}
            </button>
          ))}
          <div className="grow" />
          <small className="indicators">
            {live ? 'Показ · ' : ''}♫ {a.insert_id ? 'Фон ожидает' : tr(a.state)}{' '}
            {a.insert_id ? ' · Вставка ' + tr(a.insert_state) : ''}　ВКС ·{' '}
            {v.stale ? 'Нет свежих данных' : tr(v.call_state)}　Экраны ·{' '}
            {s.participation.agents.filter((x) => x.connected).length}
          </small>
          <button onClick={() => open('Настройки')}>
            <Icon name="settings" />
            Настройки
          </button>
        </header>
        <section hidden={tab !== 0}>
          <Presentations active={tab === 0 && !dialog} />
        </section>
        <section hidden={tab !== 1}>
          <Player />
        </section>
        <section hidden={tab !== 2}>
          <Vinteo />
        </section>
        <footer className="row">
          <button onClick={() => send('show_scene', { kind: 'background' })}>▧ Фон</button>
          <button onClick={() => open('Таймер')}>
            <Icon name="clock" />
            Таймер
          </button>
          <button onClick={() => send('show_scene', { kind: 'clock' })}>Часы</button>
          <button onClick={() => send('close_scene')}>Закрыть сцену</button>
          <small className="cut">
            {tr(s.scene.kind)} {s.scene.local_timer.running ? ' · Идёт отсчёт' : ''}{' '}
            {s.scene.pending ? ' · Ожидание' : ''}
            {s.scene.unconfirmed ? ' · Нет подтверждения' : ''}
            {s.scene.errors ? ' · Ошибка' : ''}
          </small>
          <span
            role="status"
            title={error || notice || s.scene.message}
            className={'grow cut ' + (error ? 'bad' : '')}
          >
            {error || notice || s.scene.message}
          </span>
          <button onClick={() => open('Диагностика')}>● {tr(s.lifecycle)} · Диагностика</button>
        </footer>
        {dialog && <Dialogs key={dialog} name={dialog} request={request.current} />}
      </main>
    </Context.Provider>
  );
}
