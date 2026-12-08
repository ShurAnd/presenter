import {
  createPptxViewer,
  loadSlideThumbnail,
  renderSlideThumbnail,
  type LoadedSlideThumbnail,
  type PptxViewerInstance,
} from 'pptx-vanilla-viewer';
import * as VanillaViewer from 'pptx-vanilla-viewer';

export type AdapterEvent =
  | { type: 'loaded'; slideCount: number }
  | { type: 'slide'; index: number; slideCount: number }
  | { type: 'state' }
  | { type: 'error'; message: string };

export interface AdapterState {
  loaded: boolean;
  fileName: string | null;
  slideIndex: number;
  slideCount: number;
  presenting: boolean;
  animationComplete: boolean;
  lastAction: string;
}

export interface Capabilities {
  open: boolean;
  close: boolean;
  nextStep: 'public-implemented' | 'partial-internal' | 'unsupported';
  previousStep: 'public-implemented' | 'partial-internal' | 'unsupported';
  goToSlide: 'public-implemented' | 'partial-internal' | 'unsupported';
  inContainerPresentation: 'partial-internal' | 'unsupported';
  animationStepObservation: 'partial' | 'unsupported';
  hyperlinksAndTriggers: 'engine-internal-unverified';
  media: 'engine-internal-unverified';
}

interface InternalStore {
  get(): {
    presenting?: boolean;
    endOfShow?: boolean;
    currentSlide?: number;
  };
  set(patch: Record<string, unknown>): void;
}

interface InternalPresentationPlayback {
  isComplete(): boolean;
}

interface InternalViewer extends PptxViewerInstance {
  store?: InternalStore;
  renderer?: { presentationPlayback?: InternalPresentationPlayback };
}

type ActionKind = 'animation' | 'slide' | 'endOfShow' | 'held' | 'unsupported' | 'error';

export interface ActionOutcome {
  kind: ActionKind;
  beforeSlide: number;
  afterSlide: number;
  error?: string;
}

/**
 * Minimal, deliberately small adapter around the official player. No Presentator
 * production module imports this file, and the UI never touches viewer internals
 * except through this class.
 */
export class OoxmlAdapter {
  /** Prototype-level guard; the engine has its own OOXML limits too. */
  static readonly MAX_FILE_BYTES = 256 * 1024 * 1024;
  private host: HTMLElement | null = null;
  private thumbnailHost: HTMLElement | null = null;
  private viewer: InternalViewer | null = null;
  private bytes: Uint8Array | null = null;
  private fileName: string | null = null;
  private thumbs: Array<{ host: HTMLElement; loaded: LoadedSlideThumbnail }> = [];
  private listeners = new Set<(event: AdapterEvent) => void>();
  private resolveLoad: (() => void) | null = null;
  /** The host routes thumbnail clicks through its CommandDispatcher. */
  onThumbnailActivate: ((index: number) => void) | null = null;
  private state: AdapterState = {
    loaded: false,
    fileName: null,
    slideIndex: 0,
    slideCount: 0,
    presenting: false,
    animationComplete: false,
    lastAction: 'idle',
  };

  bind(host: HTMLElement, thumbnailHost: HTMLElement): void {
    this.host = host;
    this.thumbnailHost = thumbnailHost;
  }

