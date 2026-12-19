import type {
	AccountAuthConfig,
	AutosaveRecord,
	CloudFileProvider,
	DocumentStorage,
	CanvasSize,
	CollaborationConfig,
	CollaborationInput,
	CollaborationRole,
	CollaborationState,
	CollaborationTransport,
	ConnectionStatus,
	PowerPointViewerAPI,
	RulerUnit,
	ThemeCatalogEntry,
	ToolbarActionId,
	ViewerCustomization,
	ViewerCustomizationApi,
	HostFont,
	ViewerMode,
	ViewerTheme,
	ViewportFitOptions,
	RibbonAddInTab,
	RibbonDisplayMode,
} from 'ooxml-ui/pptx';
import type { GoogleFontsOption, ListConversionScope, PptxLoadLimits } from 'ooxml-ui/pptx';
import type { PptxAiConfig } from 'ooxml-ui/pptx/ai';
import type { PptxAiAssistant } from 'ooxml-ui/pptx/ai/host';
import type { LocaleCatalogEntry } from 'ooxml-ui/pptx/i18n';
import type { PptxCoreProperties, PptxHandler, PptxSaveFormat } from 'pptx-viewer-core';

import type { AutosaveStatus } from './autosave';
import type { ShareDefaults } from './collab/share-helpers';
import type {
	ExportGifOptions,
	ExportPdfOptions,
	ExportVideoOptions,
	PrintOptions,
} from './export';
import type { TranslationMessages } from './i18n';
import type { PptxViewerSource } from './load';
import type { ElementRendererRegistry } from './render';

/**
 * Public API types for the vanilla (zero-framework) PowerPoint viewer.
 *
 * Derived from the Vue binding's `PowerPointViewerProps` / emits, translated
 * to plain options + callback functions (there is no framework event system
 * to emit through).
 */

// Re-export the shared collaboration + autosave types so hosts configure a
// session without a direct `pptx-viewer-shared` dependency (matching Vue).
export type {
	AutosaveRecord,
	AutosaveStatus,
	CollaborationConfig,
	CollaborationInput,
	CollaborationRole,
	CollaborationState,
	CollaborationTransport,
	ConnectionStatus,
};

