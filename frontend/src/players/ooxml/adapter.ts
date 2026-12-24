import { createPptxViewer, type PptxViewerInstance } from 'pptx-vanilla-viewer';
import { OoxmlInteractionMap } from './interactions';
import type {
  ActionKind,
  ActionOutcome,
  AdapterState,
  EmbeddedMedia,
  EmbeddedMediaControl,
  InteractiveRegion,
  InteractiveRegionId,
  InteractiveTrigger,
  TriggerIdentity,
  MediaIdentity,
  MediaTelemetry,
  OoxmlCapabilities,
  OoxmlMediaObservation,
  PresentationSnapshot,
} from './types';

const MAX_FILE_BYTES = 256 * 1024 * 1024;
const LOAD_TIMEOUT_MS = 60_000;
const MEDIA_EVENTS = ['play', 'pause', 'ended', 'timeupdate'] as const;

interface PendingLoad {
  generation: number;
  resolve: () => void;
  reject: (error: Error) => void;
  timer: number;
}

class LoadCancelled extends Error {
  constructor() {
    super('Загрузка PPTX отменена');
    this.name = 'CancelledError';
  }
}

export class OoxmlAdapter {
  static readonly MAX_FILE_BYTES = MAX_FILE_BYTES;

  private readonly createViewer: typeof createPptxViewer;
  private host: HTMLElement | null = null;
  private viewer: PptxViewerInstance | null = null;
  private cleanupError: Error | null = null;
  private generation = 0;
  private pendingLoad: PendingLoad | null = null;
  private stateTimer: number | null = null;
  private lastRuntimeSignature = '';
  private actionStartedAt = 0;
  private interactions: OoxmlInteractionMap | null = null;
  private interactiveRegions: readonly InteractiveRegion[] = [];
  private interactiveTriggers: readonly InteractiveTrigger[] = [];
  private embeddedMedia: readonly EmbeddedMedia[] = [];
  private trackedMedia = new Set<HTMLMediaElement>();
  private lastMediaSignature = '';
  private suppressAutoMedia = false;
  private mediaProbeAt = 0;
  private allowedMediaPlay = new WeakSet<HTMLMediaElement>();
  private listeners = new Set<(mediaOnly?: boolean) => void>();
  private state: AdapterState = {
    generation: 0,
    loaded: false,
    loading: false,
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
    media: [],
  };

  constructor(createViewer: typeof createPptxViewer = createPptxViewer) {
    this.createViewer = createViewer;
  }

  onCanvasActivate: (() => void) | null = null;
  onExternalLinkBlocked: (() => void) | null = null;
  onInteractiveRegion: ((region: InteractiveRegionId) => void) | null = null;
  onInteractiveTrigger: ((trigger: TriggerIdentity) => void) | null = null;
  onMediaInteraction: ((media: EmbeddedMedia, control: EmbeddedMediaControl) => void) | null = null;
  onProbeRegions: ((regions: import('./types').OoxmlProbeRegion[]) => void) | null = null;

  private mediaEventHandler = (event: Event): void => {
    if (!(event.target instanceof HTMLMediaElement) || !this.viewer) return;
    const player = event.target;
    if (event.type === 'play' && !this.allowedMediaPlay.has(player)) {
      const auto = this.interactions?.mediaEntries().some((entry) =>
        findMediaElementByElementId(entry.elementId, this.host) === player
          && ['auto', 'sequence'].includes(entry.media.start_mode),
      ) ?? false;
      if (!auto) {
        event.preventDefault();
        event.stopImmediatePropagation();
        player.pause();
        return;
      }
    }
    this.emit(true);
    const now = performance.now();
    if (now - this.mediaProbeAt >= 500) {
      this.mediaProbeAt = now;
      this.onProbeRegions?.(this.interactions?.probeRegions() ?? []);
    }
  };

