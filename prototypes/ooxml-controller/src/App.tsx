import { useEffect, useRef, useState, type ChangeEvent } from 'react';
import {
  OoxmlAdapter,
  type AdapterEvent,
  type AdapterState,
  type ActionOutcome,
} from './engine/OoxmlAdapter';
import {
  CommandDispatcher,
  FleetSimulator,
  type CommandRecord,
  type CommandResult,
} from './engine/CommandDispatcher';

const initialAdapterState: AdapterState = {
  generation: 0,
  loaded: false,
  loading: false,
  fileName: null,
  slideIndex: 0,
  slideCount: 0,
  stepIndex: 0,
  stepCount: null,
  phase: 'closed',
  animationRunning: false,
  isComplete: true,
  isAtEnd: true,
  presenting: false,
  lastAction: 'closed',
};

export default function App() {
  const viewerHost = useRef<HTMLDivElement>(null);
  const thumbsHost = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const [adapter] = useState(() => new OoxmlAdapter());
  const [dispatcher] = useState(() => new CommandDispatcher(new FleetSimulator()));
  const [state, setState] = useState<AdapterState>(initialAdapterState);
  const [history, setHistory] = useState<CommandRecord[]>([]);
  const [lastOutcome, setLastOutcome] = useState('—');
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [closing, setClosing] = useState(false);
  const [queueDepth, setQueueDepth] = useState(0);
  const [totals, setTotals] = useState(dispatcher.totals);

  const actionsRef = useRef({
    next: () => {},
    previous: () => {},
    thumbnail: (_index: number) => {},
    canNavigate: false,
    canThumbnail: false,
  });

  useEffect(() => {
    if (!viewerHost.current || !thumbsHost.current) return;
    adapter.bind(viewerHost.current, thumbsHost.current);
    adapter.onCanvasActivate = () => actionsRef.current.next();
    adapter.onThumbnailActivate = (index) => actionsRef.current.thumbnail(index);
    const unsubscribe = adapter.subscribe((event: AdapterEvent) => {
      setState(adapter.getState());
      if (event.type === 'error' && event.message) setError(event.message);
    });
    const unsubscribeDispatcher = dispatcher.subscribe((records) => {
      setHistory(records);
      setQueueDepth(dispatcher.depth);
      setTotals(dispatcher.totals);
    });
    return () => {
      unsubscribe();
      unsubscribeDispatcher();
      void adapter.close();
    };
    // The adapter/dispatcher are stable for the lifetime of this prototype.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [adapter, dispatcher]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      if (event.key === 'ArrowRight' || event.key === 'PageDown') {
        event.preventDefault();
        event.stopImmediatePropagation();
        actionsRef.current.next();
      } else if (event.key === 'ArrowLeft' || event.key === 'PageUp') {
        event.preventDefault();
        event.stopImmediatePropagation();
        actionsRef.current.previous();
      }
    };
    // Capture once, on the window: the same policy for buttons and keys and
    // no re-subscription on every render.
    window.addEventListener('keydown', onKey, { capture: true });
    return () => window.removeEventListener('keydown', onKey, { capture: true });
  }, []);

  const canNavigate = state.loaded && !loading && !closing && state.phase !== 'error';
  const canThumbnail = state.loaded && !loading && !closing;

  actionsRef.current = {
    next: () => void dispatchNext(),
    previous: () => void dispatchPrevious(),
    thumbnail: (index: number) => void dispatchThumbnail(index),
    canNavigate,
    canThumbnail,
  };

  async function dispatchNext(): Promise<void> {
    if (!canNavigate) return;
    const record = await dispatcher.dispatch(
      'next',
      undefined,
      state.generation,
      () => adapter.nextStep(),
    );
    applyRecord(record);
  }

  async function dispatchPrevious(): Promise<void> {
    if (!canNavigate) return;
    const record = await dispatcher.dispatch(
      'previous',
      undefined,
      state.generation,
      () => adapter.previousStep(),
    );
    applyRecord(record);
  }

  async function dispatchThumbnail(index: number): Promise<void> {
    if (!canThumbnail) return;
    const record = await dispatcher.dispatch(
      'thumbnail',
      `slide ${index + 1}`,
      state.generation,
      () => adapter.goToSlide(index),
    );
    applyRecord(record);
  }

  function applyRecord(record: CommandRecord): void {
    if (record.result) setLastOutcome(describe(record.result));
    if (record.error) setError(record.error);
    else if (record.reason && record.status !== 'completed') setError(record.reason);
    setState(adapter.getState());
    setQueueDepth(dispatcher.depth);
  }

  async function onPick(event: ChangeEvent<HTMLInputElement>): Promise<void> {
    const file = event.target.files?.[0];
    event.target.value = '';
    if (!file) return;
    setError(null);
    const supported = /\.(pptx|ppsx|potx|pptm)$/i.test(file.name);
    if (!supported) {
      setError('Выберите файл PPTX/PPSX/POTX/PPTM');
      return;
    }
    if (file.size === 0) {
      setError('Файл пуст');
      return;
    }
    if (file.size > OoxmlAdapter.MAX_FILE_BYTES) {
      setError(`Файл больше ${OoxmlAdapter.MAX_FILE_BYTES / (1024 * 1024)} МБ`);
      return;
    }
    setLoading(true);
    setError(null);
    dispatcher.cancelPending('Открытие новой презентации');
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const record = await dispatcher.dispatch(
        'open',
        file.name,
        state.generation + 1,
        async () => {
          await adapter.open(bytes, file.name);
          return { kind: 'opened' as const };
        },
      );
      applyRecord(record);
      if (record.status === 'rejected') {
        setError(record.error ?? 'Не удалось открыть презентацию');
      }
    } catch (reason) {
      if (!(reason instanceof Error) || reason.name !== 'CancelledError') {
        setError(reason instanceof Error ? reason.message : String(reason));
      }
    } finally {
      setLoading(false);
      setState(adapter.getState());
    }
  }

  async function closePresentation(): Promise<void> {
    setClosing(true);
    dispatcher.cancelPending('Закрытие презентации');
    try {
      const record = await dispatcher.dispatch(
        'close',
        undefined,
        state.generation,
        async () => {
          await adapter.close();
          return { kind: 'closed' as const };
        },
      );
      applyRecord(record);
      setLastOutcome('—');
    } finally {
      setClosing(false);
      setState(adapter.getState());
    }
  }

  const caps = adapter.getCapabilities();
  const slideLabel = state.loaded ? `${state.slideIndex + 1} / ${state.slideCount}` : '—';
  const stepLabel = state.stepCount === null ? '?' : String(state.stepCount);
  const animationLabel = !state.loaded
    ? '—'
    : state.phase === 'running'
      ? `анимация: шаг ${state.stepIndex}/${stepLabel}`
      : state.phase === 'complete'
        ? 'шаги завершены'
        : state.phase === 'seeded'
          ? 'слайд после Previous'
          : state.phase === 'idle'
            ? 'шагов нет'
            : `шаг ${state.stepIndex}/${stepLabel}`;
  const navigationHint = loading
    ? 'Загрузка…'
    : closing
      ? 'Закрытие…'
      : queueDepth > 0
        ? `В очереди: ${queueDepth}`
        : 'Готово';

  return (
    <div className="app" data-office-theme="dark">
      <header className="topbar">
        <div>
          <h1>Presentator OOXML Feasibility</h1>
          <p>Изолированный прототип Architecture v2 · пакет №2.1</p>
        </div>
        <div className="actions">
          <input
            ref={fileInput}
            type="file"
            accept=".pptx,.ppsx,.potx,.pptm"
            onChange={(event) => void onPick(event)}
            hidden
          />
          <button disabled={loading || closing} onClick={() => fileInput.current?.click()}>
            Открыть PPTX
          </button>
          <button disabled={!state.loaded || closing} onClick={() => void closePresentation()}>
            Закрыть
          </button>
        </div>
      </header>

      <main className="workspace">
        <section className="stage-panel">
          <div className="stage-head">
            <span className="file-name">{state.fileName ?? 'Файл не выбран'}</span>
            <span className={state.presenting ? 'badge ok' : 'badge'}>
              {state.presenting ? 'in-container presentation' : 'не в показе'}
            </span>
          </div>

          <div className="viewer-shell">
            <div className="viewer-host" ref={viewerHost} />
            {!state.loaded && (
              <div className="empty">
                <strong>{loading ? 'Загрузка презентации…' : 'Откройте локальный PPTX'}</strong>
                <span>Файл не загружается в сеть. Node.js для запуска не нужен.</span>
              </div>
            )}
          </div>

          <nav className="nav-bar" aria-label="Навигация по презентации">
            <button disabled={!canNavigate} onClick={() => void dispatchPrevious()}>
              ◀ Previous
            </button>
            <span className="counter">{slideLabel}</span>
            <button disabled={!canNavigate} onClick={() => void dispatchNext()}>
              Next ▶
            </button>
            <span className="animation-state">{animationLabel}</span>
            <span className={queueDepth > 0 ? 'queue busy' : 'queue'}>{navigationHint}</span>
          </nav>

          <div className="thumbs" ref={thumbsHost} aria-label="Миниатюры слайдов" />
        </section>

        <aside className="diagnostics">
          <h2>Диагностика</h2>
          {error && <div className="error-box">{error}</div>}
          <dl>
            <dt>Поколение</dt>
            <dd>{state.generation}</dd>
            <dt>Фаза</dt>
            <dd>{state.phase}{state.animationRunning ? ' · анимация идёт' : ''}</dd>
            <dt>Шаг</dt>
            <dd>{state.stepIndex} / {stepLabel}</dd>
            <dt>Последнее действие</dt>
            <dd>{lastOutcome}</dd>
            <dt>Очередь</dt>
            <dd>{queueDepth}</dd>
            <dt>Операции</dt>
            <dd>{totals.accepted} принято · {totals.completed} завершено · {totals.rejected} отклонено</dd>
            <dt>FleetSimulator</dt>
            <dd>{dispatcher.fleet.accepted.length} accepted · {dispatcher.fleet.settled.length} settled</dd>
          </dl>

          <h3>Capabilities</h3>
          <ul className="caps">
            {Object.entries(caps).map(([key, value]) => (
              <li key={key}>
                <code>{key}</code>
                <span>{String(value)}</span>
              </li>
            ))}
          </ul>

          <h3>Единый маршрут команд</h3>
          <p className="muted">
            Input → CommandDispatcher → OoxmlAdapter → локальный OOXML runtime.
            Миниатюры и фон слайда идут тем же маршрутом; FleetSimulator
            разделяет accepted и settled.
          </p>
          <ol className="operations">
            {history.slice(-10).reverse().map((record) => (
              <li key={record.operationId}>
                <code>{record.operationId}</code> {record.kind} · {record.status}
                {record.detail ? ` · ${record.detail}` : ''}
                {record.result && 'kind' in record.result ? ` · ${record.result.kind}` : ''}
                {record.reason ? ` · ${record.reason}` : ''}
                {record.error ? ` · ERROR ${record.error}` : ''}
              </li>
            ))}
            {history.length === 0 && <li className="muted">Операций пока нет</li>}
          </ol>

          <h3>Ограничения prototype</h3>
          <ul className="notes">
            <li>
              Патч OOXML собран из vendored TypeScript-исходников; npm-пакет
              остаётся для типов.
            </li>
            <li>
              Фоновый клик идёт через dispatcher; клики по фигурам, ссылкам и
              медиа классифицирует движок.
            </li>
            <li>
              Previous поддерживает базовый backtrack; сложные эффекты и
              медиа-восстановление ограничены.
            </li>
          </ul>
        </aside>
      </main>
    </div>
  );
}

function describe(result: CommandResult): string {
  if (!('kind' in result)) return '—';
  if (result.kind === 'opened') return 'opened';
  if (result.kind === 'closed') return 'closed';
  if (result.kind === 'queueFull') return 'queueFull';
  if (result.kind === 'cancelled') return 'cancelled';
  const outcome = result as ActionOutcome;
  return `${outcome.kind} · слайд ${outcome.beforeSlide + 1} → ${outcome.afterSlide + 1} · шаг ${outcome.beforeStep} → ${outcome.afterStep}`;
}