/** Callbacks mirroring the Vue component's emits. */
export interface PptxViewerCallbacks {
	/** Fired before following a link; return false to cancel its default action. */
	onHyperlinkClick?: import('ooxml-ui/pptx').HyperlinkClickHandler;
	/** Fired after a presentation loads successfully. */
	onLoad?: (info: { slideCount: number; canvasSize: CanvasSize }) => void;
	/** Fired when a load fails, and for each failed Save / Save As (message is best-effort). */
	onError?: (message: string, error: unknown) => void;
	/**
	 * Reports a slide element omitted because its renderer threw, with
	 * `{ elementId, elementType, slideId }`. Only that element is left out; the slide, its other
	 * elements and the viewer stay. Defaults to `console.error(error, context)`, which is also
	 * used when this callback throws. An unchanged failed element is not retried or reported
	 * again on each repaint; a replacement element object (or a changed id) is tried again.
	 */
	onElementRenderError?: import('ooxml-ui/pptx').ElementRenderErrorHandler;
	/** Fired when the active slide changes (zero-based index). */
	onSlideChange?: (index: number) => void;
	/**
	 * Fired after a vector PDF export (File > Export > PDF or `exportPdf()`) that approximated
	 * something: elements drawn as pictures, substituted fonts, simplified effects. The viewer also
	 * shows one notice summarising it. Not fired when nothing was approximated.
	 */
	onPdfExportReport?: (result: import('ooxml-ui/pptx').VectorPdfExportResult) => void;
	/** Fired when the editing zoom scale changes (1 = 100%); reports the editing zoom during a show too. */
	onZoomChange?: (scale: number) => void;
	/**
	 * Fired when the user picks a Ribbon Display Options mode (the menu at the right end of the
	 * tab row, Ctrl+F1 or a double click on a tab). Not fired for `setRibbonDisplay`. The viewer
	 * keeps the choice for its own lifetime only; store it here to bring it back next time.
	 */
	onRibbonDisplayChange?: (mode: RibbonDisplayMode) => void;
	/** Fired when presentation (fullscreen) mode is entered or exited. */
	onPresentationChange?: (presenting: boolean) => void;
	/** Fired after any document mutation (move, resize, edit, undo, ...). */
	onChange?: () => void;
	/** Fired when the unsaved-edits flag flips (a save resets it). */
	onDirtyChange?: (dirty: boolean) => void;
	/** Fired when the selected element changes (`null` = no selection). */
	onSelectionChange?: (elementId: string | null) => void;
	/** Fired on every autosave lifecycle transition (`saving`/`saved`/`error`). */
	onAutosaveStatus?: (status: AutosaveStatus) => void;
	/**
	 * Offered a recovery snapshot found in the shared IndexedDB store on start
	 * (a previous session's autosave for the same `autosaveFilePath`). The host
	 * decides whether to restore it, e.g. `viewer.loadFile(record.data)`.
	 */
	onAutosaveRecovery?: (record: AutosaveRecord) => void;
	/** Fired on every collaboration connection-status transition. */
	onCollaborationStatus?: (status: ConnectionStatus) => void;
	/** Fired with the serialised `.pptx` bytes after each recovery autosave snapshot is written. */
	onAutosave?: (content: Uint8Array) => void;
	/** Fired with the changed fields when the user saves the document properties dialog. */
	onPropertiesChange?: (updates: Partial<PptxCoreProperties>) => void;
	/** Fired with the new speaker-notes text when the user edits the notes of a slide. */
	onNotesUpdate?: (notes: string) => void;
	/**
	 * Fired with the shared `CollaborationState` (the contract Word, Excel and Visio use)
	 * when a session starts or stops (the off state) and when its status, synced flag or
	 * people change. Viewer-owned and host-owned (`collaboration.session`) sessions both
	 * report; unchanged states are not repeated.
	 */
	onCollaborationChange?: (state: CollaborationState) => void;
	/**
	 * Fired with the serialised `.pptx` bytes after each committed edit. Serialising
	 * is asynchronous, so a burst of edits can deliver several snapshots in order.
	 */
	onContentChange?: (content: Uint8Array) => void;
	/** Fired when the viewer mode changes (`preview`, `edit`, `present`, `master`). */
	onModeChange?: (mode: ViewerMode) => void;
	/** Fired when the total slide count changes (slide added, deleted or a deck loaded). */
	onSlideCountChange?: (count: number) => void;
	/** Fired when the user starts a collaboration session from the Share or Broadcast dialog. */
	onStartCollaboration?: (config: CollaborationConfig) => void;
	/** Fired when the user stops a collaboration session from the Share or Broadcast dialog. */
	onStopCollaboration?: () => void;
	/**
	 * Host override for File > Open. When provided, the built-in file picker is bypassed and
	 * this is invoked instead; the host then supplies the deck through `loadFile`.
	 */
	onOpenFile?: () => void;
}

