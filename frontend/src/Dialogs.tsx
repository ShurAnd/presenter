import { useEffect, useRef, useState } from 'react';
import { Button, client, type DialogName, tr, usePref, useUI } from './common';
import { Credentials, Volume } from './Media';
import { selected } from './Presentations';
import { RoleModeSettings } from './RoleModeSettings';
import { requestRoleSwitch } from './roleSwitch';

function Sync() {
  const { s, send, report } = useUI(),
    sync = s.sync,
    o = s.offline;
  const [parallel, P] = usePref('parallel', 2),
    [rate, R] = usePref('rate', 0);
  const limits = { max_parallel: parallel, rate_mbit: rate };
  const [ids, pick] = useState<string[]>([]),
    [orig, O] = useState(true),
    [raster, A] = useState(false);
  return (
    <>
      <b>Fleet · {s.fleet.server_running ? s.fleet.server_address : 'Остановлен'}</b>
      <div className="row wrap">
        <label>
          Потоки
          <select value={parallel} onChange={(e) => P(+e.target.value)}>
            {[1, 2, 3, 4].map((n) => (
              <option key={n}>{n}</option>
            ))}
          </select>
        </label>
        <label>
          Мбит/с (0 без лимита)
          <input
            type="number"
            min={0}
            value={rate}
            onChange={(e) => R(Math.max(0, Math.floor(+e.target.value)))}
          />
        </label>
        <button onClick={() => send('set_sync_limits', { limits })}>Применить</button>
      </div>
      <div className="row wrap">
        <button
          onClick={() =>
            s.fleet.server_running
              ? send('stop_fleet')
              : send('start_fleet', { input: { sync: limits } })
          }
        >
          {s.fleet.server_running ? 'Остановить' : 'Запустить'} Fleet
        </button>
        <button onClick={() => (sync.active ? send('stop_sync') : send('start_sync', { limits }))}>
          {sync.active ? 'Остановить' : 'Начать'} синхронизацию
        </button>
        <button onClick={() => send('retry_sync')}>Повторить</button>
      </div>
      <span>
        {tr(sync.lifecycle)} · Передач {sync.active_transfers} · Ошибок {sync.errors}
      </span>
      <span className="bad">{sync.last_error || s.fleet.server_error}</span>
      <b>Экспорт .presentatorpack</b>
      <div className="scroll export">
        {s.materials.items.map((m) => (
          <label key={m.id}>
            <input
              type="checkbox"
              checked={ids.includes(m.id)}
              onChange={(e) =>
                pick(e.target.checked ? [...ids, m.id] : ids.filter((id) => id !== m.id))
              }
            />
            {m.name}
          </label>
        ))}
      </div>
      <div className="row wrap">
        <button onClick={() => pick(s.materials.items.map((m) => m.id))}>Все</button>
        <label>
          <input type="checkbox" checked={orig} onChange={() => O(!orig)} />
          Оригиналы
        </label>
        <label>
          <input type="checkbox" checked={raster} onChange={() => A(!raster)} />
          Raster
        </label>
        <Button
          ready={!!ids.length && (orig || raster)}
          action={async () => {
            try {
              const destination = await client.pickSavePath('event.presentatorpack');
              if (destination)
                void send('offline_export', {
                  destination,
                  material_ids: ids,
                  include_original: orig,
                  include_raster: raster,
                });
            } catch {
              report('Ошибка выбора пути');
            }
          }}
        >
          Экспорт
        </Button>
        <button onClick={() => send('cancel_offline_export', { generation: o.generation })}>
          Отменить экспорт
        </button>
      </div>
      <span>
        {tr(o.state)} {o.error || o.warnings.join(' ')}{' '}
        {o.progress && o.progress.done + ' / ' + o.progress.total + ' · ' + o.progress.message}
      </span>
    </>
  );
}
function MaterialDialog() {
  const { s, send, confirm } = useUI(),
    m = selected(s);
  const [name, set] = useState(m?.name || '');
  if (!m) return null;
  const material_id = m.id;
  return (
    <>
      <div className="row">
        <input className="grow" value={name} onChange={(e) => set(e.target.value)} />
        <button onClick={() => send('rename_material', { material_id, name })}>
          Переименовать
        </button>
      </div>
      <span>
        {tr(m.status)} · {tr(m.transfer.status)} {m.transfer.progress}% {m.transfer.error}
      </span>
      {Object.entries(m.agents).map(([id, a]) => (
        <small key={id}>
          {s.fleet.agents.find((f) => f.agent_id === id)?.name || id} · {tr(a.state)} {a.error}
        </small>
      ))}
      <div className="row wrap">
        <button onClick={() => send('prepare_material', { material_id })}>Подготовить</button>
        <button onClick={() => send('retry_material_preparation', { material_id })}>
          Повторить
        </button>
        <button onClick={() => send('cancel_material_preparation', { material_id })}>
          Отменить подготовку
        </button>
      </div>
      {m.kind === 'powerpoint' && (
        <div className="row wrap">
          <span>
            Raster · {m.raster_ready ? 'Готово' : 'Не готово'} · {m.raster_slides}
          </span>
          <button onClick={() => send('prepare_raster', { material_id })}>
            Подготовить Raster
          </button>
          <button onClick={() => send('cancel_raster_preparation')}>Отменить Raster</button>
        </div>
      )}
      {m.kind === 'video' && (
        <label>
          <input
            type="checkbox"
            checked={m.repeat}
            onChange={() => send('set_material_repeat', { material_id, repeat: !m.repeat })}
          />
          Повторять
        </label>
      )}
      <button
        className="danger"
        onClick={() =>
          confirm('Удалить из мероприятия ' + m.name + '?', () =>
            send('remove_material', { material_id }),
          )
        }
      >
        Удалить
      </button>
    </>
  );
}
function Timer() {
  const { s, send } = useUI(),
    t = s.scene.local_timer;
  const [seconds, set] = useState(t.total_seconds || 60),
    [countdown, C] = useState(t.countdown);
  return (
    <>
      <span>
        Локально · {t.running ? 'Идёт отсчёт' : 'Остановлен'} ·{' '}
        {String(BigInt(t.countdown ? t.remaining_ms : t.elapsed_ms) / 1000n)} с
      </span>
      <label>
        Время, с
        <input type="number" min="1" value={seconds} onChange={(e) => set(+e.target.value)} />
      </label>
      <label>
        <input type="checkbox" checked={countdown} onChange={() => C(!countdown)} />
        Обратный отсчёт
      </label>
      <div className="row wrap">
        <Button
          ready={seconds > 0 && Number.isInteger(seconds)}
          action={() => send('set_timer', { seconds, countdown })}
        >
          Применить
        </Button>
        <button onClick={() => send('show_scene', { kind: 'timer' })}>Показать таймер</button>
        <button className="primary" onClick={() => send('run_timer', { run: !t.running })}>
          {t.running ? 'Пауза' : 'Старт'}
        </button>
        <button onClick={() => send('reset_timer')}>Сброс</button>
      </div>
    </>
  );
}
function EventDialog() {
  const { s, send, report, confirm } = useUI();
  async function file(save: boolean) {
    try {
      const path = save
        ? await client.pickSavePath('event.json')
        : (await client.pickMaterialFiles('event'))[0];
      if (path) {
        if (save) void send('save_event_as', { path });
        else void send('open_event', { path, fallback_path: null });
      }
    } catch {
      report('Не удалось выбрать файл');
    }
  }
  return (
    <>
      <b>
        {s.event.name} · {tr(s.event.state)}
      </b>
      <span>{s.event.state_error || (s.event.dirty ? 'Есть несохранённые изменения' : '')}</span>
      <button
        onClick={() =>
          confirm('Начать новое мероприятие? Несохранённые изменения могут быть потеряны.', () =>
            send('new_event'),
          )
        }
      >
        Создать
      </button>
      <button
        onClick={() =>
          s.event.dirty ? confirm('Открыть без сохранения?', () => file(false)) : file(false)
        }
      >
        Открыть…
      </button>
      <button onClick={() => send('save_event')}>Сохранить</button>
      <button onClick={() => file(true)}>Сохранить как…</button>
      <button
        onClick={() => confirm('Закрыть мероприятие без сохранения?', () => send('close_event'))}
      >
        Закрыть мероприятие
      </button>
    </>
  );
}
export function Dialogs({
  name,
  request,
}: {
  name: DialogName;
  request: { text: string; action: () => void };
}) {
  const { s, dark, toggle, open, receipt, confirm, report, send } = useUI();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = ref.current!;
    el.showModal();
    return () => el.close();
  }, []);
  const {
    runtime_instance_id,
    revision,
    lifecycle,
    fleet,
    operations,
    playback,
    active_show,
    scene,
    shutdown,
    metrics,
    participation,
    readiness,
  } = s;

  const performRoleSwitch = async (): Promise<boolean> => {
    const active = !!active_show
      || (playback.standalone && playback.phase !== 'idle')
      || s.sync.active
      || ['preparing', 'transferring', 'waiting_for_raster', 'ready_to_export'].includes(s.offline.state);
    if (active && !window.confirm('Идёт показ или выполняется операция. Они будут завершены перед сменой режима. Продолжить?')) {
      return false;
    }
    try {
      await requestRoleSwitch('agent');
      return true;
    } catch (reason) {
      report(`Не удалось переключить режим: ${String(reason)}`);
      return false;
    }
  };
  const requestControllerRoleSwitch = async (): Promise<boolean> => {
    if (!s.event.dirty) return performRoleSwitch();
    confirm('Сохранить изменения мероприятия и перейти в режим Агент?', () => {
      void (async () => {
        if (!(await send('save_event'))) {
          report('Мероприятие не сохранено; режим не изменён');
          return;
        }
        const deadline = Date.now() + 10000;
        while (Date.now() < deadline) {
          const current = await client.snapshot().catch(() => null);
          if (current && !current.event.dirty) {
            await performRoleSwitch();
            return;
          }
          await new Promise((resolve) => setTimeout(resolve, 100));
        }
        report('Сохранение мероприятия не подтверждено; режим не изменён');
      })();
    });
    return true;
  };
  return (
    <dialog ref={ref} onCancel={() => open(null)} aria-label={name}>
      <h3>
        {name}
        <button aria-label="Закрыть" onClick={() => open(null)}>
          ×
        </button>
      </h3>
      <div className="stack pad">
        {name === 'Настройки' && (
          <>
            <b>Внешний вид</b>
            <div className="row">
              {['Светлая', 'Тёмная'].map((t, i) => (
                <button
                  key={t}
                  aria-pressed={!!i === dark}
                  onClick={() => {
                    if (!!i !== dark) toggle();
                  }}
                >
                  {t}
                </button>
              ))}
            </div>
            <RoleModeSettings currentRole="controller" onRequest={requestControllerRoleSwitch} />
            <b>Показ и устройства</b>
            <button onClick={() => open('Синхронизация')}>Fleet, синхронизация и экспорт</button>
            <Button ready={!!selected(s)} action={() => open('Материал')}>
              Выбранный материал
            </Button>
            <b>Звук и ВКС</b>
            <Volume />
            <button onClick={() => open('Vinteo')}>Настроить Vinteo</button>
            <button onClick={() => open('Диагностика')}>Диагностика</button>
          </>
        )}
        {name === 'Диагностика' && (
          <>
            <button
              onClick={() =>
                confirm(
                  'Завершить работу приложения?',
                  () =>
                    void client
                      .shutdown()
                      .then((l) => report(tr(l.lifecycle)))
                      .catch(() => report('Остановка не подтверждена')),
                )
              }
            >
              Завершить работу
            </button>
            <pre>
              {JSON.stringify(
                {
                  runtime_instance_id,
                  revision,
                  lifecycle,
                  operations,
                  playback,
                  active_show,
                  participation,
                  fleet,
                  scene,
                  shutdown,
                  metrics,
                  readiness,
                  receipt,
                },
                null,
                2,
              )}
            </pre>
          </>
        )}
        {name === 'Подтверждение' && (
          <>
            <b>{request.text}</b>
            <button
              className="primary"
              onClick={() => {
                open(null);
                request.action();
              }}
            >
              Подтвердить
            </button>
          </>
        )}
        {name === 'Синхронизация' && <Sync />}
        {name === 'Материал' && <MaterialDialog />}
        {name === 'Мероприятие' && <EventDialog />}
        {name === 'Таймер' && <Timer />}
        {(name === 'Пароль' || name === 'Vinteo') && <Credentials connect={name === 'Пароль'} />}
      </div>
    </dialog>
  );
}
