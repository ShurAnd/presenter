export type { ElementUpdate, ElementUpdateOptions } from 'ooxml-ui/pptx';
/**
 * pptx-vanilla-viewer: a zero-framework PowerPoint viewer.
 *
 * ```ts
 * import { createPptxViewer } from 'pptx-vanilla-viewer';
 *
 * const viewer = createPptxViewer(document.getElementById('host')!, {
 * 	source: '/decks/quarterly.pptx',
 * });
 * ```
 *
 * Parsing/serialisation comes from `pptx-viewer-core` and all pure render
 * logic from `pptx-viewer-shared`; both are bundled in, so this package is
 * self-contained (peer deps: `jszip`, `fast-xml-parser`).
 */

// ── Viewer ─────────────────────────────────────────────────────────────
export { createPptxViewer, PptxViewer } from './viewer';
export type { ViewportFitOptions, ViewportFitPadding } from 'ooxml-ui/pptx';
export type { ListConversionScope } from 'ooxml-ui/pptx';
export type {
	ExternalCollaborationAwareness,
	ExternalCollaborationSession,
	ExternalCollaborationSnapshot,
} from 'ooxml-ui/pptx';
export { createImageElementFromFile } from 'ooxml-ui/pptx';
export type { PptxViewerCallbacks, PptxViewerInstance, PptxViewerOptions } from './viewer';
export type { PptxViewerSource } from './viewer';
export type { ViewerState, ZoomLevel } from './viewer';

// ── Collaboration + autosave (config + status types re-exported for hosts) ─
export {
	createCollaborationController,
	createCollaborationShell,
	createCollaborationCursors,
} from './viewer/collab';
export type {
	CollaborationController,
	CollaborationControllerDeps,
	CollaborationShell,
	CollaborationShellOptions,
	CollaborationCursors,
	RemoteSelectionOverlay,
} from './viewer/collab';
export type {
	CollabLoadOrigin,
	CollaborationLivePatcher,
	CollaborationFailure,
	CollaborationShellState,
	CollaborationState,
	RemoteCursor,
	SanitizedPresence,
	InlineTextEditSnapshot,
	InlineTextSelection,
	InlineListReadResult,
} from 'ooxml-ui/pptx';
export {
	buildInlineTextCommitPatch,
	canInteractWithElement,
	collaborationFailureMessageKey,
	describeCollaborationShellState,
	overlayInlineTextSnapshot,
} from 'ooxml-ui/pptx';
export { loadPresentation, revokeBlobUrls } from './viewer/load';
export type { LoadedPresentation, LoadPresentationOptions } from './viewer/load';
export { openInlineEditor, canInlineEditElement } from './viewer/editor/inline-text-editor';
export type {
	InlineEditorSession,
	OpenInlineEditorOptions,
} from './viewer/editor/inline-text-editor';
export type { OverlayBox } from './viewer/editor/selection-overlay';
export type {
	AutosaveRecord,
	AutosaveStatus,
	CollaborationConfig,
	CollaborationRole,
	CollaborationTransport,
	ConnectionStatus,
} from './viewer';

// ── AI assistant (opt-in `ai` viewer option; types only, so re-exporting
// here never pulls the AI core or the optional `ai` SDK into the bundle) ─
export type {
	PptxAiBridge,
	PptxAiConfig,
	PptxAiConnection,
	PptxAiContextStrategy,
	PptxAiToolName,
	PptxAiWritePolicy,
} from 'ooxml-ui/pptx/ai';
// `createAiAssistant` is exported from `pptx-vanilla-viewer/ai`.
export type { PptxAiAssistant } from 'ooxml-ui/pptx/ai/host';

// ── Element renderer extension surface ─────────────────────────────────
export type {
	CssStyleMap,
	ElementRenderContext,
	ElementRenderer,
	ElementRendererRegistry,
	PptxElementType,
	SlideStageOptions,
} from './viewer';
export {
	applyStyleMap,
	createDefaultRegistry,
	createEl,
	createElementRendererRegistry,
	createSvgEl,
	disposePptxRenderStage,
	renderSlideStage,
} from './viewer';

