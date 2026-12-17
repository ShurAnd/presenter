import { Component, Suspense, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { OoxmlPlayer } from './players/ooxml/OoxmlPlayer';
import { AgentClient } from './agentApi';
import type { AgentCommandReceipt, AgentSnapshot } from './agentTypes';
import { RoleModeSettings } from './RoleModeSettings';
import { requestRoleSwitch } from './roleSwitch';

const client = new AgentClient();
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const connectionLabels: Record<string, string> = {
  disconnected: 'Не подключено',
  connecting: 'Подключение…',
  connected: 'Подключено',
  awaitingapproval: 'Ожидается разрешение оператора',
  stoppedbyserver: 'Отключено Controller',
  removed: 'Устройство удалено',
  error: 'Ошибка соединения',
  incompatible: 'Несовместимая версия',
};
const phaseLabels: Record<string, string> = {
  idle: 'Показ не активен',
  preparing: 'Подготовка материала',
  starting: 'Запуск показа',
  shown: 'Показ подтверждён',
  closing: 'Закрытие показа',
  failed: 'Ошибка показа',
};
const videoLabels: Record<string, string> = {
  preparing: 'Подготовка видео',
  ready: 'Видео готово',
  playing: 'Воспроизведение',
  paused: 'Пауза',
  stopped: 'Остановлено',
  ended: 'Воспроизведение завершено',
  closing: 'Закрытие видео',
  closed: 'Видео закрыто',
  failed: 'Ошибка видео',
};
const returnLabels: Record<string, string> = {
  ready: 'Можно вернуться в презентацию',
  waiting_material: 'Ожидание материала от Controller…',
  restoring: 'Восстановление показа…',
  failed: 'Ошибка восстановления; можно повторить запрос',
};

function size(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} ГиБ`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} МиБ`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} КиБ`;
  return `${bytes} Б`;
}

function clock(seconds: number): string {
  const value = Math.max(0, Math.floor(seconds));
  return `${String(Math.floor(value / 60)).padStart(2, '0')}:${String(value % 60).padStart(2, '0')}`;
}

function Progress({ value, text }: { value: number; text: string }) {
  return (
    <div className="agent-progress" role="progressbar" aria-valuenow={Math.round(value * 100)}>
      <i style={{ width: `${Math.min(100, Math.max(0, value * 100))}%` }} />
      <span>{text}</span>
    </div>
  );
}

class PseErrorBoundary extends Component<{ children: ReactNode }, { message: string }> {
  state = { message: '' };
  static getDerivedStateFromError(error: unknown) {
    return { message: String(error) };
  }
  componentDidCatch(error: unknown) {
    void client.reportPseError(String(error));
  }
  render() {
    if (this.state.message) return <span className="ooxml-status bad" role="alert">{this.state.message}</span>;
    return this.props.children;
  }
}

export default function AgentApp() {
  const [snapshot, setSnapshot] = useState<AgentSnapshot | null>(null);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [tab, setTab] = useState<'show' | 'settings' | 'diagnostics'>('show');
  const [busy, setBusy] = useState(false);
  const [dark, setDark] = useState(false);
  const [name, setName] = useState('');
  const [address, setAddress] = useState('');
  const [port, setPort] = useState(0);
  const [reconnect, setReconnect] = useState(true);
  const [pptxMode, setPptxMode] = useState('native');
  const [manual, setManual] = useState(false);
  const [enrollmentText, setEnrollmentText] = useState('');
  const [clearConfirm, setClearConfirm] = useState(false);
  const [mediaId, setMediaId] = useState(0);
  const draftsReady = useRef(false);

  useEffect(() => {
    let cancelled = false;
    let subscription = '';
    let timer = 0;
    const apply = (next: AgentSnapshot) => {
      if (cancelled) return;
      setSnapshot(next);
      setDark(next.dark);
      setError('');
      if (!draftsReady.current) {
        draftsReady.current = true;
        setName(next.device.name);
        setAddress(next.device.address);
        setPort(next.device.port);
        setReconnect(next.connection.auto_reconnect);
        setPptxMode(next.device.pptx_display_mode);
      }
    };
    const run = async () => {
      while (!cancelled) {
        try {
          if (!subscription) {
            const start = await client.subscribe();
            if (cancelled) {
              void client.unsubscribe(start.subscription_id);
              break;
            }
            subscription = start.subscription_id;
            apply(start.snapshot);
            await client.ready(start.snapshot);
          }
          const batch = await client.poll(subscription);
          if (batch.snapshot) apply(batch.snapshot);
          if (batch.resync_required) {
            await client.unsubscribe(subscription);
            subscription = '';
          }
        } catch (reason) {
          if (!cancelled) setError(`Нет обновлений Agent API: ${String(reason)}`);
          if (subscription) {
            await client.unsubscribe(subscription).catch(() => false);
            subscription = '';
          }
          await sleep(700);
          continue;
        }
        await new Promise((resolve) => {
          timer = window.setTimeout(resolve, 250);
        });
      }
    };
    void run();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      if (subscription) void client.unsubscribe(subscription);
    };
  }, []);

  useEffect(() => {
    if (!notice) return;
    const id = window.setTimeout(() => setNotice(''), 6000);
    return () => window.clearTimeout(id);
  }, [notice]);

  const pseActive = snapshot?.presentation.active === true
    && snapshot.presentation.display_mode.toLowerCase() === 'pse';
  const pseReady = pseActive && snapshot.presentation.phase === 'shown';
  useEffect(() => {
    void client.setPseStage(pseReady).catch((reason) => setError(`PSE stage: ${String(reason)}`));
  }, [pseReady]);

  if (!snapshot) {
    return <main className="agent boot">{error || 'Запуск Agent Runtime…'}</main>;
  }
  const s = snapshot;
  const p = s.presentation;
  const connected = s.connection.state === 'connected';
  const working = s.connection.worker_active;
  const phase = phaseLabels[p.phase] ?? p.phase;
  const kind = p.file?.name.split('.').pop()?.toLowerCase() ?? '';
  const isPdf = kind === 'pdf';
  const isImage = ['png', 'jpg', 'jpeg', 'bmp', 'gif', 'webp'].includes(kind);
  const video = p.video;
  const transferPercent = s.transfer?.total ? s.transfer.sent / s.transfer.total : 0;
  const importPercent = s.import.progress?.total
    ? s.import.progress.done / s.import.progress.total
    : 0;

  if (pseActive) {
    const chairmanActive = p.phase === 'shown'
      && s.chairman.authority?.show_id === p.show_id;
    const chairmanAction = (action: 'next' | 'previous') => {
      if (chairmanActive) void run({ type: 'chairman_action', action });
    };
    return (
      <main
        className={`agent agent-pse ${dark ? 'dark' : ''}`}
        data-agent-pse="true"
        tabIndex={0}
        onKeyDown={(event) => {
          if (event.key === 'ArrowRight' || event.key === 'PageDown' || event.key === ' ') chairmanAction('next');
          if (event.key === 'ArrowLeft' || event.key === 'PageUp') chairmanAction('previous');
        }}
      >
        <PseErrorBoundary>
          <Suspense fallback={<span className="ooxml-status">Загрузка PSE…</span>}>
            <OoxmlPlayer
            playback={{
              material_id: p.show_id,
              material_sha256: p.file?.sha256 ?? '',
              engine_generation: p.engine_generation,
              group_id: p.show_id,
              authority_epoch: s.chairman.authority?.authority_epoch ?? '0',
              phase: p.phase as import('./types').PlaybackDto['phase'],
            }}
            runtimeInstanceId={s.device.pse_runtime_instance_id}
            active={chairmanActive}
            onNext={() => chairmanAction('next')}
            transport={client}
            controls={false}
          />
          </Suspense>
        </PseErrorBoundary>
        {error && <span className="ooxml-status bad" role="alert">{error}</span>}
      </main>
    );
  }

  async function run(command: Record<string, unknown>, success?: string): Promise<boolean> {
    setBusy(true);
    setError('');
    try {
      const receipt: AgentCommandReceipt = await client.submit(command);
      if (receipt.status !== 'accepted' || receipt.error) {
        setError(receipt.error?.message || `Команда не выполнена: ${receipt.status}`);
        return false;
      }
      if (success) setNotice(success);
      const next = await client.snapshot();
      setSnapshot(next);
      return true;
    } catch (reason) {
      setError(`Нет подтверждения команды. Проверьте состояние Agent. ${String(reason)}`);
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function importEnrollment() {
    const path = await client.pickEnrollment();
    if (path && (await run({ type: 'import_enrollment_path', path }))) setTab('settings');
  }

  async function importCache() {
    const paths = await client.pickCacheFiles();
    if (paths.length) await run({ type: 'import_cache', paths }, 'Импорт запущен');
  }

  async function saveSettings() {
    if (await run({
      type: 'save_settings',
      name,
      server: address,
      port,
      auto_reconnect: reconnect,
      pptx_display_mode: pptxMode,
    }, 'Настройки сохранены')) {
      draftsReady.current = false;
    }
  }

  async function switchToController(): Promise<boolean> {
    const active = p.active || s.import.running || s.cache.clearing || s.cache.clear_requested || !!s.transfer;
    if (active && !window.confirm('Идёт показ или выполняется операция. Они будут завершены перед сменой режима. Продолжить?')) {
      return false;
    }
    try {
      await requestRoleSwitch('controller');
      return true;
    } catch (reason) {
      setError(`Не удалось переключить режим: ${String(reason)}`);
      return false;
    }
  }

  const chairmanVideo = (control: string) => run({ type: 'chairman_video', control });
  const chairmanMedia = (control: string) => run({ type: 'chairman_media', shape_id: mediaId, control });

  return (
    <main className={`agent ${dark ? 'dark' : ''}`}>
      <header className="agent-header">
        <div className="agent-title">
          <strong>Presentator <span>Agent</span></strong>
          <small>Управляемое устройство{s.device.profile ? ` · ${s.device.profile}` : ''}</small>
        </div>
        <nav aria-label="Разделы Agent">
          <button aria-pressed={tab === 'show'} onClick={() => setTab('show')}>Мероприятие</button>
          <button aria-pressed={tab === 'settings'} onClick={() => setTab('settings')}>Настройки</button>
          <button aria-pressed={tab === 'diagnostics'} onClick={() => setTab('diagnostics')}>Диагностика</button>
        </nav>
        <button
          className="icon-button"
          title={dark ? 'Светлая тема' : 'Тёмная тема'}
          onClick={() => {
            const next = !dark;
            setDark(next);
            void run({ type: 'set_dark', dark: next });
          }}
        >{dark ? 'Светлая' : 'Тёмная'}</button>
      </header>

      <div className="agent-scroll">
        <section className="agent-card connection-card">
          <div className="agent-card-title">
            <div>
              <strong>{s.device.name || 'Agent'}</strong>
              <small>{s.device.controller_name || 'Controller'} · {s.device.address || 'адрес не настроен'}{s.device.port ? `:${s.device.port}` : ''} · WSS</small>
            </div>
            <span className={`agent-status ${connected ? 'online' : s.connection.state === 'error' ? 'offline' : ''}`}>
              <i />{connectionLabels[s.connection.state] ?? s.connection.state}
            </span>
          </div>
          <div className="agent-actions">
            {!working ? (
              <button className="primary" disabled={busy || !s.device.pinned || s.cache.clearing || s.cache.clear_requested}
                onClick={() => void run({ type: 'connect' })}>Подключиться</button>
            ) : (
              <button className="danger" disabled={busy} onClick={() => void run({ type: 'disconnect' })}>Отключиться</button>
            )}
            <button disabled={busy} onClick={() => void importEnrollment()}>Импорт .fleet</button>
            {s.connection.last_activity_seconds !== null && <small>Активность {s.connection.last_activity_seconds} с назад</small>}
          </div>
          {(s.connection.note || s.connection.status) && <p>{s.connection.status || s.connection.note}</p>}
        </section>

        {tab === 'show' && <>
          <section className="agent-card current-card">
            <div className="agent-card-title">
              <strong>{isImage ? 'Изображение на устройстве' : video ? 'Видео на устройстве' : isPdf ? 'PDF на устройстве' : 'Текущее мероприятие'}</strong>
              <button disabled={!p.active || busy} onClick={() => void run({ type: 'close_show' })}>Закрыть показ</button>
            </div>
            <div className="agent-material">{p.file?.name || 'Материал не выбран'}</div>
            <div className="agent-show-state">
              <span>{phase}</span>
              {p.active && <b>{({ native: 'Native', pse: 'PSE', raster: 'Raster' } as Record<string, string>)[p.display_mode.toLowerCase()] ?? p.display_mode}</b>}
            </div>
            {p.phase === 'shown' && !video && !isImage && (
              <p>{isPdf ? 'Страница' : 'Слайд'} {p.current_slide ?? '—'} / {p.total_slides ?? '—'}</p>
            )}
            {isImage && p.phase === 'shown' && <p>Изображение показано</p>}
            {video && <p>{videoLabels[video.state] ?? video.state}
              {video.position !== null && video.duration !== null ? ` · ${clock(video.position)} / ${clock(video.duration)}` : ''}
            </p>}
            {p.focus === 'confirmed' && <small className="ok">Клавиатурный фокус подтверждён</small>}
            {p.focus === 'unconfirmed' && <small className="warn">Показ виден; фокус не подтверждён</small>}
            {p.error && <p className="bad">{p.error}</p>}
          </section>

          {s.scene.state && <section className="agent-card compact-card">
            <strong>Сцена: {s.scene.state.kind === 'clock' ? 'Часы' : s.scene.state.kind === 'timer' ? 'Таймер' : 'Фон'}</strong>
            <small>{s.scene.ready ? 'Фактически показана' : 'Ожидание подтверждения'}</small>
          </section>}

          {(s.chairman.authority || s.chairman.input_mode === 'unavailable') && <section className="agent-card compact-card">
            <strong>Председатель</strong>
            <small>{({
              explicit: 'Управление доступно: Right/Left и PageUp/PageDown',
              preparing: 'Подготовка управления…',
              unavailable: 'Нет связи с Controller; перехваченные команды не выполняются локально',
              observation: 'Ограниченное управление: режим наблюдения',
            } as Record<string, string>)[s.chairman.input_mode] ?? 'Требуется синхронизация'}</small>
            {s.chairman.pending_intents > 0 && <small>Ожидает подтверждения: {s.chairman.pending_intents}</small>}
          </section>}

          {s.chairman.video_ready && video && <section className="agent-card">
            <strong>Председатель · видео</strong>
            <p>Локальные клавиши на сцене: Space — запуск/пауза, S — стоп, R — с начала.</p>
            <div className="agent-actions wrap">
              <button className="primary" onClick={() => void chairmanVideo('start')}>Запустить</button>
              <button disabled={video.state !== 'playing'} onClick={() => void chairmanVideo('pause')}>Пауза</button>
              <button disabled={video.state !== 'paused'} onClick={() => void chairmanVideo('resume')}>Продолжить</button>
              <button onClick={() => void chairmanVideo('stop')}>Стоп</button>
              <button onClick={() => void chairmanVideo('restart')}>С начала</button>
            </div>
          </section>}

          {s.chairman.media_ready && p.media && p.media.length > 0 && <section className="agent-card">
            <strong>Председатель · встроенное медиа</strong>
            <label>Объект текущего слайда
              <select value={mediaId || p.media[0].shape_id} onChange={(event) => setMediaId(Number(event.target.value))}>
                {p.media.map((media) => <option value={media.shape_id} key={media.shape_id}>{media.name} · Shape {media.shape_id}</option>)}
              </select>
            </label>
            <div className="agent-actions wrap">
              {['play', 'pause', 'resume', 'stop', 'restart'].map((control) => <button key={control} onClick={() => void chairmanMedia(control)}>{({ play: 'Запустить', pause: 'Пауза', resume: 'Продолжить', stop: 'Стоп', restart: 'С начала' } as Record<string, string>)[control]}</button>)}
            </div>
          </section>}

          {!p.active && s.show_return && <section className="agent-card return-card">
            <strong>{s.show_return.file.name}</strong>
            <p>{returnLabels[s.show_return.phase] ?? s.show_return.phase}
              {s.show_return.position !== null ? ` · позиция ${s.show_return.position} / ${s.show_return.total ?? '—'}` : ''}</p>
            <button className="primary" disabled={!connected || s.show_return.requested || busy || !['ready', 'failed'].includes(s.show_return.phase)}
              onClick={() => void run({ type: 'return_show' })}>{s.show_return.requested ? 'Запрос отправлен…' : 'Вернуться в презентацию'}</button>
            {s.show_return.error && <p className="bad">{s.show_return.error}</p>}
          </section>}
        </>}

        {tab === 'settings' && <>
          <section className="agent-card">
            <RoleModeSettings currentRole="agent" onRequest={switchToController} />
          </section>
          <section className="agent-card agent-form">
            <strong>Движок PPTX</strong>
            <label>Используется при следующем показе
              <select value={pptxMode} onChange={(event) => setPptxMode(event.target.value)}>
                <option value="native">Microsoft PowerPoint (Native)</option>
                <option value="pse">Presentator (PSE)</option>
                <option value="raster">Статический показ (Raster)</option>
              </select>
            </label>
            <small>Принудительный выбор Operator не меняет эту локальную настройку.</small>
          </section>
          <section className="agent-card agent-form">
            <strong>Подключение</strong>
            <label>Имя устройства<input value={name} disabled={working} onChange={(event) => setName(event.target.value)} /></label>
            <div className="agent-form-row">
              <label>Адрес Controller<input value={address} disabled={working} onChange={(event) => setAddress(event.target.value)} /></label>
              <label>Порт<input type="number" min={1} max={65535} value={port || ''} disabled={working} onChange={(event) => setPort(Number(event.target.value))} /></label>
            </div>
            <label className="check"><input type="checkbox" checked={reconnect} disabled={working} onChange={(event) => setReconnect(event.target.checked)} />Автоматически восстанавливать соединение</label>
            <div className="agent-actions wrap">
              <button className="primary" disabled={working || busy} onClick={() => void saveSettings()}>Сохранить настройки</button>
              <button onClick={() => void importEnrollment()}>Выбрать .fleet</button>
              <button aria-pressed={manual} disabled={working} onClick={() => setManual(!manual)}>Вставить файл</button>
            </div>
            <small>Сертификат, fingerprint и токен настраиваются только проверенным файлом .fleet.</small>
            {manual && <div className="agent-manual">
              <textarea rows={5} value={enrollmentText} onChange={(event) => setEnrollmentText(event.target.value)} placeholder='{ "format": "presentator-fleet-enrollment", … }' />
              <button disabled={!enrollmentText.trim()} onClick={() => void run({ type: 'import_enrollment_text', text: enrollmentText })}>Проверить вставленный файл</button>
            </div>}
          </section>

          {s.enrollment_candidate && <section className="agent-card enrollment-card">
            <strong>Файл подключения прочитан</strong>
            <p>{s.enrollment_candidate.controller_name} · {s.enrollment_candidate.address}:{s.enrollment_candidate.port} · WSS</p>
            <dl><dt>Fingerprint</dt><dd>{s.enrollment_candidate.certificate_sha256}</dd>
              <dt>Приглашение</dt><dd>{s.enrollment_candidate.enrollment_name} · до {s.enrollment_candidate.max_registrations} устройств</dd></dl>
            {s.enrollment_candidate.warning && <p className="warn">{s.enrollment_candidate.warning}</p>}
            <div className="agent-actions">
              <button className="primary" onClick={() => void run({ type: 'apply_enrollment' }, 'Настройки Controller импортированы')}>Импортировать и подключить</button>
              <button onClick={() => void run({ type: 'cancel_enrollment' })}>Отмена</button>
            </div>
          </section>}
        </>}

        {tab === 'diagnostics' && <section className="agent-card diagnostics-card">
          <strong>Диагностика</strong>
          <dl>
            <dt>AgentId</dt><dd>{s.device.agent_id}</dd>
            <dt>Session ID</dt><dd>{s.connection.session_id}</dd>
            <dt>Доверие</dt><dd>{s.device.trusted ? 'Подтверждено' : 'Не подтверждено'} · приглашение: {s.device.enrollment_saved ? 'сохранено' : 'нет'}</dd>
            <dt>Fingerprint</dt><dd>{s.device.certificate_sha256 || '—'}</dd>
            <dt>Сертификат notAfter</dt><dd>{s.device.certificate_not_after || '—'}</dd>
            <dt>Lifecycle</dt><dd>{s.lifecycle.state}{s.lifecycle.unconfirmed.length ? ` · ${s.lifecycle.unconfirmed.join('; ')}` : ''}</dd>
            <dt>Network workers</dt><dd>Активный: {s.connection.worker_active ? 1 : 0} · завершаются: {s.connection.closing_workers}</dd>
            <dt>Runtime</dt><dd>{s.runtime_instance_id} · revision {s.revision}</dd>
          </dl>
          {s.diagnostics.map((line) => <small key={line}>{line}</small>)}
          {s.lab_mode && <div className="agent-actions wrap">
            <button disabled={!working} onClick={() => void run({ type: 'lab_drop' })}>Разорвать соединение</button>
            <button disabled={!working} onClick={() => void run({ type: 'lab_retry' })}>Повторить сейчас</button>
            <button disabled={!working} onClick={() => void run({ type: 'lab_skip_next' })}>Пропустить команду</button>
          </div>}
        </section>}

        <section className="agent-card cache-card">
          <div className="agent-card-title">
            <div><strong>Локальный кэш</strong><small>Файлов: {s.cache.count} · занято {size(s.cache.bytes)} · лимит {size(s.cache.limit)}</small></div>
            <div className="agent-actions">
              <button disabled={!s.cache.available || s.import.running || s.cache.clearing || busy} onClick={() => void importCache()}>Добавить в кэш</button>
              <button className="danger" disabled={!s.cache.available || p.active || s.cache.clearing || busy} onClick={() => setClearConfirm(true)}>Очистить</button>
            </div>
          </div>
          {s.transfer && <Progress value={transferPercent} text={`Приём: ${s.transfer.name} · ${size(s.transfer.sent)} / ${size(s.transfer.total)}`} />}
          {s.import.progress && s.import.running && <>
            <Progress value={importPercent} text={`Импорт: ${s.import.progress.phase} · ${s.import.progress.done} / ${s.import.progress.total} · ${size(s.import.progress.bytes)}`} />
            <div className="agent-actions"><small>{s.import.progress.message}</small><button onClick={() => void run({ type: 'cancel_import' })}>Отменить импорт</button></div>
          </>}
          {s.import.summary && <p>Импорт: добавлено {s.import.summary.added}, уже было {s.import.summary.already}, не импортировано {s.import.summary.failed}
            {s.import.summary.raster_added ? ` · Raster-слайдов ${s.import.summary.raster_added}` : ''}{s.import.summary.cancelled ? ' · отменено' : ''}</p>}
          {s.import.summary?.errors.map((line) => <small className="bad" key={line}>{line}</small>)}
          {(s.cache.clear_requested || s.cache.clearing) && <p className="warn">Остановка Agent и очистка кэша…</p>}
          {(s.cache.error || s.import.error) && <p className="bad">{s.cache.error || s.import.error}</p>}
          {clearConfirm && <div className="agent-confirm">
            <p>Остановить Agent, отменить передачу и удалить полученные материалы из управляемого кэша?</p>
            <div className="agent-actions"><button className="danger" onClick={() => { setClearConfirm(false); void run({ type: 'clear_cache', confirmed: true }); }}>Удалить кэш</button><button onClick={() => setClearConfirm(false)}>Отмена</button></div>
          </div>}
          <small>Импорт .presentatorpack и отдельных материалов выполняется без остановки показа.</small>
        </section>
      </div>

      <footer className="agent-footer">
        <span className={error ? 'bad' : ''}>{error || notice || `Agent API ${s.api_version} · ${s.lifecycle.state}`}</span>
        <small>{connected ? `Сессия ${s.connection.session_id}` : 'Fleet Protocol 4'}</small>
      </footer>
      {s.connection.identify_name && <div className="agent-identify"><strong>{s.connection.identify_name}</strong><span>Идентификация устройства</span></div>}
    </main>
  );
}