  subscribe(listener: (event: AdapterEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  getCapabilities(): Capabilities {
    return {
      open: true,
      close: true,
      // `next`/`prev` are public on the vanilla viewer and, in presenting state,
      // they call the shared build-aware show step. Entering presenting state
      // inside a normal container uses an internal store flag in this prototype.
      nextStep: 'partial-internal',
      previousStep: 'partial-internal',
      goToSlide: 'public-implemented',
      inContainerPresentation: 'partial-internal',
      animationStepObservation: 'partial',
      hyperlinksAndTriggers: 'engine-internal-unverified',
      media: 'engine-internal-unverified',
    };
  }

  getState(): AdapterState {
    if (this.viewer) {
      this.state.slideIndex = this.viewer.getCurrentSlide();
      this.state.slideCount = this.viewer.getSlideCount();
      this.state.presenting = Boolean(this.viewer.store?.get().presenting);
      this.state.animationComplete =
        this.viewer.renderer?.presentationPlayback?.isComplete() ?? false;
    }
    return { ...this.state };
  }

  async open(bytes: Uint8Array, fileName: string): Promise<void> {
    if (bytes.byteLength === 0) {
      throw new Error('файл пуст');
    }
    if (bytes.byteLength > OoxmlAdapter.MAX_FILE_BYTES) {
      throw new Error(
        `файл больше ${OoxmlAdapter.MAX_FILE_BYTES / (1024 * 1024)} МБ`,
      );
    }
    if (bytes[0] !== 0x50 || bytes[1] !== 0x4b || bytes[2] !== 0x03 || bytes[3] !== 0x04) {
      throw new Error('это не ZIP-контейнер PPTX');
    }
    await this.close();
    if (!this.host) {
      throw new Error('viewer host is not bound');
    }
    this.bytes = bytes;
    this.fileName = fileName;
    this.state = {
      loaded: false,
      fileName,
      slideIndex: 0,
      slideCount: 0,
      presenting: false,
      animationComplete: false,
      lastAction: 'opening',
    };

    const loaded = new Promise<void>((resolve) => {
      this.resolveLoad = resolve;
    });
    const viewer = createPptxViewer(this.host, {
      source: bytes,
      editable: false,
      readOnly: true,
      showToolbar: false,
      showThumbnails: false,
      showCompatibilityToasts: false,
      allowExternalContent: false,
      googleFonts: false,
      onError: (message) => {
        this.state.lastAction = `error: ${message}`;
        this.emit({ type: 'error', message });
        this.resolveLoad?.();
        this.resolveLoad = null;
      },
      onLoad: ({ slideCount }) => {
        this.state.loaded = true;
        this.state.slideCount = slideCount;
        this.state.slideIndex = viewer.getCurrentSlide();
        this.enterInContainerPresentation();
        this.state.presenting = Boolean(this.viewer?.store?.get().presenting);
        this.state.lastAction = 'loaded';
        this.emit({ type: 'loaded', slideCount });
        this.resolveLoad?.();
        this.resolveLoad = null;
      },
      onSlideChange: (index) => {
        this.state.slideIndex = index;
        this.state.slideCount = viewer.getSlideCount();
        this.state.animationComplete =
          this.viewer?.renderer?.presentationPlayback?.isComplete() ?? false;
        this.emit({ type: 'slide', index, slideCount: this.state.slideCount });
        this.emit({ type: 'state' });
      },
      onHyperlinkClick: (link) => {
        // Internal PowerPoint actions are allowed. Any browser/file/mail scheme
        // is cancelled before the engine or WebView2 can navigate.
        if (link.url && !/^ppaction:/i.test(link.url)) {
          this.state.lastAction = `external link blocked: ${link.url.slice(0, 80)}`;
          this.emit({ type: 'state' });
          return false;
        }
        return true;
      },
    }) as InternalViewer;
    this.viewer = viewer;
    await loaded;
    await this.loadThumbnails(bytes);
    this.state.lastAction = 'opened';
    this.emit({ type: 'state' });
  }

  private enterInContainerPresentation(): void {
    // The public API enters the browser Fullscreen API. The prototype keeps the
    // player in a normal container by setting the engine's presenting flag; the
    // shared controls then use the build-aware show step. This is the central
    // finding requiring an upstream public API (see report).
    const store = this.viewer?.store;
    if (!store) return;
    store.set({
      presenting: true,
      endOfShow: false,
      enteringBackward: false,
      selection: [],
      selectedElementIds: [],
    });
  }

  private async loadThumbnails(bytes: Uint8Array): Promise<void> {
    if (!this.thumbnailHost) {
      return;
    }
    this.clearThumbnails();
    const count = this.viewer?.getSlideCount() ?? 0;
    const limit = Math.min(count, 30);
    for (let index = 0; index < limit; index += 1) {
      try {
        const loaded = await loadSlideThumbnail(bytes, { slideIndex: index, ppi: 1 });
        const host = document.createElement('button');
        host.type = 'button';
        host.className = 'thumb';
        host.title = `Slide ${index + 1}`;
        host.addEventListener('click', () => {
          if (this.onThumbnailActivate) this.onThumbnailActivate(index);
          else void this.goToSlide(index);
        });
        const rendered = renderSlideThumbnail({
          document,
          slide: loaded.slide,
          templateElements: loaded.templateElements,
          canvasSize: loaded.canvasSize,
          mediaDataUrls: loaded.mediaDataUrls,
          headerFooter: loaded.headerFooter,
          customProperties: loaded.customProperties,
          firstSlideNumber: loaded.firstSlideNumber,
          tableStyleMap: loaded.tableStyleMap,
          slides: [loaded.slide],
          previewWidth: 112,
        });
        host.appendChild(rendered);
        this.thumbnailHost.appendChild(host);
        this.thumbs.push({ host, loaded });
      } catch (error) {
        this.emit({
          type: 'error',
          message: `thumbnail ${index + 1}: ${error instanceof Error ? error.message : String(error)}`,
        });
      }
    }
  }

  async close(): Promise<void> {
    this.clearThumbnails();
    if (this.viewer) {
      this.viewer.destroy();
      this.viewer = null;
    }
    if (this.host) this.host.replaceChildren();
    this.bytes = null;
    this.fileName = null;
    this.state = {
      loaded: false,
      fileName: null,
      slideIndex: 0,
      slideCount: 0,
      presenting: false,
      animationComplete: false,
      lastAction: 'closed',
    };
    this.emit({ type: 'state' });
  }

  private clearThumbnails(): void {
    for (const thumb of this.thumbs) {
      const disposeStage = (
        VanillaViewer as unknown as {
          disposePptxRenderStage?: (root: HTMLElement) => void;
        }
      ).disposePptxRenderStage;
      disposeStage?.(thumb.host);
      thumb.loaded.dispose();
      thumb.host.remove();
    }
    this.thumbs = [];
  }

  async nextStep(): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return { kind: 'unsupported', beforeSlide: 0, afterSlide: 0 };
    const before = viewer.getCurrentSlide();
    const beforeComplete = viewer.renderer?.presentationPlayback?.isComplete() ?? false;
    try {
      viewer.next();
      await frame();
      const after = viewer.getCurrentSlide();
      const end = Boolean(viewer.store?.get().endOfShow);
      const afterComplete = viewer.renderer?.presentationPlayback?.isComplete() ?? false;
      let kind: ActionKind;
      if (after !== before) kind = 'slide';
      else if (end) kind = 'endOfShow';
      else if (!beforeComplete) kind = 'animation';
      else kind = 'held';
      this.state.lastAction = kind;
      this.state.animationComplete = afterComplete;
      this.emit({ type: 'state' });
      return { kind, beforeSlide: before, afterSlide: after };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.state.lastAction = `error: ${message}`;
      this.emit({ type: 'error', message });
      return { kind: 'error', beforeSlide: before, afterSlide: before, error: message };
    }
  }

  async previousStep(): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return { kind: 'unsupported', beforeSlide: 0, afterSlide: 0 };
    const before = viewer.getCurrentSlide();
    try {
      viewer.prev();
      await frame();
      const after = viewer.getCurrentSlide();
      const kind: ActionKind = after !== before ? 'slide' : 'held';
      this.state.lastAction = kind;
      this.emit({ type: 'state' });
      return { kind, beforeSlide: before, afterSlide: after };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.state.lastAction = `error: ${message}`;
      this.emit({ type: 'error', message });
      return { kind: 'error', beforeSlide: before, afterSlide: before, error: message };
    }
  }

  async goToSlide(index: number): Promise<ActionOutcome> {
    const viewer = this.viewer;
    if (!viewer) return { kind: 'unsupported', beforeSlide: 0, afterSlide: 0 };
    const before = viewer.getCurrentSlide();
    viewer.goToSlide(index);
    viewer.store?.set({ presenting: true, endOfShow: false });
    await frame();
    const after = viewer.getCurrentSlide();
    const kind: ActionKind = after !== before ? 'slide' : 'held';
    this.state.lastAction = kind;
    this.emit({ type: 'state' });
    return { kind, beforeSlide: before, afterSlide: after };
  }

  private emit(event: AdapterEvent): void {
    for (const listener of this.listeners) listener(event);
  }
}

function frame(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => resolve()));
}
