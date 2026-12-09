import {
  createPptxViewer,
  renderSlideThumbnail,
  type PptxViewerInstance,
} from 'pptx-vanilla-viewer';
import * as VanillaViewer from 'pptx-vanilla-viewer';

export type EnginePhase =
  | 'idle'
  | 'loading'
  | 'ready'
  | 'running'
  | 'complete'
  | 'seeded'
  | 'error'
  | 'closed';

export type ActionKind =
  | 'animationStarted'
  | 'animationCompleted'
  | 'animationReverted'
  | 'slideChanged'
  | 'endOfShow'
  | 'held'
  | 'rejected'
  | 'cancelled'
  | 'unsupported'
  | 'error';

export interface AdapterEvent {
  type: 'loaded' | 'slide' | 'state' | 'error';
  message?: string;
}

export interface AdapterState {
  generation: number;
  loaded: boolean;
  loading: boolean;
  fileName: string | null;
  slideIndex: number;
  slideCount: number;
  stepIndex: number;
  stepCount: number | null;
  phase: EnginePhase;
  animationRunning: boolean;
  isComplete: boolean;
  isAtEnd: boolean;
  presenting: boolean;
  lastAction: string;
}

export interface ActionOutcome {
  kind: ActionKind;
  generation: number;
  beforeSlide: number;
  afterSlide: number;
  beforeStep: number;
  afterStep: number;
  reason?: string;
}

export interface Capabilities {
  open: 'implemented';
  close: 'implemented';
  nextStep: 'implemented';
  previousStep: 'implemented';
  completeCurrentStep: 'implemented';
  goToSlide: 'implemented';
  inContainerPresentation: 'local-implemented';
  animationStepObservation: 'implemented';
  hyperlinksAndTriggers: 'engine-internal';
  media: 'engine-internal';
}

interface PresentationSnapshot {
  stepIndex: number;
  stepCount: number | null;
  phase: 'idle' | 'ready' | 'running' | 'complete' | 'seeded';
  animationRunning: boolean;
  isComplete: boolean;
  isSeededCompleted: boolean;
  slideIndex: number;
  slideCount: number;
  presenting: boolean;
  endOfShow: boolean;
}

interface PendingLoad {
  generation: number;
  resolve: () => void;
  reject: (error: Error) => void;
  timer: number;
}

class LoadCancelled extends Error {
  constructor(message = 'Загрузка отменена') {
    super(message);
    this.name = 'CancelledError';
  }
}

const MAX_FILE_BYTES = 256 * 1024 * 1024;
const LOAD_TIMEOUT_MS = 60_000;
const THUMBNAIL_PREVIEW_WIDTH = 112;

/**
 * Stable host-facing adapter. All OOXML internals (store, renderer, playback,
 * vendored local API) stay inside this class; App.tsx only sees this contract.
 */
export class OoxmlAdapter {
  static readonly MAX_FILE_BYTES = MAX_FILE_BYTES;