  private interactionClickHandler = (event: MouseEvent): void => {
    if (!this.viewer) return;
    if (this.onProbeRegions) {
      const element = event.target instanceof HTMLElement ? event.target : null;
      this.onProbeRegions([{
        shape_id: 0,
        matched: false,
        action: 'capture_target',
        target: `${element?.tagName ?? 'none'}:${element?.closest<HTMLElement>('[data-element-id]')?.dataset.elementId ?? ''}:aria=${element?.closest('[aria-hidden="true"]') !== null}:pointer=${element ? window.getComputedStyle(element).pointerEvents : ''}`,
        text: (element?.textContent ?? '').trim().slice(0, 200),
        x: event.clientX,
        y: event.clientY,
      }]);
    }
    let media = this.interactions?.resolveMedia(event.target, event.clientX, event.clientY);
    if (!media && event.target instanceof Element) {
      this.refreshInteractions();
      media = this.interactions?.resolveMedia(event.target, event.clientX, event.clientY);
    }
    if (media && this.onMediaInteraction) {
      event.preventDefault();
      event.stopImmediatePropagation();
      this.onProbeRegions?.([]);
      this.onMediaInteraction(media, this.toggleControl(media.id));
      return;
    }
    let region = this.interactions?.resolve(event.target, event.clientX, event.clientY);
    if (!region && event.target instanceof Element) {
      this.refreshInteractions();
      region = this.interactions?.resolve(event.target, event.clientX, event.clientY);
    }
    if (this.onProbeRegions) {
      this.onProbeRegions([{
        shape_id: region?.shape_id ?? 0,
        matched: region !== null && region !== undefined,
        action: 'capture_resolution',
        target: region?.action.action ?? this.interactions?.resolutionReason ?? 'none',
        text: '',
        x: event.clientX,
        y: event.clientY,
      }]);
    }
    if (region) {
      event.preventDefault();
      event.stopImmediatePropagation();
      this.onProbeRegions?.([]);
      this.onInteractiveRegion?.(region);
      return;
    }
    let trigger = this.interactions?.resolveTrigger(event.target, event.clientX, event.clientY);
    if (this.onProbeRegions && !trigger) {
      this.onProbeRegions([{
        shape_id: 0,
        matched: false,
        action: 'trigger_resolution',
        target: this.interactions?.triggerDiagnostics(event.target, event.clientX, event.clientY) ?? 'no_map',
        text: '',
        x: event.clientX,
        y: event.clientY,
      }]);
    }
    if (!trigger && event.target instanceof Element) {
      this.refreshInteractions();
      trigger = this.interactions?.resolveTrigger(event.target, event.clientX, event.clientY);
    }
    if (!trigger) {
      if (this.onProbeRegions) {
        this.onProbeRegions([{
          shape_id: 0,
          matched: false,
          action: 'trigger_unresolved',
          target: this.interactions?.triggerDiagnostics(event.target, event.clientX, event.clientY) ?? 'no_map',
          text: '',
          x: event.clientX,
          y: event.clientY,
        }]);
      }
      if (this.interactions?.hasTriggerTarget(event.target)) {
        event.preventDefault();
        event.stopImmediatePropagation();
        this.onProbeRegions?.([{
          shape_id: 0,
          matched: false,
          action: 'trigger_blocked',
          target: 'visibility_or_z_order',
          text: '',
          x: event.clientX,
          y: event.clientY,
        }]);
      }
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    if (this.onInteractiveTrigger) this.onInteractiveTrigger(trigger);
  };

  private canvasClickHandler = (event: MouseEvent): void => {
    if (!this.viewer || !this.onCanvasActivate) return;
    const target = event.target as HTMLElement | null;
    if (!target?.closest('.pptxv-stage')) return;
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

  bind(host: HTMLElement): void {
    if (this.host === host) return;
    this.host?.removeEventListener('click', this.interactionClickHandler, true);
    this.host?.removeEventListener('click', this.canvasClickHandler, true);
    for (const type of MEDIA_EVENTS) this.host?.removeEventListener(type, this.mediaEventHandler, true);
    this.host = host;
    host.addEventListener('click', this.interactionClickHandler, true);
    host.addEventListener('click', this.canvasClickHandler, true);
    for (const type of MEDIA_EVENTS) host.addEventListener(type, this.mediaEventHandler, true);
  }

  subscribe(listener: (mediaOnly?: boolean) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  getCapabilities(): OoxmlCapabilities {
    return {
      render: 'supported',
      basic_navigation: 'supported',
      animation_playback: 'supported',
      animation_step_completion: 'supported',
      previous_step: 'partial',
      go_to_slide: 'supported',
      embedded_media: 'partial',
      internal_hyperlinks: 'supported',
      triggers: 'supported',
    };
  }

  getState(): AdapterState {
    const runtime = this.readSnapshot();
    if (!runtime) return { ...this.state, generation: this.generation, media: this.readMediaTelemetry() };
    return {
      ...this.state,
      media: this.readMediaTelemetry(),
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

  async open(
    bytes: Uint8Array,
    targetSlide?: number,
    targetClick?: number,
    interactiveRegions: readonly InteractiveRegion[] = [],
    interactiveTriggers: readonly InteractiveTrigger[] = [],
    embeddedMedia: readonly EmbeddedMedia[] = [],
  ): Promise<void> {
    this.validate(bytes);
    await this.close();
    this.interactiveRegions = interactiveRegions;
    this.interactiveTriggers = interactiveTriggers;
    this.embeddedMedia = embeddedMedia;
    const generation = ++this.generation;
    if (!this.host) throw new Error('OOXML viewer host is not bound');
    this.state = {
      generation,
      loaded: false,
      loading: true,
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
      media: [],
    };
    this.emit();

    const loadPromise = new Promise<void>((resolve, reject) => {
      const timer = window.setTimeout(() => {
        if (this.pendingLoad?.generation === generation) {
          this.pendingLoad = null;
          reject(new Error('Таймаут загрузки PPTX (60 с)'));
        }
      }, LOAD_TIMEOUT_MS);
      this.pendingLoad = { generation, resolve, reject, timer };
    });
    const loadOutcome = loadPromise.then(
      () => null,
      (error: unknown) => error instanceof Error ? error : new Error(String(error)),
    );

    let viewer: PptxViewerInstance | null = null;
    try {
      viewer = this.createViewer(this.host, {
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
          this.state.phase = 'error';
          this.state.lastAction = `error: ${message}`;
          this.emit();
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
        },
        onSlideChange: (index) => {
          if (generation !== this.generation) return;
          this.stopMedia();
          this.state.slideIndex = index;
          this.state.slideCount = viewer?.getSlideCount() ?? this.state.slideCount;
          this.state.lastAction = `slide ${index + 1}`;
          this.lastRuntimeSignature = this.runtimeSignature(this.readSnapshot());
          this.refreshInteractions();
          this.ensureAutoplay();
          this.emit();
          this.scheduleStateRefresh();
        },
        onHyperlinkClick: (link) => {
          if (link.url && !/^ppaction:/i.test(link.url)) this.onExternalLinkBlocked?.();
          return false;
        },
      });
      this.viewer = viewer;
      const loadError = await loadOutcome;
      if (loadError) throw loadError;
      if (generation !== this.generation) throw new LoadCancelled();
      viewer.enterInContainerPresentation();
      if (targetSlide !== undefined && targetSlide > 1) {
        viewer.goToSlide(targetSlide - 1);
        viewer.enterInContainerPresentation();
      }
      if (targetClick !== undefined && targetClick > 0) {
        const slide = viewer.getPresentationState().slideIndex;
        const limit = Math.min(4096, targetClick * 2 + 32);
        for (let index = 0; index < limit; index += 1) {
          const current = viewer.getPresentationState();
          if (current.slideIndex !== slide || current.stepIndex >= targetClick) break;
          viewer.next();
        }
        if (viewer.getPresentationState().slideIndex !== slide) {
          throw new Error('Не удалось восстановить animation step без смены слайда');
        }
      }
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
      });
      if (generation !== this.generation) throw new LoadCancelled();
      const stage = this.host.querySelector<HTMLElement>('.pptxv-stage');
      const bounds = stage?.getBoundingClientRect();
      if (!stage || !bounds || bounds.width < 1 || bounds.height < 1 || !stage.children.length) {
        throw new Error('OOXML не подтвердил отображение первого слайда');
      }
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
      this.refreshInteractions();
      this.ensureAutoplay();
      this.emit();
      this.scheduleStateRefresh();
    } catch (error) {
      this.settleLoad(error instanceof Error ? error : new Error(String(error)));
      let cleanupFailure = this.cleanupError;
      if (viewer === null) {
        cleanupFailure ??= new Error('OOXML viewer constructor did not return an instance; release unconfirmed');
        this.cleanupError = cleanupFailure;
      }
      if (this.viewer === viewer) {
        try {
          this.destroyViewer();
        } catch (cause) {
          cleanupFailure = cause instanceof Error ? cause : new Error(String(cause));
        }
      }
      const cancelled = error instanceof LoadCancelled || (error as Error)?.name === 'CancelledError';
      this.state.loaded = false;
      this.state.loading = false;
      this.state.phase = cancelled && !cleanupFailure ? 'closed' : 'error';
      this.state.lastAction = cleanupFailure
        ? `error: ${cleanupFailure.message}`
        : cancelled
          ? 'closed'
          : error instanceof Error
            ? error.message
            : String(error);
      this.emit();
      if (cleanupFailure) {
        const original = error instanceof Error ? error.message : String(error);
        throw new Error(`${original}; PSE cleanup: ${cleanupFailure.message}`);
      }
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
    let failure = this.cleanupError;
    try {
      this.destroyViewer();
    } catch (error) {
      failure = error instanceof Error ? error : new Error(String(error));
    }
    try {
      this.host?.replaceChildren();
    } catch (error) {
      failure ??= error instanceof Error ? error : new Error(String(error));
    }
    this.interactions = null;
    this.interactiveRegions = [];
    this.interactiveTriggers = [];
    this.embeddedMedia = [];
    this.trackedMedia.clear();
    this.lastMediaSignature = '';
    this.state = {
      generation,
      loaded: false,
      loading: false,
      slideIndex: 0,
      slideCount: 0,
      stepIndex: 0,
      stepCount: null,
      phase: failure ? 'error' : 'closed',
      animationRunning: false,
      isComplete: true,
      isAtEnd: true,
      presenting: false,
      lastAction: failure ? `error: ${failure.message}` : 'closed',
      media: [],
    };
    if (failure) {
      this.cleanupError = failure;
    }
    this.emit();
    if (failure) throw failure;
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

  async goToSlide(index: number, suppressAutoMedia = false): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const generation = this.generation;
    this.actionStartedAt = performance.now();
    const before = this.readSnapshot();
    try {
      this.suppressAutoMedia = suppressAutoMedia;
      viewer.goToSlide(index);
      viewer.enterInContainerPresentation();
    } catch (error) {
      return this.fail(error, before);
    } finally {
      this.suppressAutoMedia = false;
    }
    if (generation !== this.generation) return this.outcome('cancelled', before);
    const after = this.readSnapshot();
    const kind: ActionKind =
      after && before && after.slideIndex !== before.slideIndex ? 'slideChanged' : 'held';
    return this.finish(kind, before, after);
  }

  async activateTrigger(identity: TriggerIdentity): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const metadata = this.interactiveTriggers.filter(
      (trigger) =>
        trigger.id.slide_number === identity.slide_number &&
        trigger.id.shape_id === identity.shape_id &&
        trigger.id.sequence_id === identity.sequence_id,
    );
    if (metadata.length === 0) return this.outcome('unsupported');
    const generation = this.generation;
    this.actionStartedAt = performance.now();
    const before = this.readSnapshot();
    const elementId = this.interactions?.elementIdForTrigger(identity);
    if (!elementId) return this.outcome('unsupported', before);
    let played: 'played' | 'held' | 'unsupported';
    try {
      played = viewer.activateInteractiveTrigger(
        elementId,
        identity.group_index,
        metadata.length,
        metadata[0].restartable,
      );
    } catch (error) {
      return this.fail(error, before);
    }
    if (generation !== this.generation) return this.outcome('cancelled', before);
    const after = this.readSnapshot();
    this.refreshInteractions();
    return this.finish(played === 'played' ? 'triggerStarted' : played === 'held' ? 'held' : 'unsupported', before, after);
  }

  async controlMedia(identity: MediaIdentity, control: EmbeddedMediaControl): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const metadata = this.embeddedMedia.find(
      (media) => JSON.stringify(media.id) === JSON.stringify(identity),
    );
    if (!metadata || metadata.id.slide_number !== viewer.getCurrentSlide() + 1) {
      return this.outcome('unsupported');
    }
    const elementId = this.interactions?.elementIdForMedia(identity);
    const player = elementId ? findMediaElementByElementId(elementId, this.host) : undefined;
    if (!elementId || !player) return this.outcome('unsupported');
    const generation = this.generation;
    this.actionStartedAt = performance.now();
    const before = this.readSnapshot();
    try {
      if (control === 'restart') {
        player.pause();
        player.currentTime = 0;
        await this.playMedia(player);
      } else if (control === 'play' || control === 'resume') {
        await this.playMedia(player);
      } else if (control === 'pause') {
        player.pause();
      } else if (control === 'mute' || control === 'unmute') {
        player.muted = control === 'mute';
      } else {
        player.pause();
        player.currentTime = 0;
      }
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      this.allowedMediaPlay.delete(player);
      if (generation !== this.generation || !player.isConnected) {
        return this.outcome('cancelled', before);
      }
      const playing = !player.paused && !player.ended;
      if ((control === 'play' || control === 'resume' || control === 'restart') && !playing) {
        throw new Error('OOXML media не подтвердило playing state');
      }
      if ((control === 'pause' || control === 'stop') && playing) {
        throw new Error('OOXML media не подтвердило остановку');
      }
      const outcome = this.finish('mediaApplied', before, this.readSnapshot());
      outcome.media = this.mediaObservation(identity, control);
      return outcome;
    } catch (error) {
      this.allowedMediaPlay.delete(player);
      const outcome = this.fail(error, before);
      outcome.media = this.mediaObservation(identity, control);
      return outcome;
    }
  }

  private toggleControl(identity: MediaIdentity): EmbeddedMediaControl {
    const elementId = this.interactions?.elementIdForMedia(identity);
    const player = elementId ? findMediaElementByElementId(elementId, this.host) : undefined;
    return player && !player.paused && !player.ended ? 'pause' : 'play';
  }

  private mediaObservation(
    identity: MediaIdentity,
    control: EmbeddedMediaControl,
  ): OoxmlMediaObservation | undefined {
    const elementId = this.interactions?.elementIdForMedia(identity);
    const player = elementId ? findMediaElementByElementId(elementId, this.host) : undefined;
    if (!player) return undefined;
    return {
      media: identity,
      control,
      playing: !player.paused && !player.ended,
      position_ms: Math.max(0, Math.round(player.currentTime * 1000)),
      ...(Number.isFinite(player.duration)
        ? { duration_ms: Math.max(0, Math.round(player.duration * 1000)) }
        : {}),
      muted: player.muted,
    };
  }

  private readMediaTelemetry(): MediaTelemetry[] {
    if (!this.interactions) return [];
    const result: MediaTelemetry[] = [];
    for (const entry of this.interactions.mediaEntries()) {
      const player = findMediaElementByElementId(entry.elementId, this.host);
      if (!player) continue;
      result.push({
        media: entry.media,
        elementId: entry.elementId,
        playing: !player.paused && !player.ended,
        positionMs: Math.max(0, Math.round(player.currentTime * 1000)),
        ...(Number.isFinite(player.duration)
          ? { durationMs: Math.max(0, Math.round(player.duration * 1000)) }
          : {}),
        muted: player.muted,
        volume: player.volume,
        readyState: player.readyState,
        ended: player.ended,
      });
    }
    return result;
  }

  private async playMedia(player: HTMLMediaElement): Promise<void> {
    this.allowedMediaPlay.add(player);
    try {
      await player.play();
    } finally {
      this.allowedMediaPlay.delete(player);
    }
  }

  private ensureAutoplay(): void {
    if (!this.interactions) return;
    for (const entry of this.interactions.mediaEntries()) {
      const player = findMediaElementByElementId(entry.elementId, this.host);
      if (!player) continue;
      const auto = ['auto', 'sequence'].includes(entry.media.start_mode) && !this.suppressAutoMedia;
      player.autoplay = auto;
      if (!auto) {
        player.pause();
        continue;
      }
      if (player.paused) void this.playMedia(player).catch(() => this.emit(true));
    }
  }

  private stopMedia(): Error | null {
    const players = new Set(this.trackedMedia);
    if (this.host) {
      for (const player of this.host.querySelectorAll<HTMLMediaElement>('video,audio')) {
        players.add(player);
      }
    }
    let failure: Error | null = null;
    for (const player of players) {
      try {
        player.pause();
      } catch (error) {
        failure ??= error instanceof Error ? error : new Error(String(error));
      }
      try {
        player.currentTime = 0;
      } catch (error) {
        failure ??= error instanceof Error ? error : new Error(String(error));
      }
    }
    this.trackedMedia.clear();
    this.lastMediaSignature = '';
    return failure;
  }

  private async runAction(action: 'next' | 'previous' | 'complete'): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return this.outcome('unsupported');
    const generation = this.generation;
    this.actionStartedAt = performance.now();
    const before = this.readSnapshot();
    try {
      if (action === 'next') viewer.next();
      else if (action === 'previous') {
        viewer.prev();
        const reverse = this.readSnapshot();
        if (
          before &&
          reverse &&
          reverse.slideIndex !== before.slideIndex &&
          reverse.isSeededCompleted
        ) {
          // Единая межслайдовая Previous semantics: Native и OOXML открывают
          // предыдущий слайд с начальной, а не финальной animation phase.
          // Существующий seeded replay сбрасывает также визуальные styles;
          // одного goToSlide на уже выбранном слайде для этого недостаточно.
          viewer.prev();
        }
      } else viewer.completeCurrentStep();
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
    return 'held';
  }

  private classifyComplete(
    before: PresentationSnapshot | null,
    after: PresentationSnapshot | null,
  ): ActionKind {
    if (before?.animationRunning && after && !after.animationRunning) return 'animationCompleted';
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
      beforeSlide: before?.slideIndex ?? null,
      afterSlide: after?.slideIndex ?? null,
      beforeStep: before?.stepIndex ?? null,
      afterStep: after?.stepIndex ?? null,
      beforeAnimationRunning: before?.animationRunning ?? null,
      afterAnimationRunning: after?.animationRunning ?? null,
      ...(this.actionStartedAt > 0
        ? { executionMs: performance.now() - this.actionStartedAt }
        : {}),
    };
    this.actionStartedAt = 0;
    this.state.lastAction = kind;
    this.state.lastOutcome = outcome;
    this.lastRuntimeSignature = this.runtimeSignature(after);
    this.refreshInteractions();
    this.emit();
    this.scheduleStateRefresh();
    return outcome;
  }