export interface PptxViewerOptions extends PptxViewerCallbacks, ViewportFitOptions {
	/**
	 * The presentation to open: raw `.pptx` bytes (ArrayBuffer / Uint8Array),
	 * a Blob/File, or a URL string to fetch. Omit to start empty and call
	 * `loadFile` / `loadUrl` later.
	 */
	source?: PptxViewerSource;
	/**
	 * Licensed fonts supplied by the host application: font bytes (`{ family, data, bold?,
	 * italic? }`), URL sources (`{ family, src }`) or `FontFace`s. Added to the page before a deck
	 * is shown, offered in the font picker and embedded in PDF exports; change them on a mounted
	 * viewer with `setFonts`. No fonts are bundled.
	 */
	fonts?: readonly HostFont[] | null | undefined;
	/** Viewer chrome theme (shared `ViewerTheme`: colors, radius, CSS vars). */
	theme?: ViewerTheme;
	/** Display name shown in the PowerPoint-style title bar. */
	fileName?: string;
	/**
	 * UI locale (default `'en'`). Dictionaries come from `messages`. Kept alongside
	 * {@link defaultLocale}, which the other bindings use and which wins when both are set.
	 */
	locale?: string;
	/**
	 * Initial locale for File > Options > Language. Wins over a persisted choice and over
	 * {@link locale}; the user's later picks still apply for the session.
	 */
	defaultLocale?: string;
	/**
	 * Initial key into `availableThemes` (or the built-in catalog) for File > Options >
	 * Appearance. Wins over a persisted choice; ignored once the user picks another entry.
	 */
	defaultThemeKey?: string;
	/**
	 * Display name used as the author for comments and as the broadcast presenter.
	 * Falls back to Options > General > "User name", then a generic label.
	 */
	authorName?: string;
	/**
	 * Per-locale `pptx.*` message dictionaries. English falls back to the
	 * built-in shared dictionary; other locales fall back to English.
	 */
	messages?: TranslationMessages;
	/**
	 * Theme choices offered by File > Options > Appearance (and, by reference
	 * match, highlighted in the Design tab's quick-access gallery). Defaults to
	 * the shared `THEME_CATALOG` (default/light/vermilion light/vermilion dark).
	 */
	availableThemes?: readonly ThemeCatalogEntry[];
	/**
	 * Language choices offered by File > Options > Language. Defaults to every
	 * locale with a registered `messages` dictionary plus `'en'`.
	 */
	availableLocales?: readonly LocaleCatalogEntry[];
	/**
	 * Fired when a theme is selected via File > Options > Appearance (or any
	 * `setTheme` call that matches a known catalog entry) with the entry's
	 * `key`. When supplied, the host owns persisting the choice; otherwise the
	 * viewer falls back to `localStorage` (`pptx-viewer-prefs`) automatically.
	 */
	onThemeChange?: (key: string) => void;
	/**
	 * Fired when a language is selected via File > Options > Language (or any
	 * `setLocale` call) with the new locale code. When supplied, the host owns
	 * persisting the choice; otherwise the viewer falls back to `localStorage`
	 * (`pptx-viewer-prefs`) automatically.
	 */
	onLocaleChange?: (code: string) => void;
	/**
	 * Optional hook point wiring a real sign-in flow into File > Account.
	 * Disabled by default: the Account page's sign-in section renders nothing
	 * unless `enabled: true` is passed.
	 */
	accountAuth?: AccountAuthConfig;
	/** Zero-based slide to show after load (default 0). */
	initialSlide?: number;
	/**
	 * Google Fonts fallback for deck fonts that are neither installed nor
	 * embedded. Unset: File > Options > Trust Center > "Download fonts that
	 * are not installed or embedded" decides (on by default: the viewer
	 * loads them from `fonts.googleapis.com`). Any other value locks that
	 * option: off for `false` or an invalid `baseUrl`, on for a mirror.
	 * `false`: no request goes to Google (`fonts.googleapis.com` or
	 * `fonts.gstatic.com`); text uses installed, embedded or fallback fonts.
	 * `{ baseUrl }`: requests go to a self-hosted mirror of the Google Fonts
	 * CSS2 API instead, so the user's browser never contacts Google. An
	 * invalid `baseUrl` disables the fallback (with a console warning). Read
	 * once, when the viewer is created.
	 */
	googleFonts?: GoogleFontsOption;
	/**
	 * How far Bullets / Numbering reach when the selection is a bare caret.
	 * `'paragraph'` (the default, PowerPoint behaviour): only the paragraph
	 * holding the caret changes. `'list'` (opt-in, Word / Google Docs
	 * behaviour): switching a list paragraph between bullets and numbering
	 * converts the whole adjacent list around the caret. Turning a list off,
	 * listing a plain paragraph and range selections behave the same in both.
	 * Read on every list command, so a change to the options object applies
	 * from the next Bullets / Numbering press.
	 */
	listConversionScope?: ListConversionScope;
	/**
	 * Host switch for content a deck links from another server (http(s)
	 * relationship targets): pictures, picture fills and bullets, video, audio
	 * and poster frames. Unset follows PowerPoint: nothing is fetched when a
	 * deck opens, and a security bar offers Enable Content for that
	 * presentation (File > Options > Trust Center > "Allow external content",
	 * off by default, fetches without asking). `false`: none of it is fetched
	 * and no bar shows. `true`: it is fetched without asking. Either value
	 * locks the Trust Center option to match. Google Fonts requests are
	 * separate (see `googleFonts`). Read once, when the viewer is created.
	 */
	allowExternalContent?: boolean;
	/**
	 * Bounds on the work loading a deck may do, for hosts that show untrusted
	 * decks: `maxInputBytes`, `maxUncompressedBytes`, `maxEntries`, `maxSlides`
	 * and `maxShapes` (see `PptxLoadLimits`). Unset keeps the core defaults
	 * (500 MiB inflated, 65,536 ZIP entries, no other limit). A deck over a
	 * limit shows the error overlay with the limit and the deck's value, and
	 * `onError` receives the same message. Applies to every `load()`.
	 */
	limits?: PptxLoadLimits;
	/**
	 * Enable editing (default `false`): click to select, drag/resize/rotate,
	 * inline text editing, keyboard shortcuts, undo/redo, and the toolbar
	 * Save button. Toggle later via `setEditable`.
	 */
	editable?: boolean;
	/**
	 * Makes the deck read-only (default `false`). It is the inverse of {@link editable}: true
	 * wins over it, false only lifts this restriction, so editing still needs `editable` and is
	 * never granted over a collaboration `viewer` role or `capabilities.edit`. Toggle later
	 * via `setReadOnly`.
	 */
	readOnly?: boolean;
	/** Show the toolbar (default `true`). */
	showToolbar?: boolean;
	/** Show the thumbnail sidebar (default `true`). */
	showThumbnails?: boolean;
	/**
	 * Show the compatibility warning toast stack after a load (default `true`).
	 * `false` hides the stack only: the warnings are still collected. Useful for
	 * headless capture, read-only previews, or hosts with their own notice.
	 */
	showCompatibilityToasts?: boolean;
	/**
	 * Build the editing format toolbar row (bold/fill/insert/z-order); default
	 * `true`. The row is only *visible* while editing is enabled.
	 */
	showFormatToolbar?: boolean;
	/**
	 * Build the property inspector panel (position/size/fill/line); default
	 * `true`. Only *visible* while editing is enabled.
	 *
	 * @deprecated Hide the inspector with `customization.hiddenPanels` instead, as the
	 * other bindings do.
	 */
	showInspector?: boolean;
	/**
	 * Individually hide toolbar buttons and/or ribbon tabs (default `undefined`,
	 * nothing hidden). Each id in {@link ToolbarActionId} controls one button
	 * (e.g. `'share'`, `'undo'`) or one whole control cluster (`'zoom'` covers
	 * zoom in/out/fit as a unit, `'navigation'` covers prev/next as a unit) or
	 * one ribbon tab (e.g. `'insert'`, `'view'`). `'record'` hides both the
	 * quick-access Record control and the Record ribbon tab, since they surface
	 * the same feature. Unlike {@link showToolbar}, this hides individual
	 * pieces rather than the whole chrome.
	 */
	hiddenActions?: ToolbarActionId[];
	/**
	 * Framework-neutral UI customisation. See docs/pptx/guide/customization.md.
	 * Seeds the instance's customisation; the `ViewerCustomizationApi` methods
	 * on the returned instance (`hideRibbonTab`, `setCustomization`, ...)
	 * change it live. {@link hiddenActions} still applies and is unioned with it.
	 */
	/** Initial inspector visibility; omitted preserves the desktop/mobile default. */
	inspectorInitiallyOpen?: boolean;
	customization?: ViewerCustomization;
	/**
	 * Ribbon tabs the host adds after Help, as an Office add-in does. Each command runs its `run`
	 * callback and dispatches a bubbling `office-ribbon-add-in` event (`{ tab, command }`) from the
	 * viewer. `setRibbonAddIns` on the instance changes them live. A tab cannot take the id of a
	 * built-in tab, and a drop-down (`items`) is drawn as its items.
	 */
	ribbonAddIns?: readonly RibbonAddInTab[];
	/**
	 * PowerPoint's Ribbon Display Options at start (default `'always'`): `'always'` docks tabs
	 * and commands, `'tabs'` shows the tab row and lays a tab's commands over the slide when it
	 * is chosen, `'fullScreen'` hides the title bar and the ribbon behind a strip at the top.
	 * The user changes it from the ribbon; `setRibbonDisplay` changes it from the host.
	 */
	ribbonDisplay?: RibbonDisplayMode;
	/**
	 * Custom element-renderer registry. Defaults to `createDefaultRegistry()`;
	 * pass your own (or mutate the default via `getRegistry()`) to add or
	 * override element renderers.
	 */
	registry?: ElementRendererRegistry;
	/**
	 * Unit system for the View > Rulers tick labels (default `'inches'`, as
	 * PowerPoint does). Mirrors React's `rulerUnit` prop; the tick generator is
	 * shared with every other binding, so `'centimetres'` labels identically.
	 */
	rulerUnit?: RulerUnit;
	/**
	 * Opt-in WebGL SmartArt renderer (default `false`): renders `smartArt`
	 * elements as an extruded Three.js scene instead of the flat SVG layout.
	 * `three` is an optional peer dependency, lazily imported only when this is
	 * `true`; when it is unavailable or the scene fails to mount, the SVG
	 * renderer is used instead. Set once at construction (no runtime setter,
	 * mirroring the Vue/React/Angular bindings).
	 */
	smartArt3D?: boolean;
	/**
	 * Opt in to the interactive Three.js surface-chart renderer (default
	 * `false`). When `true`, `surface`/`surface3D` charts render as a
	 * WebGL mesh instead of
	 * the static SVG isometric projection. Chart marks are not
	 * selectable/draggable in this mode. `three` is an optional peer
	 * dependency, lazily imported only when this is `true`; when it is
	 * unavailable or the chart has no plottable grid, the SVG renderer is used
	 * instead. Set once at construction (no runtime setter, mirroring the
	 * Vue/React/Angular/Svelte bindings).
	 */
	surfaceChart3D?: boolean;
	/**
	 * Opt in to the interactive Three.js bar3D-chart renderer (default
	 * `false`). When `true`, `bar3D` charts render as real
	 * box meshes instead of the flat SVG
	 * oblique-projection illusion. Chart marks are not selectable/draggable in
	 * this mode. `three` is an optional peer dependency, lazily imported only
	 * when this is `true`; when it is unavailable, the chart has no plottable
	 * grid, or it is a horizontal 3-D Bar, the SVG renderer is used instead.
	 * Set once at construction (no runtime setter, mirroring the
	 * Vue/React/Angular/Svelte bindings).
	 */
	barChart3D?: boolean;
	/**
	 * Opt in to the interactive Three.js line3D-chart renderer (default
	 * `false`). When `true`, `line3D` charts render as real
	 * tube-path meshes, one per depth ("series") plane, instead of the flat SVG oblique-projection illusion. Chart
	 * marks are not selectable/draggable in this mode. `three` is an optional
	 * peer dependency, lazily imported only when this is `true`; when it is
	 * unavailable or the chart has no plottable grid, the SVG renderer is used
	 * instead. Set once at construction (no runtime setter, mirroring the
	 * Vue/React/Angular/Svelte bindings).
	 */
	lineChart3D?: boolean;
	/**
	 * Opt in to the interactive Three.js area3D-chart renderer (default
	 * `false`). When `true`, `area3D` charts render as real
	 * tube-path meshes plus a filled ribbon mesh per series, one per depth
	 * ("series") plane, instead of the flat
	 * SVG oblique-projection illusion. Chart marks are not selectable/draggable
	 * in this mode. `three` is an optional peer dependency, lazily imported
	 * only when this is `true`; when it is unavailable or the chart has no
	 * plottable grid, the SVG renderer is used instead. Set once at
	 * construction (no runtime setter, mirroring the Vue/React/Angular/Svelte
	 * bindings).
	 */
	areaChart3D?: boolean;
	/**
	 * Opt in to the interactive Three.js pie3D-chart renderer (default
	 * `false`). When `true`, `pie3D` charts render as real
	 * wedge meshes instead of the flat SVG
	 * oblique-projection illusion. Chart marks are not selectable/draggable in
	 * this mode. `three` is an optional peer dependency, lazily imported only
	 * when this is `true`; when it is unavailable or the chart has no
	 * plottable series, the SVG renderer is used instead. Set once at
	 * construction (no runtime setter, mirroring the
	 * Vue/React/Angular/Svelte bindings).
	 */
	pieChart3D?: boolean;
	/**
	 * Whether this application PERMITS recovery autosave (`@default true`).
	 *
	 * This is a policy ceiling, not the user's setting: the title-bar AutoSave
	 * switch (and File > Options > Save > AutoSave) is the preference expressed
	 * inside it, and it defaults to on.
	 *
	 *  - `false` turns recovery autosave off AND renders the switch inert, so a
	 *    user cannot enable what the application forbade.
	 *  - `true`, or omitting it, permits autosave and lets the user decide.
	 *
	 * When active, each local edit re-serializes the deck into the shared
	 * IndexedDB recovery store as a crash-safety net (it never replaces the
	 * user's real Save, and never clears the unsaved-changes flag). The toolbar
	 * shows a small status pill, and a snapshot left by a previous session
	 * raises the built-in recovery prompt as well as
	 * {@link PptxViewerCallbacks.onAutosaveRecovery}.
	 *
	 * Autosave additionally requires an editable viewer and an
	 * {@link PptxViewerOptions.autosaveFilePath} key, since there is otherwise
	 * nothing to write or nowhere to write it.
	 *
	 * @default true
	 */
	autosave?: boolean;
	/** Fired when the title-bar AutoSave control enables or disables recovery autosave. */
	onToggleAutosave?: (enabled: boolean) => void;
	/**
	 * Explicit cadence (ms) between the first unsaved edit and the persisted
	 * snapshot. Like {@link PptxViewerOptions.autosave} this is host policy, so
	 * it OUTRANKS the user's File > Options > Save > "Save AutoRecover
	 * information every N minutes". Omit it to leave the cadence to the user,
	 * which is the default: that Options value decides, falling back to the
	 * shared two-minute AutoRecover default.
	 *
	 * The debounce also has a ceiling: continuous editing still produces a
	 * snapshot once per interval instead of deferring one forever.
	 */
	autosaveIntervalMs?: number;
	/**
	 * Host-owned storage (`DocumentStorage` from `ooxml-core/embedding`). When set,
	 * Save and Save As hand the bytes to `storage.save()` instead of downloading
	 * them, and recovery autosave snapshots go to the storage's recovery methods
	 * (`readRecovery` / `writeRecovery` / `clearRecovery`) instead of IndexedDB
	 * when it provides them.
	 */
	storage?: DocumentStorage;
	/**
	 * Cloud places for File > Open (OneDrive through `createOneDriveFileProvider` from
	 * `ooxml-core/embedding/onedrive`, or a provider of your own). When non-empty, the Open page
	 * lists "This device" and one place per provider. A file opened from a place loads like a
	 * normal open (read-only when the service does not allow editing, or when `editable` /
	 * `readOnly` already forbid it); File > Save, Save As and recovery of that document go to the
	 * file's own storage instead of `storage`, until another document is loaded (`loadFile`,
	 * `loadUrl`, File > New, a device or recent open).
	 */
	fileProviders?: readonly CloudFileProvider[];
	/** Original file path, used as the IndexedDB recovery key (defaults to fileName, or 'presentation.pptx' for an unnamed deck). */
	filePath?: string;
	/**
	 * IndexedDB recovery key.
	 *
	 * @deprecated Use {@link filePath}, the name the other bindings use. When both are set,
	 * `filePath` wins.
	 */
	autosaveFilePath?: string;
	/**
	 * Start a real-time collaboration session immediately (Yjs over y-websocket
	 * or serverless y-webrtc). Local edits publish to peers and remote edits
	 * merge in granularly; a `role: 'viewer'` config forces read-only. Start or
	 * stop a session later with {@link PptxViewerInstance.startCollaboration} /
	 * {@link PptxViewerInstance.stopCollaboration}.
	 *
	 * Note: media/OLE/3D/ink binary payloads are not carried over the wire (a
	 * shared codec limitation), and a remote update replaces the whole local
	 * slide array, so a joiner's host-provided media can degrade.
	 */
	collaboration?: CollaborationInput;
	/**
	 * Prefilled values for the built-in Share/Broadcast dialogs' form fields
	 * (e.g. a host-generated display name), mirroring the Vue binding's
	 * `shareDefaults` prop. The broadcast dialog uses `userName` as the
	 * presenter's display name.
	 */
	shareDefaults?: ShareDefaults;
	/**
	 * Opt-in AI assistant (default: off). When supplied, a sparkles toggle
	 * appears in the title bar that opens a right-side chat panel wired to the
	 * framework-agnostic AI core (`pptx-viewer-shared/ai`). The panel and the
	 * optional `ai` SDK peer are dynamically imported only when the panel is
	 * first opened, so a viewer without this option pays nothing. The host owns
	 * the model connection (a backend `endpoint`, an in-browser `model`, or a
	 * custom `transport`); see {@link PptxAiConfig}.
	 *
	 * Pass a plain `PptxAiConfig` (supported and not deprecated), or the opaque
	 * handle `createAiAssistant(config)` returns (from `pptx-vanilla-viewer/ai`,
	 * the opt-in entry that brings the chat panel). Both open the same panel.
	 * Only a value from `createAiAssistant` is read as a handle; any other value
	 * is a plain config, which the viewer does not validate.
	 */
	ai?: PptxAiConfig | PptxAiAssistant;
}