  private host: HTMLElement | null = null;
  private thumbnailHost: HTMLElement | null = null;
  private viewer: PptxViewerInstance | null = null;
  private fileName: string | null = null;
  private generation = 0;
  private pendingLoad: PendingLoad | null = null;
  private stateTimer: number | null = null;
  private lastRuntimeSignature = '';
  private listeners = new Set<(event: AdapterEvent) => void>();
  private state: AdapterState = {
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

  /** Host routes thumbnail clicks through its CommandDispatcher. */
  onThumbnailActivate: ((index: number) => void) | null = null;
  /** Host routes background canvas clicks through its CommandDispatcher. */
  onCanvasActivate: (() => void) | null = null;

  // -- thumbnails ---------------------------------------------------------
  private thumbGeneration = 0;
  private thumbObserver: IntersectionObserver | null = null;
  private thumbModel: {
    slides: any[];
    templateElementsBySlideId: Record<string, any[]>;
    canvasSize: { width: number; height: number };
    mediaDataUrls: Map<string, string>;
    headerFooter: Record<string, unknown>;
    customProperties: unknown[];
    firstSlideNumber?: number;
    tableStyleMap?: unknown;
  } | null = null;
  private thumbNodes = new Map<number, HTMLButtonElement>();
  private thumbRendered = new Set<number>();
  private thumbQueue: number[] = [];
  private thumbPriority: number[] = [];
  private thumbPump = false;

  private canvasClickHandler = (event: MouseEvent): void => {
    if (!this.viewer || !this.onCanvasActivate) return;
    const target = event.target as HTMLElement | null;
    if (!target || !target.closest('.pptxv-stage')) return;
    // Shape-level interactions (triggers, hyperlinks, media, action buttons)
    // stay with the engine; every other slide click becomes one explicit
    // command through the host dispatcher.
    if (
      target.closest(
        '[data-pptx-action], [data-pptx-anim-trigger], [data-pptx-hyperlink], [data-pptx-media], a, button, video, audio',
      )
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    this.onCanvasActivate();
  };

  bind(host: HTMLElement, thumbnailHost: HTMLElement): void {
    if (this.host !== host) {
      this.host?.removeEventListener('click', this.canvasClickHandler, true);
      this.host = host;
      host.addEventListener('click', this.canvasClickHandler, true);
    }
    this.thumbnailHost = thumbnailHost;
  }

  subscribe(listener: (event: AdapterEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  getGeneration(): number {
    return this.generation;
  }

  getCapabilities(): Capabilities {
    return {
      open: 'implemented',
      close: 'implemented',
      nextStep: 'implemented',
      previousStep: 'implemented',
      completeCurrentStep: 'implemented',
      goToSlide: 'implemented',
      inContainerPresentation: 'local-implemented',
      animationStepObservation: 'implemented',
      hyperlinksAndTriggers: 'engine-internal',
      media: 'engine-internal',
    };
  }

  getState(): AdapterState {
    const runtime = this.readSnapshot();
    if (!runtime) {
      return { ...this.state, generation: this.generation };
    }
    return {
      ...this.state,
      generation: this.generation,
      slideIndex: runtime.slideIndex,
      slideCount: runtime.slideCount,
      stepIndex: runtime.stepIndex,
      stepCount: runtime.stepCount,
      phase: runtime.phase,
      animationRunning: runtime.animationRunning,
      isComplete: runtime.isComplete,
      isAtEnd:
        runtime.endOfShow ||
        (runtime.isComplete && runtime.slideIndex >= Math.max(0, runtime.slideCount - 1)),
      presenting: runtime.presenting,
    };
  }

  async open(bytes: Uint8Array, fileName: string): Promise<void> {
    this.validate(bytes);
    await this.close();
    const generation = ++this.generation;
    if (!this.host) {
      throw new Error('viewer host is not bound');
    }
    this.fileName = fileName;
    this.state = {
      generation,
      loaded: false,
      loading: true,
      fileName,
      slideIndex: 0,
      slideCount: 0,
      stepIndex: 0,
      stepCount: null,
      phase: 'loading',
      animationRunning: false,
      isComplete: false,
      isAtEnd: false,
      presenting: false,
      lastAction: 'loading',
    };
    this.emit({ type: 'state' });

    const loadPromise = new Promise<void>((resolve, reject) => {
      const timer = window.setTimeout(() => {
        if (this.pendingLoad?.generation === generation) {
          this.pendingLoad = null;
          reject(new Error(`Таймаут загрузки PPTX (${LOAD_TIMEOUT_MS / 1000} с)`));
        }
      }, LOAD_TIMEOUT_MS);
      this.pendingLoad = { generation, resolve, reject, timer };
    });

    let viewer: PptxViewerInstance | null = null;
    try {
      viewer = createPptxViewer(this.host, {
        source: bytes,
        editable: false,
        readOnly: true,
        showToolbar: false,
        showThumbnails: false,
        showCompatibilityToasts: false,
        allowExternalContent: false,
        googleFonts: false,
        onError: (message) => {
          if (generation !== this.generation) return;
          const error = new Error(message);
          if (this.pendingLoad?.generation === generation) {
            this.settleLoad(error);
            this.destroyViewer();
            return;
          }
          this.state.lastAction = `error: ${message}`;
          this.emit({ type: 'error', message });
          this.emit({ type: 'state' });
        },
        onLoad: () => {
          if (generation !== this.generation) return;
          this.state.loaded = true;
          this.state.loading = false;
          this.state.slideCount = viewer?.getSlideCount() ?? 0;
          this.state.slideIndex = viewer?.getCurrentSlide() ?? 0;
          this.state.phase = 'ready';
          this.state.lastAction = 'loaded';
          this.settleLoad();
          this.emit({ type: 'loaded' });
          this.emit({ type: 'state' });
        },
        onSlideChange: (index) => {
          if (generation !== this.generation) return;
          this.state.slideIndex = index;
          this.state.slideCount = viewer?.getSlideCount() ?? this.state.slideCount;
          this.state.lastAction = `slide ${index + 1}`;
          this.highlightThumbnail(index);
          this.lastRuntimeSignature = this.runtimeSignature(this.readSnapshot());
          this.emit({ type: 'slide' });
          this.emit({ type: 'state' });
          this.scheduleStateRefresh();
        },
        onHyperlinkClick: (link) => {
          if (link.url && !/^ppaction:/i.test(link.url)) {
            this.state.lastAction = `external link blocked: ${link.url.slice(0, 80)}`;
            this.emit({ type: 'state' });
            return false;
          }
          return true;
        },
      });
      this.viewer = viewer;
      await loadPromise;
      if (generation !== this.generation) {
        throw new LoadCancelled();
      }
      viewer.enterInContainerPresentation();
      const runtime = viewer.getPresentationState();
      this.state.loaded = true;
      this.state.loading = false;
      this.state.slideIndex = runtime.slideIndex;
      this.state.slideCount = runtime.slideCount;
      this.state.stepIndex = runtime.stepIndex;
      this.state.stepCount = runtime.stepCount;
      this.state.phase = runtime.phase;
      this.state.animationRunning = runtime.animationRunning;
      this.state.isComplete = runtime.isComplete;
      this.state.presenting = runtime.presenting;
      this.state.lastAction = 'ready';
      this.lastRuntimeSignature = this.runtimeSignature(runtime);
      this.emit({ type: 'state' });
      this.scheduleStateRefresh();
      this.startThumbnails(viewer, generation);
    } catch (error) {
      this.settleLoad(error instanceof Error ? error : new Error(String(error)));
      if (this.viewer === viewer) {
        this.destroyViewer();
      }
      const cancelled = error instanceof LoadCancelled;
      this.fileName = null;
      this.state.loaded = false;
      this.state.loading = false;
      this.state.fileName = null;
      this.state.phase = cancelled ? 'closed' : 'error';
      this.state.lastAction = cancelled
        ? 'closed'
        : error instanceof Error
          ? error.message
          : String(error);
      if (!cancelled) {
        this.emit({ type: 'error', message: this.state.lastAction });
      }
      this.emit({ type: 'state' });
      throw error;
    }
  }

  async close(): Promise<void> {
    const generation = ++this.generation;
    if (this.stateTimer !== null) {
      window.clearTimeout(this.stateTimer);
      this.stateTimer = null;
    }
    this.settleLoad(new LoadCancelled());
    this.clearThumbnails();
    this.destroyViewer();
    this.host?.replaceChildren();
    this.fileName = null;
    this.state = {
      generation,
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
    this.emit({ type: 'state' });
  }

  async nextStep(): Promise<ActionOutcome> {
    return this.runAction('next');
  }

  async previousStep(): Promise<ActionOutcome> {
    return this.runAction('previous');
  }

  async completeCurrentStep(): Promise<ActionOutcome> {
    return this.runAction('complete');
  }

  async goToSlide(index: number): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const generation = this.generation;
    const before = this.readSnapshot();
    try {
      viewer.goToSlide(index);
      viewer.enterInContainerPresentation();
    } catch (error) {
      return this.fail(error, before);
    }
    if (generation !== this.generation) return this.outcome('cancelled', before);
    const after = this.readSnapshot();
    const kind: ActionKind =
      after && before && after.slideIndex !== before.slideIndex ? 'slideChanged' : 'held';
    return this.finish(kind, before, after);
  }

  private async runAction(
    action: 'next' | 'previous' | 'complete',
  ): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const generation = this.generation;
    const before = this.readSnapshot();
    try {
      if (action === 'next') viewer.next();
      else if (action === 'previous') viewer.prev();
      else viewer.completeCurrentStep();
    } catch (error) {
      return this.fail(error, before);
    }
    if (generation !== this.generation) return this.outcome('cancelled', before);
    const after = this.readSnapshot();
    const kind =
      action === 'next'
        ? this.classifyNext(before, after)
        : action === 'previous'
          ? this.classifyPrevious(before, after)
          : this.classifyComplete(before, after);
    return this.finish(kind, before, after);
  }

  private classifyNext(
    before: PresentationSnapshot | null,
    after: PresentationSnapshot | null,
  ): ActionKind {
    if (!before || !after) return 'held';
    if (after.slideIndex !== before.slideIndex) return 'slideChanged';
    if (after.endOfShow && !before.endOfShow) return 'endOfShow';
    if (after.animationRunning && !before.animationRunning) return 'animationStarted';
    if (after.stepIndex > before.stepIndex) return 'animationStarted';
    if (before.animationRunning && !after.animationRunning && after.stepIndex === before.stepIndex) {
      return 'animationCompleted';
    }
    if (after.phase !== before.phase || after.stepIndex !== before.stepIndex) {
      return 'animationStarted';
    }
    return 'held';
  }

  private classifyPrevious(
    before: PresentationSnapshot | null,
    after: PresentationSnapshot | null,
  ): ActionKind {
    if (!before || !after) return 'held';
    if (after.slideIndex !== before.slideIndex) return 'slideChanged';
    if (after.stepIndex < before.stepIndex) return 'animationReverted';
    if (after.endOfShow !== before.endOfShow) return 'held';
    return 'held';
  }

  private classifyComplete(
    before: PresentationSnapshot | null,
    after: PresentationSnapshot | null,
  ): ActionKind {
    if (!before || !after) return 'held';
    if (before.animationRunning && !after.animationRunning) return 'animationCompleted';
    return 'held';
  }

  private finish(
    kind: ActionKind,
    before: PresentationSnapshot | null,
    after: PresentationSnapshot | null,
  ): ActionOutcome {
    const outcome: ActionOutcome = {
      kind,
      generation: this.generation,
      beforeSlide: before?.slideIndex ?? 0,
      afterSlide: after?.slideIndex ?? before?.slideIndex ?? 0,
      beforeStep: before?.stepIndex ?? 0,
      afterStep: after?.stepIndex ?? before?.stepIndex ?? 0,
    };
    this.state.lastAction = kind;
    this.lastRuntimeSignature = this.runtimeSignature(after);
    this.emit({ type: 'state' });
    this.scheduleStateRefresh();
    return outcome;
  }

  private fail(error: unknown, before: PresentationSnapshot | null): ActionOutcome {
    const message = error instanceof Error ? error.message : String(error);
    this.state.lastAction = `error: ${message}`;
    this.emit({ type: 'error', message });
    this.emit({ type: 'state' });
    return {
      ...this.outcome('error', before),
      reason: message,
    };
  }

  private outcome(
    kind: ActionKind,
    before: PresentationSnapshot | null = null,
    reason?: string,
  ): ActionOutcome {
    const snapshot = this.readSnapshot() ?? before;
    return {
      kind,
      generation: this.generation,
      beforeSlide: before?.slideIndex ?? snapshot?.slideIndex ?? 0,
      afterSlide: snapshot?.slideIndex ?? 0,
      beforeStep: before?.stepIndex ?? snapshot?.stepIndex ?? 0,
      afterStep: snapshot?.stepIndex ?? 0,
      ...(reason ? { reason } : {}),
    };
  }

  private readSnapshot(): PresentationSnapshot | null {
    const viewer = this.viewer;
    if (!viewer) return null;
    try {
      return viewer.getPresentationState();
    } catch {
      return null;
    }
  }

  private validate(bytes: Uint8Array): void {
    if (bytes.byteLength === 0) {
      throw new Error('Файл пуст');
    }
    if (bytes.byteLength > MAX_FILE_BYTES) {
      throw new Error(`Файл больше ${MAX_FILE_BYTES / (1024 * 1024)} МБ`);
    }
    if (bytes[0] !== 0x50 || bytes[1] !== 0x4b || bytes[2] !== 0x03 || bytes[3] !== 0x04) {
      throw new Error('Это не ZIP-контейнер PPTX');
    }
  }

  private settleLoad(error?: Error): void {
    const pending = this.pendingLoad;
    if (!pending) return;
    this.pendingLoad = null;
    window.clearTimeout(pending.timer);
    if (error) pending.reject(error);
    else pending.resolve();
  }

  private destroyViewer(): void {
    const viewer = this.viewer;
    this.viewer = null;
    if (!viewer) return;
    try {
      viewer.destroy();
    } catch {
      // close is idempotent; a partially constructed viewer may already be gone
    }
  }

  // -- thumbnails ---------------------------------------------------------

  private startThumbnails(viewer: PptxViewerInstance, generation: number): void {
    if (!this.thumbnailHost) return;
    this.clearThumbnails();
    this.thumbGeneration = generation;
    const model = viewer.getDeckThumbnailModel() as typeof this.thumbModel;
    if (!model || model.slides.length === 0) return;
    this.thumbModel = model;
    const count = model.slides.length;
    const observer = typeof IntersectionObserver === 'function'
      ? new IntersectionObserver(
          (entries) => {
            for (const entry of entries) {
              if (!entry.isIntersecting) continue;
              const index = Number((entry.target as HTMLElement).dataset.index);
              if (Number.isInteger(index)) this.enqueueThumbnail(index, false);
            }
          },
          { root: this.thumbnailHost, rootMargin: '200px 0px' },
        )
      : null;
    this.thumbObserver = observer;
    for (let index = 0; index < count; index += 1) {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'thumb';
      button.dataset.index = String(index);
      button.title = `Слайд ${index + 1}`;
      button.addEventListener('click', () => {
        if (this.onThumbnailActivate) this.onThumbnailActivate(index);
      });
      this.thumbnailHost.appendChild(button);
      this.thumbNodes.set(index, button);
      observer?.observe(button);
    }
    const current = viewer.getPresentationState().slideIndex;
    this.highlightThumbnail(current);
    this.enqueueThumbnail(current, true);
    this.enqueueThumbnail(current + 1, true);
    this.enqueueThumbnail(current - 1, false);
    if (!observer) {
      // No IntersectionObserver (very old WebView2): render a bounded window.
      for (let i = 0; i < Math.min(count, 12); i += 1) this.enqueueThumbnail(i, false);
    }
    void this.pumpThumbnails();
  }

  private enqueueThumbnail(index: number, priority: boolean): void {
    if (index < 0 || index >= (this.thumbModel?.slides.length ?? 0)) return;
    if (this.thumbRendered.has(index)) return;
    const list = priority ? this.thumbPriority : this.thumbQueue;
    if (list.includes(index) || this.thumbPriority.includes(index) || this.thumbQueue.includes(index)) {
      return;
    }
    list.push(index);
    void this.pumpThumbnails();
  }

  private async pumpThumbnails(): Promise<void> {
    if (this.thumbPump) return;
    const generation = this.thumbGeneration;
    this.thumbPump = true;
    try {
      while (generation === this.thumbGeneration) {
        const index = this.thumbPriority.shift() ?? this.thumbQueue.shift();
        if (index === undefined) break;
        if (this.thumbRendered.has(index)) continue;
        await this.renderThumbnail(index, generation);
        if (generation !== this.thumbGeneration) break;
      }
    } finally {
      this.thumbPump = false;
      if (
        generation === this.thumbGeneration &&
        (this.thumbPriority.length > 0 || this.thumbQueue.length > 0)
      ) {
        void this.pumpThumbnails();
      }
    }
  }

  private async renderThumbnail(index: number, generation: number): Promise<void> {
    const model = this.thumbModel;
    const host = this.thumbNodes.get(index);
    if (!model || !host || generation !== this.thumbGeneration) return;
    const slide = model.slides[index];
    if (!slide) return;
    // Do not compete with a running slide animation: thumbnail DOM/image work
    // waits for a short bounded window, then proceeds for very long loops.
    const waitUntil = performance.now() + 2000;
    while (
      generation === this.thumbGeneration &&
      performance.now() < waitUntil &&
      this.readSnapshot()?.animationRunning
    ) {
      await new Promise<void>((resolve) => window.setTimeout(resolve, 100));
    }
    if (generation !== this.thumbGeneration || !host.isConnected) return;
    // Yield between thumbnails so opening the deck and navigation stay smooth.
    await new Promise<void>((resolve) => window.setTimeout(resolve, 0));
    if (generation !== this.thumbGeneration || !host.isConnected) return;
    try {
      const rendered = renderSlideThumbnail({
        document,
        slide: slide as never,
        templateElements: (model.templateElementsBySlideId[slide.id] ?? []) as never,
        canvasSize: model.canvasSize,
        mediaDataUrls: model.mediaDataUrls,
        headerFooter: model.headerFooter as never,
        customProperties: model.customProperties as never,
        firstSlideNumber: model.firstSlideNumber,
        tableStyleMap: model.tableStyleMap as never,
        slides: model.slides as never,
        previewWidth: THUMBNAIL_PREVIEW_WIDTH,
      });
      host.replaceChildren(rendered);
      host.dataset.ready = 'true';
      this.thumbRendered.add(index);
    } catch (error) {
      host.dataset.failed = 'true';
      host.title = `Слайд ${index + 1}: ошибка предпросмотра`;
      this.emit({
        type: 'error',
        message: `thumbnail ${index + 1}: ${error instanceof Error ? error.message : String(error)}`,
      });
    }
  }

  private highlightThumbnail(index: number): void {
    for (const [i, node] of this.thumbNodes) {
      node.classList.toggle('active', i === index);
    }
  }

  private clearThumbnails(): void {
    this.thumbGeneration += 1;
    this.thumbObserver?.disconnect();
    this.thumbObserver = null;
    this.thumbModel = null;
    this.thumbQueue = [];
    this.thumbPriority = [];
    this.thumbRendered.clear();
    this.thumbNodes.clear();
    if (this.thumbnailHost) {
      const disposeStage = (
        VanillaViewer as unknown as {
          disposePptxRenderStage?: (root: HTMLElement) => void;
        }
      ).disposePptxRenderStage;
      for (const node of this.thumbnailHost.querySelectorAll<HTMLElement>('.thumb')) {
        disposeStage?.(node);
      }
      this.thumbnailHost.replaceChildren();
    }
  }

  private scheduleStateRefresh(): void {
    if (this.stateTimer !== null || !this.viewer) return;
    this.stateTimer = window.setTimeout(() => {
      this.stateTimer = null;
      if (!this.viewer) return;
      const runtime = this.readSnapshot();
      const signature = this.runtimeSignature(runtime);
      if (signature !== this.lastRuntimeSignature) {
        this.lastRuntimeSignature = signature;
        this.emit({ type: 'state' });
      }
      if (runtime?.animationRunning) {
        this.scheduleStateRefresh();
      }
    }, 120);
  }

  private runtimeSignature(runtime: PresentationSnapshot | null): string {
    if (!runtime) return 'none';
    return [
      runtime.phase,
      runtime.stepIndex,
      runtime.stepCount ?? '?',
      runtime.animationRunning ? 'running' : 'still',
      runtime.isComplete ? 'complete' : 'more',
      runtime.slideIndex,
    ].join(':');
  }

  private emit(event: AdapterEvent): void {
    for (const listener of this.listeners) listener(event);
  }
}
