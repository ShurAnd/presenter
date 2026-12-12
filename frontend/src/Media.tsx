import { useState } from 'react';
import { Button, client, Icon, Slider, time, tr, useUI } from './common';
import type { Favorite, Protocol } from './commands';

export function Player() {
  const {
    s: { audio: a },
    send,
    report,
    confirm,
  } = useUI();
  const [selected, select] = useState('');
  const tracks = a.tracks,
    id = tracks.find((t) => t.id === selected)?.id ?? tracks[0]?.id;
  const ins = !!a.insert_id,
    state = ins ? a.insert_state : a.state;
  const name = (key?: string) => tracks.find((t) => t.id === key)?.name || '—';
  const mode = (list: boolean, repeat: boolean) => send('audio_set_mode', { list, repeat });
  return (
    <>
      <div className="toolbar row wrap">
        <button
          className="primary"
          onClick={async () => {
            try {
              const paths = await client.pickMaterialFiles('audio');
              if (paths.length) void send('audio_add', { tracks: paths.map((path) => ({ path })) });
            } catch {
              report('Ошибка выбора файлов');
            }
          }}
        >
          <Icon name="plus" />
          Добавить аудио
        </button>
        <Button
          ready={!!id}
          action={() =>
            confirm('Удалить из списка ' + name(id) + '?', () =>
              send('audio_remove', { track_id: id }),
            )
          }
        >
          Удалить
        </Button>
        <Button
          ready={!!id}
          action={() => confirm('Очистить список треков?', () => send('audio_clear'))}
        >
          Очистить
        </Button>
        {[true, false].map((up) => (
          <Button
            key={String(up)}
            ready={!!id}
            action={() => send('audio_move', { track_id: id, up })}
          >
            {up ? '↑' : '↓'}
          </Button>
        ))}
        <div className="grow" />
        <Button ready={!!id} action={() => send('audio_insert', { track_id: id })}>
          ♫ Воспроизвести вставкой
        </Button>
        <Button ready={ins} action={() => send('audio_end_insert')}>
          Завершить вставку
        </Button>
      </div>
      <article className="playlist scroll grow">
        <h3 className="track">
          <span>№</span>
          <span>Трек · {tracks.length}</span>
          <span>Время</span>
          <span>Состояние</span>
        </h3>
        {tracks.map((t, i) => {
          const insert = t.id === a.insert_id,
            cur = t.id === a.current_id;
          return (
            <button
              className="track"
              key={t.id}
              aria-pressed={id === t.id}
              onClick={() => select(t.id)}
              onDoubleClick={() => send('audio_play', { track_id: t.id })}
            >
              <small>{i + 1}</small>
              <span className="cut" title={t.name}>
                {t.name}
              </span>
              <span>
                {insert ? time(a.insert_duration_seconds) : cur ? time(a.duration_seconds) : '—'}
              </span>
              <b className={insert ? 'warn' : 'ok'}>
                {insert
                  ? 'Вставка · ' + tr(state)
                  : cur
                    ? ins
                      ? 'Ждёт вставку'
                      : '● ' + tr(state)
                    : ''}
              </b>
            </button>
          );
        })}
        {!tracks.length && <p>Добавьте аудиофайлы для фоновой музыки и вставок</p>}
      </article>
      <article className="transport stack">
        <div className="row">
          <Icon name="music" />
          <strong className="cut grow">
            {ins ? 'Вставка' : 'Фон'} · {name(a.insert_id ?? a.current_id)}
          </strong>
          <b>{tr(state)}</b>
        </div>
        {ins && (
          <small>
            Фон · {name(a.current_id)} · {time(a.position_seconds)}
          </small>
        )}
        <Slider
          key={a.insert_id ?? a.current_id}
          value={ins ? a.insert_position_seconds : a.position_seconds}
          max={ins ? a.insert_duration_seconds : a.duration_seconds}
          enabled={a.can_seek.available}
          label="Позиция трека"
          apply={(seconds) => send('audio_seek', { seconds: Math.round(seconds) })}
        />
        <div className="row wrap">
          <Button ready={!!id} action={() => send('audio_previous')}>
            ◀︎ Назад
          </Button>
          <Button
            style="primary"
            ready={!!id}
            action={() =>
              state === 'stopped' ? send('audio_play', { track_id: id }) : send('audio_toggle')
            }
          >
            {state === 'playing' ? 'Ⅱ Пауза' : state === 'paused' ? '▶︎ Продолжить' : '▶︎ Старт'}
          </Button>
          <Button ready={ins || a.state !== 'stopped'} action={() => send('audio_stop')}>
            ■ Стоп
          </Button>
          <Button ready={!!id} action={() => send('audio_next')}>
            Далее ▶︎
          </Button>
          <select
            aria-label="Режим"
            value={a.list ? 'list' : 'one'}
            onChange={(e) => mode(e.target.value === 'list', a.repeat)}
          >
            <option value="one">Один трек</option>
            <option value="list">По списку</option>
          </select>
          <button aria-pressed={a.repeat} onClick={() => mode(a.list, !a.repeat)}>
            ↻ Повтор
          </button>
          <div className="grow" />
          <Volume />
        </div>
        {a.message && <small>{a.message}</small>}
      </article>
    </>
  );
}
export function Volume() {
  const { s, send } = useUI();
  return (
    <div className="row">
      Громкость{' '}
      <Slider
        label="Громкость"
        value={s.audio.volume}
        volume
        max={100}
        enabled
        apply={(volume) => send('audio_set_volume', { volume })}
      />
    </div>
  );
}
export function Vinteo() {
  const {
    s: { vinteo: v },
    open,
    send,
    confirm,
  } = useUI();
  const [address, set] = useState(''),
    [original, edit] = useState<Favorite | null>(null),
    [draft, change] = useState({ name: '', address: '' });
  function fill(f: Favorite | null) {
    edit(f);
    change(f ?? { name: '', address: '' });
  }
  const dial = (address: string) => send('vinteo_call', { address: address.trim() });
  return (
    <div className="conference scroll">
      <article>
        <h3>
          Vinteo <small>{v.base_url || 'Адрес не задан'}</small>
        </h3>
        <div className="block row wrap">
          <label>
            <input
              type="checkbox"
              checked={v.enabled}
              onChange={(e) => send('vinteo_set_enabled', { enabled: e.target.checked })}
            />
            Включить ВКС
          </label>
          <b className={v.stale ? 'bad' : v.connected ? 'ok' : ''}>
            {v.stale ? 'Данные устарели' : tr(v.availability)} · {tr(v.auth)}
          </b>
          <div className="grow" />
          <Button
            ready={v.enabled && !v.connected}
            action={() =>
              v.password_prompt || (!v.has_password && v.username)
                ? open('Пароль')
                : send('vinteo_connect')
            }
          >
            Подключить
          </Button>
          <button onClick={() => send('vinteo_disconnect')}>Отключить</button>
          <Button ready={v.can_check} action={() => send('vinteo_check_once')}>
            Проверить
          </Button>
          <button onClick={() => open('Vinteo')}>
            <Icon name="settings" />
            Кодек
          </button>
        </div>
      </article>
      <div className="columns">
        <article>
          <h3>Новый вызов</h3>
          <div className="stack pad">
            <label>Адрес абонента</label>
            <div className="row">
              <input
                className="grow"
                placeholder="Номер, IP или SIP-адрес"
                value={address}
                onChange={(e) => set(e.target.value)}
              />
              <select
                aria-label="Протокол вызова"
                value={v.call_protocol.toLowerCase() || 'auto'}
                onChange={(e) =>
                  send('vinteo_set_protocol', { protocol: e.target.value as Protocol })
                }
              >
                <option value="auto">Авто</option>
                <option value="sip">SIP</option>
                <option value="h323">H.323</option>
              </select>
            </div>
            <div className="row">
              <Button
                style="primary grow"
                ready={address.trim() ? v.can_call : false}
                action={() => dial(address)}
              >
                Вызвать
              </Button>
              <Button
                style="danger grow"
                ready={v.can_hang_up}
                action={() => send('vinteo_hang_up')}
              >
                Завершить
              </Button>
            </div>
          </div>
        </article>
        <article>
          <h3>
            Текущий вызов{' '}
            <small>
              {v.confirmed && !v.stale ? 'Состояние подтверждено' : 'Нет подтверждения'}
            </small>
          </h3>
          <div className="stack pad">
            <strong className={v.stale ? 'warn' : 'call'}>
              {tr(v.call_state)} · {v.call_peer || v.call_participant || '—'}
            </strong>
            <span>
              Участники · {v.participants} {v.pending !== 'none' ? ' · Ожидание ответа' : ''}
            </span>
            <small className={v.error ? 'bad' : ''}>{v.error || v.status}</small>
            {v.can_acknowledge && (
              <button onClick={() => send('vinteo_acknowledge')}>Подтвердить уведомление</button>
            )}
          </div>
        </article>
      </div>
      <article className="grow">
        <h3>
          Избранные абоненты <small>{v.favorites.length}</small>
        </h3>
        {v.favorites.map((f) => (
          <div className="row favorite" key={f.name + ':' + f.address}>
            <b className="cut grow">{f.name}</b>
            <span className="cut grow">{f.address}</span>
            <Button ready={v.can_call} action={() => dial(f.address)}>
              Вызвать
            </Button>
            <button onClick={() => fill(f)}>Изменить</button>
            <button
              onClick={() =>
                confirm('Удалить ' + f.name + '?', () =>
                  send('vinteo_remove_favorite', { favorite: f }),
                )
              }
            >
              Удалить
            </button>
          </div>
        ))}
        <div className="row wrap pad">
          <input
            className="grow"
            placeholder="Название"
            value={draft.name}
            onChange={(e) => change({ ...draft, name: e.target.value })}
          />
          <input
            className="grow"
            placeholder="Адрес"
            value={draft.address}
            onChange={(e) => change({ ...draft, address: e.target.value })}
          />
          <Button
            ready={!!draft.name.trim() && !!draft.address.trim()}
            action={async () => {
              if (await send('vinteo_save_favorite', { original, favorite: draft })) fill(null);
            }}
          >
            {original ? 'Сохранить' : '+ Добавить'}
          </Button>
          {original && <button onClick={() => fill(null)}>Отмена</button>}
        </div>
      </article>
    </div>
  );
}
export function Credentials({ connect }: { connect: boolean }) {
  const {
    s: { vinteo: v },
    open,
    run,
    confirm,
    send,
  } = useUI();
  const [error, set] = useState('');
  return (
    <form
      autoComplete="off"
      className="stack"
      onSubmit={async (e) => {
        e.preventDefault();
        const form = e.currentTarget,
          field = form.elements.namedItem('secret') as HTMLInputElement;
        const read = (name: string) => (form.elements.namedItem(name) as HTMLInputElement).value;
        const checked = (name: string) =>
          (form.elements.namedItem(name) as HTMLInputElement).checked;
        const settings = connect
          ? null
          : {
              base_url: read('url'),
              username: read('login'),
              save_password: checked('save'),
              insecure: checked('insecure'),
              connection_timeout: read('connection_timeout'),
              request_timeout: read('request_timeout'),
              poll_interval: read('poll_interval'),
              protocol: v.call_protocol.toLowerCase() || 'auto',
            };
        const password = field.value;
        const task = run(
          () =>
            client.submitSecret(
              connect
                ? { type: 'vinteo_connect_with_password', params: { password: password } }
                : {
                    type: 'vinteo_apply_settings',
                    params: { settings, password: password || null },
                  },
            ),
          true,
        );
        field.value = '';
        if (await task) {
          if (form.isConnected) open(null);
        } else set('Запрос отклонён. Проверьте параметры.');
      }}
    >
      {connect ? (
        <span>{v.base_url}</span>
      ) : (
        <>
          <label>
            Адрес кодека
            <input
              name="url"
              type="url"
              required
              pattern="https?://[^@]+"
              defaultValue={v.base_url}
            />
          </label>
          <label>
            Логин
            <input name="login" defaultValue={v.username} />
          </label>
          {(['connection_timeout', 'request_timeout', 'poll_interval'] as const).map((k, i) => (
            <label key={k}>
              {['Подключение, с', 'Запрос, с', 'Интервал опроса, с'][i]}
              <input name={k} type="number" step="any" required defaultValue={v[k]} />
            </label>
          ))}
          <label className="warn">
            <input type="checkbox" name="insecure" defaultChecked={v.insecure} />
            Отключить проверку сертификата TLS
          </label>
          <label>
            <input type="checkbox" name="save" defaultChecked={v.save_password} />
            Сохранить пароль через Windows DPAPI
          </label>
        </>
      )}
      <label>
        Пароль
        <input
          name="secret"
          type="password"
          autoComplete="new-password"
          required={connect}
          placeholder={v.has_password ? 'Уже задан' : ''}
        />
      </label>
      <span className="bad">{error}</span>
      <button className="primary">{connect ? 'Подключить' : 'Применить'}</button>
      {!connect && (
        <Button
          action={() => confirm('Очистить данные доступа?', () => send('vinteo_clear_credentials'))}
        >
          Очистить данные доступа
        </Button>
      )}
    </form>
  );
}
