import { useState } from 'react';
import { Preview } from './SlidePreview';
import { Button, client, Icon, tr, usePref, useUI } from './common';
import type { Material, ParticipationAgent } from './types';

export function selected(s: import('./types').Snapshot) {
  return (
    s.materials.items.find((m) => m.id === s.preview.selected_material_id) ?? s.materials.items[0]
  );
}
function Device({ a, m }: { a: ParticipationAgent; m?: Material }) {
  const { s, send, confirm } = useUI(),
    id = a.agent_id,
    p = s.active_show?.participants[id],
    n = s.playback.agent_navigation?.find((navigation) => navigation.agent_id === id),
    f = s.fleet.agents.find((x) => x.agent_id === id),
    chairman = s.active_show?.chairman_agent_id === id,
    chairmanStatus = chairman ? s.active_show?.chairman_status : undefined;
  const status = a.close_unconfirmed
    ? 'Закрытие не подтверждено'
    : a.close_pending && !a.participating
      ? 'Закрытие…'
      : a.pending_change === 'enabling'
        ? 'Включение…'
        : a.pending_change === 'disabling'
          ? 'Отключение…'
          : p?.recovering
            ? 'Восстановление'
            : a.close_confirmed
              ? 'Закрыто'
              : a.pending
                ? 'Ожидание подтверждения'
                : !a.actual_state_known
                  ? 'Факт неизвестен'
                  : !a.connected
                    ? 'Нет связи'
                    : n?.requires_reconciliation
                      ? 'Требуется синхронизация'
                      : n?.phase === 'unconfirmed' || n?.phase === 'failed'
                        ? 'Навигация не подтверждена'
                        : n?.visual_phase_unknown
                          ? 'Визуальная фаза неизвестна'
                          : n && n.queue_depth > 0
                            ? `Навигация: очередь ${n.queue_depth}`
                            : a.showing && n?.semantic_native_mapping_known === false
                              ? 'Слайд подтверждён; фаза неизвестна'
                              : a.showing
                                ? 'Показ подтверждён'
                                : tr(a.phase);
  const err = a.error || p?.error || f?.last_error;
  const reset = s.emergency.find((item) => item.agent_id === id && item.state === 'running')
    ?? [...s.emergency].reverse().find((item) => item.agent_id === id);
  const [name, set] = useState(a.name);
  return (
    <details>
      <summary className="row" title={[a.name, status, err].filter(Boolean).join(' · ')}>
        <span className={a.connected ? 'ok' : 'muted'}>{a.connected ? '●' : '○'}</span>
        <b className="cut grow">{a.name || id}{chairman ? ' · Председатель' : ''}</b>
        <small className={err || a.close_unconfirmed ? 'bad' : ''}>
          {err ? '⚠ ' : a.pending ? '… ' : a.close_confirmed ? '■ ' : a.ready ? '✓ ' : ''}
          {a.connected ? (({ native: 'Native', pse: 'PSE', raster: 'Raster' } as Record<string, string>)[a.actual_display_mode ?? ''] ?? a.actual_display_mode ?? '—') : '—'} ·{' '}
          {a.actual_state_known && a.connected ? (a.current_slide ?? '—') : '?'}
        </small>
        <input
          aria-label={'Участие ' + a.name}
          type="checkbox"
          checked={a.show_enabled}
          onClick={(e) => e.stopPropagation()}
          onChange={(e) =>
            send('set_agent_show_enabled', { agent_id: id, enabled: e.target.checked })
          }
        />
      </summary>
      <div className="block stack">
        <span>
          {a.connected ? 'Подключено' : 'Отключено'} · {a.show_enabled ? 'Включено' : 'Исключено'} ·{' '}
          {a.ready ? 'Готово' : tr(a.readiness_state)}
        </span>
        <b>{status}</b>
        {chairman && <small>Председатель · {chairmanStatus === 'active' ? 'активен' : chairmanStatus === 'unavailable' ? 'недоступен' : chairmanStatus === 'recovering' ? 'восстановление' : chairmanStatus === 'failed' ? 'ошибка назначения' : 'назначение…'}</small>}
        {n && (
          <small>
            Очередь {n.queue_depth} · ACK {n.last_ack_ms ?? '—'} мс · Коррекции {n.correction_attempts}
          </small>
        )}
        <small>
          {a.participating ? 'Участник' : 'Не участвует'} ·{' '}
          {a.authorized ? 'Авторизован' : 'Авторизация не подтверждена'}
        </small>
        <small>
          {tr(a.playback_state)} {a.position_seconds !== undefined ? a.position_seconds + ' с' : ''}{' '}
          · {f?.ping_ms ?? '—'} мс
        </small>
        <span className="bad">{err}</span>
        {reset && (
          <small className={reset.state === 'confirmed' ? 'ok' : reset.state === 'running' ? 'muted' : 'bad'}>
            Аварийный сброс: {reset.state === 'running' ? 'выполняется' : reset.state === 'confirmed' ? 'фон подтверждён' : reset.state === 'partial' ? 'частично выполнен' : reset.state === 'unavailable' ? 'Agent недоступен' : reset.state === 'unconfirmed' ? 'нет подтверждения' : 'ошибка'}
            {reset.targets[0]?.error ? ` · ${reset.targets[0].error}` : ''}
          </small>
        )}
        <div className="row wrap">
          <Button
            ready={a.restore_available}
            action={() => send('restore_device', { agent_id: id })}
          >
            Восстановить
          </Button>
          {(['native', 'pse', 'raster'] as const).map((mode) => (
            <button
              key={mode}
              onClick={() => send('set_display_mode', { agent_id: id, mode, active: !!p })}
            >
              {mode}
            </button>
          ))}
          <Button
            ready={!!m?.raster_ready}
            action={() =>
              m &&
              send('recheck_raster', {
                agent_id: id,
                material_key: 'i:' + m.id,
                profile: 'raster-1920x1080',
                export_version: 1,
                slide: 1,
              })
            }
          >
            Проверить Raster · 1
          </Button>
          <button onClick={() => send('set_chairman', { agent_id: id })}>Председатель</button>
          <button
            className="danger"
            disabled={!s.active_show && !a.close_unconfirmed}
            title="Немедленно завершить показ только на этом Agent и вернуть штатный фон. Сетевое подключение и разрешение участия сохраняются."
            onClick={() => send('force_reset_agent_show', { agent_id: id })}
          >
            Сбросить показ и вернуться к фону
          </button>
        </div>
        <input value={name} onChange={(e) => set(e.target.value)} />
        <div className="row">
          <button onClick={() => send('rename_agent', { agent_id: id, name })}>
            Переименовать
          </button>
          <button
            onClick={() =>
              confirm('Забыть ' + a.name + '?', () => send('forget_agent', { agent_id: id }))
            }
          >
            Забыть
          </button>
        </div>
      </div>
    </details>
  );
}
export function Presentations({ active }: { active: boolean }) {
  const { s, send, open, report, confirm, dropTarget } = useUI(),
    g = s.active_show,
    p = s.playback,
    r = s.readiness,
    items = s.materials.items,
    m = selected(s);
  const [left, L] = usePref('left', 248),
    [right, R] = usePref('right', 284);
  const live = !!g || (p.standalone && p.phase !== 'idle');
  const current = live
    ? items.find((x) =>
        g?.material_id
          ? x.id === g.material_id
          : x.sha256 && x.sha256 === (g?.material_sha256 || p.material_sha256),
      )
    : m;
  const [focus, F] = useState(false);
  const start = (x: Material) => {
    if (live && current?.id === x.id) return;
    if (r.can_start.available && x.status === 'ready')
      void send('start_show', { material_id: x.id });
    else report(tr(r.can_start.reason || x.status));
  };
  function grip(side: boolean) {
    const width = side ? left : right;
    return (
      <div
        className="grip"
        onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
        onPointerMove={(e) => {
          if (e.currentTarget.hasPointerCapture(e.pointerId))
            (side ? L : R)(
              Math.min(460, Math.max(side ? 185 : 224, width + (side ? 1 : -1) * e.movementX)),
            );
        }}
      />
    );
  }
  const sync = s.sync,
    o = s.offline,
    groupReset = [...s.emergency].reverse().find((item) => !item.agent_id);
  return (
    <>
      <div className="toolbar row wrap">
        <button className="cut event" onClick={() => open('Мероприятие')}>
          {s.event.name || 'Мероприятие'}
          {s.event.dirty ? ' *' : ''} ▾
        </button>
        <button
          onClick={async () => {
            try {
              const files = await client.pickMaterialFiles();
              if (files.length)
                void send('add_materials', { files: files.map((path) => ({ path })) });
            } catch {
              report('Ошибка выбора файлов');
            }
          }}
        >
          <Icon name="plus" />
          Добавить файлы
        </button>
        <button onClick={() => open('Синхронизация')}>
          <Icon name="sync" />
          Синхронизация {sync.active_transfers || ''}
        </button>
        <small className="grow cut">
          {sync.last_error ||
            o.error ||
            o.progress?.message ||
            s.fleet.server_error ||
            (!s.fleet.server_running ? 'Fleet остановлен' : s.fleet.server_address)}
        </small>
        <button onClick={() => L(left ? 0 : 248)}>{left ? '‹' : '›'} Материалы</button>
        <button onClick={() => F(!focus)}>{focus ? 'Панели' : 'По ширине'}</button>
        <button onClick={() => R(right ? 0 : 284)}>Устройства {right ? '›' : '‹'}</button>
      </div>
      <div className="workspace">
        {!!left && !focus && (
          <>
            <aside ref={dropTarget} aria-label="Материалы" style={{ width: left }}>
              <h3>
                Материалы <small>{items.length}</small>
              </h3>
              <div className="scroll grow">
                {items.map((x) => (
                  <button
                    key={x.id}
                    className="item"
                    aria-pressed={x.id === m?.id}
                    title={[x.name, tr(x.status), tr(x.transfer.status), x.transfer.error].join(
                      ' · ',
                    )}
                    onClick={(e) => {
                      if (e.detail <= 1)
                        void send('select_preview_material', { material_id: x.id });
                    }}
                    onDoubleClick={() => start(x)}
                  >
                    <b className={'format ' + x.kind}>{tr(x.kind)}</b>
                    <span className="grow cut">{x.name}</span>
                    {live && x.id === current?.id && <span className="ok">▶︎</span>}
                    <small className={x.status === 'error' || x.transfer.error ? 'bad' : ''}>
                      {x.status === 'ready' ? '✓' : x.status === 'preparing' ? '…' : '!'}{' '}
                      {x.transfer.status === 'transferring'
                        ? x.transfer.progress + '%'
                        : x.transfer.status === 'ready'
                          ? '⇄'
                          : x.transfer.status === 'failed'
                            ? '!'
                            : '·'}
                    </small>
                  </button>
                ))}
                {!items.length && <p>Добавьте материалы мероприятия</p>}
              </div>
              {m && (
                <div className="block stack">
                  <small className="cut" title={m.name}>
                    Выбрано · {m.name}
                  </small>
                  <div className="row">
                    {[true, false].map((up) => (
                      <button
                        key={String(up)}
                        onClick={() => send('move_material', { material_id: m.id, up })}
                      >
                        {up ? '↑' : '↓'}
                      </button>
                    ))}
                    <button className="grow" onClick={() => open('Материал')}>
                      Действия…
                    </button>
                  </div>
                </div>
              )}
            </aside>
            {grip(true)}
          </>
        )}
        <Preview
          key={[current?.id, current?.sha256, s.runtime_instance_id, live].join('/')}
          active={active}
          live={live}
          m={current}
        />
        {!!right && !focus && (
          <>
            {grip(false)}
            <aside className="right scroll" style={{ width: right }}>
              <h3>
                Устройства{' '}
                <small>{s.participation.agents.filter((a) => a.connected).length} на связи</small>
              </h3>
              <div className="devices">
                {s.participation.agents.map((a) => (
                  <Device key={a.agent_id} a={a} m={m} />
                ))}
              </div>
              <div className="block stack">
                <div className="row">
                  <button
                    className="grow"
                    onClick={() => send('set_all_agents_show_enabled', { enabled: true })}
                  >
                    Включить все
                  </button>
                  <button
                    onClick={() =>
                      confirm('Исключить все экраны из показа?', () =>
                        send('set_all_agents_show_enabled', { enabled: false }),
                      )
                    }
                  >
                    Исключить все
                  </button>
                </div>
                {!s.fleet.server_running && (
                  <button onClick={() => open('Синхронизация')}>Настроить Fleet</button>
                )}
              </div>
              <h3>Управление показом</h3>
              <div className="block stack">
                <label>Движок PPTX для группы
                  <select
                    value={s.playback.forced_display_mode ?? ''}
                    onChange={(event) => send('set_forced_display_mode', {
                      mode: (event.target.value || null) as 'native' | 'pse' | 'raster' | null,
                    })}
                  >
                    <option value="">По настройкам агентов</option>
                    <option value="native">Принудительно Native</option>
                    <option value="pse">Принудительно PSE</option>
                    <option value="raster">Принудительно Raster</option>
                  </select>
                </label>
                <small>Применяется к следующему запуску PPTX; активный показ не перезапускается.</small>
                <Button
                  style="primary"
                  ready={m?.status === 'ready' ? r.can_start : false}
                  title={m?.name || 'Выберите материал'}
                  action={() => m && start(m)}
                >
                  ▶︎ Начать показ
                </Button>
                <Button style="danger" ready={r.can_close} action={() => send('close_show')}>
                  ■ Закрыть показ
                </Button>
                <Button ready={r.can_synchronize} action={() => send('synchronize')}>
                  Синхронизировать
                </Button>
                <Button ready={r.can_restore} action={() => send('restore_all')}>
                  Восстановить показ
                </Button>
                <details>
                  <summary>Дополнительно</summary>
                  <div className="row wrap">
                    <button onClick={() => send('cancel_chairman')}>Снять председателя</button>
                    <button
                      onClick={() =>
                        confirm('Принудительно завершить показ на всех устройствах и вернуть их к фону?', () => send('force_reset_show'))
                      }
                    >
                      Принудительно завершить показ
                    </button>
                  </div>
                </details>
              </div>
              <div className="block stack">
                <b className="cut">{live ? current?.name || g?.material_name : 'Нет показа'}</b>
                <span>
                  Проигрыватель · {tr(p.phase)} {p.observed?.slide ? ' · ' + p.observed.slide : ''}
                </span>
                {g && (
                  <span>
                    Цель · {g.target.slide ?? '—'}　Ошибок отправки · {g.dispatch_failures}
                  </span>
                )}
                <span className="bad">{g?.platform_error || p.error}</span>
                {groupReset && (
                  <small className={groupReset.state === 'confirmed' ? 'ok' : groupReset.state === 'running' ? 'muted' : 'bad'}>
                    Аварийное завершение: {groupReset.state === 'running' ? 'команда отправлена; выполняется' : groupReset.state === 'confirmed' ? 'фон подтверждён всеми Agent' : groupReset.state === 'partial' ? 'частично выполнено' : groupReset.state === 'unavailable' ? 'Agent недоступны' : groupReset.state === 'unconfirmed' ? 'нет подтверждения' : 'ошибка'}
                    {' · '}{groupReset.targets.filter((target) => target.state === 'confirmed').length}/{groupReset.targets.length}
                  </small>
                )}
                {s.operations.slice(-3).map((op) => (
                  <small className="cut" title={op.message} key={op.id.sequence}>
                    {tr(op.state)} · {op.label}
                  </small>
                ))}
              </div>
            </aside>
          </>
        )}
      </div>
    </>
  );
}