// ── Building blocks (compose your own shell from canvas, toolbar and slides pane) ─
export { createViewerBuildingBlocks } from './building-blocks';
export type {
	ViewerBuildingBlocks,
	ViewerBuildingBlocksOptions,
	ViewerBuildingBlocksState,
} from './building-blocks';
export type {
	BuildingBlockFailureCode,
	BuildingBlockRequest,
	BuildingBlockResult,
	BuildingBlockToolbarGroupId,
	HyperlinkEditData,
	ViewerBuildingBlockActions,
} from 'ooxml-ui/pptx';
// The reporter every viewer and building-blocks entry takes as `onElementRenderError`.
export type { ElementRenderErrorContext, ElementRenderErrorHandler } from 'ooxml-ui/pptx';

// ── Slide thumbnail rail (place it beside your own `renderSlideStage` canvas) ─
export type { SlidesPane, SlidesPaneLayoutGalleryRequest, SlidesPaneOptions } from './viewer';
export { createSlidesPane } from './viewer';
// One slide drawn the way the rail draws it, for a host that keeps its own thumbnail strip.
export type { SlideThumbnailOptions } from './viewer';
export { renderSlideThumbnail } from './viewer';
// One call from a file's bytes to `renderSlideThumbnail`'s options, parsing only that slide.
export { loadSlideThumbnail } from 'ooxml-ui/pptx';
export type { LoadedSlideThumbnail, LoadSlideThumbnailOptions } from 'ooxml-ui/pptx';

// ── Linked web content for a host that draws its own stage (PowerPoint's security bar) ─
// `resolveExternalContentView` says what to draw and whether the bar shows: pass `allowed` as
// the `linkedContent` of `renderSlideStage`, `renderSlideThumbnail` and `createSlidesPane`, and
// show `createExternalContentBar` while `barVisible`. Enable Content only redraws.
export { linkedContentView, resolveExternalContentView } from 'ooxml-ui/pptx';
export type { ExternalContentView, ExternalContentViewInput } from 'ooxml-ui/pptx';
export { createExternalContentBar } from './viewer/ui/external-content-bar';
export type { ExternalContentBar } from './viewer/ui/external-content-bar';
// Lifts single-slide operations to the rail's multi-selection commands
// (`onDuplicateSlides` / `onDeleteSlides` / `onHideSlides`).
export { createSlidesPaneBulkSlideOps } from 'ooxml-ui/pptx';
export type { SlidesPaneBulkSlideOps, SlidesPaneSingleSlideOps } from 'ooxml-ui/pptx';

// ── Ribbon / chrome builder (buildable standalone against your own store) ─
export type { Ribbon } from './viewer';
export { createRibbon } from './viewer';
export type {
	RibbonDesignHandlers,
	RibbonDrawHandlers,
	RibbonDrawState,
	RibbonEditState,
	RibbonFileHandlers,
	RibbonHandlers,
	RibbonInsertHandlers,
	RibbonNavHandlers,
	RibbonNavState,
	RibbonPrimaryHandlers,
	RibbonSelectionState,
	RibbonSlideShowHandlers,
	RibbonTabId,
} from './viewer';
// `RibbonHandlers.edit`/`findReplace` are typed by these two action-set
// interfaces; the factories that build real implementations of them
// (`createEditActions`, `createEditorController`, ...) stay internal,
// coupled to `PptxViewer`'s store/chrome/history wiring.
export type { EditActions, FindReplaceActions } from './viewer';

// ── Reactive store (build your own state container against `ViewerState`) ─
export type { Store } from './viewer';
export { createInitialViewerState, createStore } from './viewer';

// ── Export (PNG / PDF / GIF / WebM video / print) ───────────────────────
export type {
	ExportGifOptions,
	ExportPdfOptions,
	ExportProgress,
	SvgExportOptions,
	ExportVideoOptions,
	OpenPrintWindow,
	PrintOptions,
} from './viewer';
export {
	exportAllSlidesToSvg,
	exportAllSlidesToSvgBlobs,
	exportSlideToSvg,
	exportSlideToSvgBlob,
} from './viewer';

// ── i18n / styles ──────────────────────────────────────────────────────
export type { TranslationMessages, Translator } from './viewer';
export { createTranslator, getViewerCss } from './viewer';
export { keyToLabel, translationsEn } from 'ooxml-ui/pptx/i18n';
export type { TranslationKey } from 'ooxml-ui/pptx/i18n';

