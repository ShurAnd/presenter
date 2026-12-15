interface PresentatorOoxmlRuntimeState {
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

declare module 'pptx-vanilla-viewer' {
  interface PptxViewerInstance {
    next(): void;
    prev(): void;
    goToSlide(index: number): void;
    getSlideCount(): number;
    getCurrentSlide(): number;
    getActiveSlide(): import('ooxml-core/pptx').PptxSlide | undefined;
    getElementById(
      id: string,
      index?: number,
    ): import('ooxml-core/pptx').PptxElement | undefined;
    destroy(): void;
    enterInContainerPresentation(): void;
    getPresentationState(): PresentatorOoxmlRuntimeState;
    completeCurrentStep(): boolean;
    activateInteractiveTrigger(
      elementId: string,
      groupIndex: number,
      groupCount: number,
      restartable: boolean,
    ): 'played' | 'held' | 'unsupported';
    getInteractiveTriggerGroup(
      elementId: string,
      groupCount: number,
      restartable: boolean,
    ): number | null;
  }

  interface PptxViewerOptions {
    source?: Uint8Array;
    editable?: boolean;
    readOnly?: boolean;
    showToolbar?: boolean;
    showThumbnails?: boolean;
    showCompatibilityToasts?: boolean;
    allowExternalContent?: boolean;
    googleFonts?: boolean;
    onError?: (message: string, error?: unknown) => void;
    onLoad?: () => void;
    onSlideChange?: (index: number) => void;
    onHyperlinkClick?: (link: { url?: string }) => boolean | void;
  }

  export function createPptxViewer(
    container: HTMLElement,
    options?: PptxViewerOptions,
  ): PptxViewerInstance;
}