/** The viewer handle returned by `createPptxViewer`. */
export interface PptxViewerInstance extends PowerPointViewerAPI, ViewerCustomizationApi {
	/** Load a presentation from bytes or a Blob/File (replaces the current one). */
	loadFile(file: Blob | ArrayBuffer | Uint8Array): Promise<void>;
	/** Fetch and load a presentation from a URL. */
	loadUrl(url: string): Promise<void>;
	/** Go to the next slide (no-op on the last slide). */
	next(): void;
	/** Go to the previous slide (no-op on the first slide). */
	prev(): void;
	/** Execute one guarded interactive group without a main-sequence advance. */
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
	/** Jump to a zero-based slide index (clamped). */
	goToSlide(index: number): void;
	/** Number of slides in the loaded presentation (0 when none). */
	getSlideCount(): number;
	/** Zero-based index of the visible slide. */
	getCurrentSlide(): number;
	/**
	 * Dismiss every compatibility warning toast of the current load, as the
	 * stack's "Dismiss all" button does. The next load shows its own warnings
	 * again; pass `showCompatibilityToasts: false` to never show the stack.
	 */
	dismissAllCompatToasts(): void;
	/** Editing zoom scale (1 = 100%), after fit resolution, also during a show. */
	getZoom(): number;
	/** Set an explicit zoom scale, or `'fit'` for fit-to-viewport. */
	setZoom(zoom: number): void;
	zoomIn(): void;
	zoomOut(): void;
	zoomToFit(): void;
	/** Apply a new viewer theme (pass `undefined` to reset to defaults). */
	setTheme(theme: ViewerTheme | undefined): void;
	/** Switch the UI locale (rebuilds the chrome labels). */
	setLocale(locale: string): void;
	/**
	 * Replace the host's fonts (the `fonts` option) at runtime: faces no longer listed are removed
	 * and new ones registered; the open deck stays. Resolves once they are registered.
	 */
	setFonts(fonts: readonly HostFont[] | null | undefined): Promise<void>;
	/**
	 * Show or hide the toolbar at runtime (the `showToolbar` option). Rebuilds the
	 * chrome only: the deck, unsaved edits and the undo history are kept.
	 */
	setShowToolbar(show: boolean): void;
	/** Enter presentation mode (real Fullscreen API). */
	enterPresentation(): Promise<void>;
	/** Exit presentation mode. */
	exitPresentation(): Promise<void>;
	/** Enable or disable editing at runtime (disabling clears the selection). */
	setEditable(editable: boolean): void;
	/** Make the deck read-only (true wins over `editable`) or lift that restriction at runtime. */
	setReadOnly(readOnly: boolean): void;
	/** Enable or disable editing inherited layout/master elements. */
	setEditTemplateMode(enabled: boolean): void;
	/** Undo the last edit (no-op when the undo stack is empty). */
	undo(): void;
	/** Redo the last undone edit (no-op when the redo stack is empty). */
	redo(): void;
	canUndo(): boolean;
	canRedo(): boolean;
	/** Serialise the (edited) presentation to `.pptx` bytes and clear dirty. */
	save(format?: PptxSaveFormat): Promise<Uint8Array>;
	/** Save and download a presentation in a supported OpenXML format. */
	downloadAs(format: PptxSaveFormat, fileName?: string): Promise<void>;
	/** `save()` + trigger a browser download (default `presentation.pptx`). */
	downloadPptx(fileName?: string): Promise<void>;
	/** Delete the selected element (no-op without a selection). */
	deleteSelected(): void;
	/** Id of the selected element, or `null`. */
	getSelectedElementId(): string | null;
	/**
	 * Export a slide as a PNG download (defaults to the current slide). Renders
	 * the slide off-screen at scale 1 and rasterises it with `html2canvas-pro`
	 * (dynamically imported), so the first call pays a one-time load cost.
	 */
	exportSlidePng(index?: number): Promise<void>;
	/** Copy a slide to the system clipboard as a PNG image. */
	copySlideAsImage(index?: number): Promise<void>;
	/**
	 * Export every slide as a multi-page PDF download (one slide per page).
	 * `jspdf` is dynamically imported on first use.
	 */
	exportPdf(options?: ExportPdfOptions): Promise<void>;
	/**
	 * Export every slide as an animated GIF download (one frame per slide,
	 * `slideDurationMs` per frame). Slides are captured off-screen like
	 * `exportSlidePng` and encoded with the shared pure-JS GIF89a encoder.
	 */
	exportGif(options?: ExportGifOptions): Promise<void>;
	/**
	 * Export every slide as a WebM video download: each captured slide is held
	 * for its configured duration on a canvas stream recorded by
	 * `MediaRecorder` (codec picked from the shared WebM candidates).
	 */
	exportVideo(options?: ExportVideoOptions): Promise<void>;
	/**
	 * Assemble the printable document (slides / notes / handouts / outline)
	 * and open it in a new print window. Resolves `false` when the popup was
	 * blocked: browsers typically only allow `window.open` inside a user
	 * gesture, so call this from a click handler (or pass a custom
	 * `openPrintWindow` that writes into an iframe you own).
	 */
	print(options?: PrintOptions): Promise<boolean>;
	/**
	 * Serialize the deck to `pptx-viewer-json` and trigger a browser download
	 * (the File > Export > "Export as JSON" backstage card). Synchronous: the
	 * JSON is built from the live viewer state, no rasterisation involved.
	 */
	exportJson(): void;
	/** The element-renderer registry in effect (extension point). */
	getRegistry(): ElementRendererRegistry;
	/**
	 * Escape hatch: the live `pptx-viewer-core` handler for the loaded file
	 * (or `null`). Enables advanced operations (save, markdown conversion,
	 * archive access) without extra APIs here.
	 */
	getHandler(): PptxHandler | null;
	/**
	 * Start (or restart) a real-time collaboration session. Resolves once the
	 * transport is created; connection status arrives via
	 * {@link PptxViewerCallbacks.onCollaborationStatus}.
	 */
	startCollaboration(config: CollaborationInput): Promise<void>;
	/** Stop the active collaboration session (no-op when none is running). */
	stopCollaboration(): void;
	/** Current collaboration connection status (`'disconnected'` when inactive). */
	getCollaborationStatus(): ConnectionStatus;
	/** The shared `CollaborationState` (the off state when no session is active). */
	getCollaborationState(): CollaborationState;
	/** Force an immediate autosave snapshot (no-op when autosave is disabled). */
	autosaveNow(): Promise<void>;
	/** Enable or disable recovery autosave without rebuilding the viewer. */
	setAutosaveEnabled(enabled: boolean): void;
	/** Whether recovery autosave is currently enabled. */
	isAutosaveEnabled(): boolean;
	/**
	 * Replace the host's ribbon tabs (the `ribbonAddIns` option); an empty list removes them.
	 * Removing the tab that is showing returns the ribbon to its default tab.
	 */
	setRibbonAddIns(tabs: readonly RibbonAddInTab[]): void;
	/**
	 * Set the Ribbon Display Options mode (`'always'`, `'tabs'` or `'fullScreen'`) from the host.
	 * `onRibbonDisplayChange` is not called for it.
	 */
	setRibbonDisplay(mode: RibbonDisplayMode): void;
	/** The current Ribbon Display Options mode. */
	getRibbonDisplay(): RibbonDisplayMode;
	/** Tear down DOM, listeners, Blob URLs, and the core handler. */
	destroy(): void;
}