// ── Theme (re-exported from pptx-viewer-shared for host configuration) ─
export type { ViewerTheme, ViewerThemeColors } from 'ooxml-ui/pptx';
// `createRibbon`'s `hiddenActions`/`accountAuth` params, re-exported so hosts
// can type them without a direct `pptx-viewer-shared` import.
export type { AccountAuthConfig, ToolbarActionId } from 'ooxml-ui/pptx';
export {
	defaultCssVars,
	defaultRadius,
	defaultThemeColors,
	themeToCssVars,
	vermilionDarkTheme,
	vermilionLightTheme,
	loadPresentationDeck,
	parsePresentationSessionId,
} from 'ooxml-ui/pptx';
// Session restore (opt-in, host-driven): remember the deck the host has open,
// per browser tab, so a page refresh reopens it instead of dropping the user
// back on the file picker.
export {
	forgetSessionDeck,
	getSessionTabId,
	loadSessionDeck,
	rememberSessionDeck,
	restoreSessionDeck,
} from 'ooxml-ui/pptx';
export type { SessionDeck } from 'ooxml-ui/pptx';

// ── Core escape-hatch types ────────────────────────────────────────────
export type { PptxElement, PptxHandler, PptxHandlerSaveOptions, PptxSlide } from 'pptx-viewer-core';

// ── Openable-file allow list ───────────────────────────────────────────
// The one answer to "can the viewer open this file?", so a host's drop target
// and its `<input accept>` cannot disagree with the loader. Hand-rolled lists
// drift: every demo in this repo shipped `.pptx,.ppt,.json`, which refused a
// `.pptm` on drop that File > Open inside the viewer accepted without
// complaint. Re-exported here so a host never has to reach into
// `pptx-viewer-shared` (an internal, unpublished package) to get them.
export {
	PPTX_OPEN_ACCEPT,
	PRESENTATION_OPEN_EXTENSIONS,
	isSupportedPresentationFile,
	isLegacyBinaryPresentation,
	presentationBaseName,
	savedPresentationFileName,
} from 'ooxml-ui/pptx';
export type { SavedPresentationFormat } from 'ooxml-ui/pptx';

// ── UI customisation (the `customization` option + the instance's
// `ViewerCustomizationApi` methods). Type names and the id catalogues come
// from `pptx-viewer-shared`, so a host never imports the internal package. ─
export type {
	BackstageCustomization,
	ContextMenuCustomization,
	HostMenuCommand,
	HostElementMenuContext,
	HostCanvasMenuContext,
	KeyboardCustomization,
	OptionsCustomization,
	OptionsPageId,
	OptionsSectionId,
	OptionsSettingId,
	OptionsSettingValues,
	ResolvedCustomization,
	RibbonCustomization,
	ShortcutChord,
	ViewerCustomization,
	ViewerCustomizationApi,
	ViewerDialogId,
	ViewerExportFormatId,
	ViewerFeatureId,
	ViewerPanelId,
} from 'ooxml-ui/pptx';
export {
	BACKSTAGE_CARD_IDS,
	BACKSTAGE_PAGE_IDS,
	CANVAS_CONTEXT_MENU_COMMAND_IDS,
	EDITOR_SHORTCUT_ACTION_IDS,
	ELEMENT_CONTEXT_MENU_COMMAND_IDS,
	OPTIONS_PAGE_IDS,
	OPTIONS_SECTION_IDS,
	OPTIONS_SETTING_IDS,
	RIBBON_TAB_IDS,
	TOOLBAR_BUTTON_IDS,
	VIEWER_DIALOG_IDS,
	VIEWER_EXPORT_FORMAT_IDS,
	VIEWER_FEATURE_IDS,
	VIEWER_PANEL_IDS,
} from 'ooxml-ui/pptx';

// ── Rasterisation escape hatch ─────────────────────────────────────────
// The same `html2canvas-pro` wrapper the built-in export pipeline uses, so a
// host building its own export gets the colour/CSS normalisation passes rather
// than calling html2canvas raw (which cannot parse the `oklch()` the viewer's
// theme tokens are authored in). React and Angular have always exported this;
// the other three did not, which is the asymmetry this closes.
export { renderToCanvas } from './viewer/export/render-to-canvas';
