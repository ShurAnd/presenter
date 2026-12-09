/** Presentator-local API added to the vendored vanilla viewer. */
export interface PresentationRuntimeState {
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

export interface DeckThumbnailModel {
  slides: unknown[];
  templateElementsBySlideId: Record<string, unknown[]>;
  canvasSize: { width: number; height: number };
  mediaDataUrls: Map<string, string>;
  headerFooter: Record<string, unknown>;
  customProperties: unknown[];
  firstSlideNumber?: number;
  tableStyleMap?: unknown;
}

declare module 'pptx-vanilla-viewer' {
  interface PptxViewerInstance {
    /** Enter presentation inside the current container, not Fullscreen. */
    enterInContainerPresentation(): void;
    /** Truthful animation-runtime state for the host adapter. */
    getPresentationState(): PresentationRuntimeState;
    /** Complete the active click-group without leaving the slide. */
    completeCurrentStep(): boolean;
    /** Already-parsed deck model for lazy thumbnail rendering. */
    getDeckThumbnailModel(): DeckThumbnailModel;
  }
}
