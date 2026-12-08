import { useEffect, useRef, useState, type ChangeEvent } from 'react';
import { OoxmlAdapter, type AdapterEvent, type AdapterState, type ActionOutcome } from './engine/OoxmlAdapter';
import { CommandDispatcher, FleetSimulator, type CommandRecord } from './engine/CommandDispatcher';

const initialAdapterState: AdapterState = {
  loaded: false,
  fileName: null,
  slideIndex: 0,
  slideCount: 0,
  presenting: false,
  animationComplete: false,
  lastAction: 'idle',
};

export default function App() {
  const viewerHost = useRef<HTMLDivElement>(null);
  const thumbsHost = useRef<HTMLDivElement>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const [adapter] = useState(() => new OoxmlAdapter());
  const [dispatcher] = useState(() => new CommandDispatcher(new FleetSimulator()));
  const [state, setState] = useState<AdapterState>(initialAdapterState);
  const [history, setHistory] = useState<CommandRecord[]>([]);
  const [lastOutcome, setLastOutcome] = useState<string>('—');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!viewerHost.current || !thumbsHost.current) return;
    adapter.bind(viewerHost.current, thumbsHost.current);
    adapter.onThumbnailActivate = (index) => {
      void dispatchThumbnail(index);
    };
    const unsubscribe = adapter.subscribe((event: AdapterEvent) => {
      setState(adapter.getState());
      if (event.type === 'error') setError(event.message);
    });
    const unsubscribeDispatcher = dispatcher.subscribe(setHistory);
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
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) {
        return;
      }
      if (event.key === 'ArrowRight' || event.key === 'PageDown') {
        event.preventDefault();
        void dispatchNext();
      } else if (event.key === 'ArrowLeft' || event.key === 'PageUp') {
        event.preventDefault();
        void dispatchPrevious();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  async function dispatchNext(): Promise<void> {
    if (!adapter.getState().loaded) return;
    setBusy(true);
    const record = await dispatcher.dispatch('next', undefined, () => adapter.nextStep());
    setBusy(false);
    if (record.result && 'kind' in record.result) setLastOutcome(describe(record.result as ActionOutcome));
    setState(adapter.getState());
  }

  async function dispatchPrevious(): Promise<void> {
    if (!adapter.getState().loaded) return;
    setBusy(true);
    const record = await dispatcher.dispatch('previous', undefined, () => adapter.previousStep());
    setBusy(false);
    if (record.result && 'kind' in record.result) setLastOutcome(describe(record.result as ActionOutcome));
    setState(adapter.getState());
  }

  async function dispatchThumbnail(index: number): Promise<void> {
    if (!adapter.getState().loaded) return;
    setBusy(true);
    const record = await dispatcher.dispatch('thumbnail', `slide ${index + 1}`, () =>
      adapter.goToSlide(index),
    );
    setBusy(false);
    if (record.result && 'kind' in record.result) setLastOutcome(describe(record.result as ActionOutcome));
    setState(adapter.getState());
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
    if (file.size > 256 * 1024 * 1024) {
      setError('Файл больше 256 МБ');
      return;
    }
    setBusy(true);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const record = await dispatcher.dispatch('open', file.name, async () => {
        await adapter.open(bytes, file.name);
        return { kind: 'opened' as const };
      });
      if (record.error) setError(record.error);
      setState(adapter.getState());
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function closePresentation(): Promise<void> {
    setBusy(true);
    await dispatcher.dispatch('close', undefined, async () => {
      await adapter.close();
      return { kind: 'closed' as const };
    });
    setBusy(false);
    setState(adapter.getState());
    setLastOutcome('—');
  }

  const caps = adapter.getCapabilities();
  const slideLabel = state.loaded ? `${state.slideIndex + 1} / ${state.slideCount}` : '—';
  const animationLabel = !state.loaded
    ? '—'
    : state.animationComplete
      ? 'шаги завершены'
      : 'есть шаги / неизвестно';

  return (
    <div className="app" data-office-theme="dark">
      <header className="topbar">
        <div>
          <h1>Presentator OOXML Feasibility</h1>
          <p>Изолированный прототип Architecture v2 · пакет №2</p>
        </div>
        <div className="actions">
          <input
            ref={fileInput}
            type="file"
            accept=".pptx,.ppsx,.potx,.pptm"
            onChange={(event) => void onPick(event)}
            hidden
          />
          <button disabled={busy} onClick={() => fileInput.current?.click()}>
            Открыть PPTX
          </button>
          <button disabled={!state.loaded || busy} onClick={() => void closePresentation()}>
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
                <strong>Откройте локальный PPTX</strong>
                <span>Файл не загружается в сеть. Node.js для запуска не нужен.</span>
              </div>
            )}
          </div>

          <nav className="nav-bar" aria-label="Навигация по презентации">
            <button disabled={!state.loaded || busy} onClick={() => void dispatchPrevious()}>
              ◀ Previous
            </button>
            <span className="counter">{slideLabel}</span>
            <button disabled={!state.loaded || busy} onClick={() => void dispatchNext()}>
              Next ▶
            </button>
            <span className="animation-state">{animationLabel}</span>
          </nav>

          <div className="thumbs" ref={thumbsHost} aria-label="Миниатюры слайдов" />
        </section>

        <aside className="diagnostics">
          <h2>Диагностика</h2>
          {error && <div className="error-box">{error}</div>}
          <dl>
            <dt>Адаптер</dt>
            <dd>{busy ? 'выполняется команда' : 'готов'}</dd>
            <dt>Последнее действие</dt>
            <dd>{lastOutcome}</dd>
            <dt>Состояние движка</dt>
            <dd>{state.lastAction}</dd>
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
            Input → CommandDispatcher → OOXML Adapter. FleetSimulator получает
            каждую OperationId ровно один раз.
          </p>
          <ol className="operations">
            {history.slice(-8).reverse().map((record) => (
              <li key={record.operationId}>
                <code>{record.operationId}</code> {record.kind}
                {record.detail ? ` · ${record.detail}` : ''}
                {record.error ? ` · ERROR ${record.error}` : ''}
                {record.result && 'kind' in record.result ? ` · ${record.result.kind}` : ''}
              </li>
            ))}
            {history.length === 0 && <li className="muted">Операций пока нет</li>}
          </ol>

          <h3>Ограничения prototype</h3>
          <ul className="notes">
            <li>
              In-container показ использует внутренний флаг store; публичный API
              входит в browser Fullscreen. Это требует upstream API.
            </li>
            <li>
              Клик по слайду обрабатывается самим движком и не проходит через
              CommandDispatcher.
            </li>
            <li>
              Индикатор шага показывает только «завершено/не завершено»:
              публичного step/total API нет.
            </li>
          </ul>
        </aside>
      </main>
    </div>
  );
}

function describe(outcome: ActionOutcome): string {
  if (outcome.kind === 'error') return `error: ${outcome.error ?? 'unknown'}`;
  return `${outcome.kind} · slide ${outcome.beforeSlide + 1} → ${outcome.afterSlide + 1}`;
}