  private fail(error: unknown, before: PresentationSnapshot | null): ActionOutcome {
    const message = error instanceof Error ? error.message : String(error);
    this.state.lastAction = `error: ${message}`;
    this.emit();
    return { ...this.outcome('error', before), reason: message };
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
      beforeSlide: before?.slideIndex ?? snapshot?.slideIndex ?? null,
      afterSlide: snapshot?.slideIndex ?? null,
      beforeStep: before?.stepIndex ?? snapshot?.stepIndex ?? null,
      afterStep: snapshot?.stepIndex ?? null,
      beforeAnimationRunning: before?.animationRunning ?? snapshot?.animationRunning ?? null,
      afterAnimationRunning: snapshot?.animationRunning ?? null,
      ...(this.actionStartedAt > 0
        ? { executionMs: performance.now() - this.actionStartedAt }
        : {}),
      ...(reason ? { reason } : {}),
    };
    this.actionStartedAt = 0;
  }

  private readSnapshot(): PresentationSnapshot | null {
    try {
      return this.viewer?.getPresentationState() ?? null;
    } catch {
      return null;
    }
  }

  private validate(bytes: Uint8Array): void {
    if (bytes.byteLength === 0) throw new Error('PPTX файл пуст');
    if (bytes.byteLength > MAX_FILE_BYTES) throw new Error('PPTX превышает 256 МиБ');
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
    const mediaError = this.stopMedia();
    const viewer = this.viewer;
    this.viewer = null;
    let destroyError: Error | null = null;
    if (viewer) {
      try {
        viewer.destroy();
      } catch (error) {
        destroyError = error instanceof Error ? error : new Error(String(error));
      }
    }
    const failure = destroyError ?? mediaError;
    if (failure) {
      this.cleanupError = failure;
      throw failure;
    }
  }

  private refreshInteractions(): void {
    if (!this.viewer || !this.host) {
      this.interactions = null;
      return;
    }
    this.interactions = new OoxmlInteractionMap(
      this.viewer,
      this.host,
      this.interactiveRegions,
      this.interactiveTriggers,
      this.embeddedMedia,
    );
    this.interactions.rebuild();
    for (const player of this.trackedMedia) {
      if (player.isConnected) continue;
      try {
        player.pause();
        player.currentTime = 0;
      } catch {
        // The old detached node no longer owns a visible slide resource.
      }
    }
    this.trackedMedia.clear();
    for (const entry of this.interactions.mediaEntries()) {
      const player = findMediaElementByElementId(entry.elementId, this.host);
      if (player) this.trackedMedia.add(player);
    }
    this.onProbeRegions?.(this.interactions.probeRegions());
  }

  private scheduleStateRefresh(): void {
    if (this.stateTimer !== null || !this.viewer) return;
    this.stateTimer = window.setTimeout(() => {
      this.stateTimer = null;
      if (!this.viewer) return;
      const runtime = this.readSnapshot();
      const signature = this.runtimeSignature(runtime);
      const mediaSignature = this.mediaSignature();
      if (signature !== this.lastRuntimeSignature) {
        this.lastRuntimeSignature = signature;
        this.lastMediaSignature = mediaSignature;
        this.refreshInteractions();
        this.emit();
      } else if (mediaSignature !== this.lastMediaSignature) {
        this.lastMediaSignature = mediaSignature;
        this.emit(true);
      }
      if (runtime?.animationRunning || this.readMediaTelemetry().some((media) => media.playing)) {
        this.scheduleStateRefresh();
      }
    }, 120);
  }

  private mediaSignature(): string {
    return this.readMediaTelemetry()
      .map((media) => [
        media.media.id.slide_id,
        media.media.id.shape_id,
        media.playing ? 'playing' : media.ended ? 'ended' : 'paused',
        Math.round(media.positionMs / 250),
        media.muted ? 'muted' : 'audible',
        media.readyState,
      ].join(':'))
      .join('|');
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

  private emit(mediaOnly = false): void {
    for (const listener of this.listeners) listener(mediaOnly);
  }
}


function findMediaElementByElementId(
  targetId: string,
  root: ParentNode | null,
): HTMLMediaElement | undefined {
  if (!root) return undefined;
  for (const wrapper of root.querySelectorAll<HTMLElement>('[data-element-id]')) {
    if (wrapper.dataset.elementId !== targetId) continue;
    if (wrapper instanceof HTMLMediaElement) return wrapper;
    const player = wrapper.querySelector<HTMLMediaElement>('video,audio');
    if (player) return player;
  }
  return undefined;
}
