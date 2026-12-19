import { initialInspectorOpen } from 'ooxml-ui/pptx';
import type {
	DeckWebfontProgress,
	CanvasSize,
	CompatibilityWarningToast,
	CropSession,
	ElementClipboardPayload,
	FindResult,
	FreeformToolKind,
	InlineTextSelection,
	Guide,
	ReadOnlyBannerPasswordError,
	ReadOnlyRecommendation,
	RemoteCursor,
	RunProgramNotice,
	SanitizedPresence,
	SlideSizeEmu,
} from 'ooxml-ui/pptx';
import { DEFAULT_CANVAS_HEIGHT, DEFAULT_CANVAS_WIDTH, DEFAULT_STROKE_COLOR } from 'ooxml-ui/pptx';
import type {
	MasterViewTab,
	ParsedTableStyleMap,
	PptxAppProperties,
	PptxCommentAuthor,
	PptxCoreProperties,
	PptxCustomProperty,
	PptxCustomShow,
	PptxEmbeddedFont,
	PptxElement,
	PptxHandoutMaster,
	PptxHeaderFooter,
	PptxModernCommentAuthor,
	PptxModifyVerifier,
	PptxNotesMaster,
	PptxPresentationProperties,
	PptxSection,
	PptxSlideMaster,
	PptxSlide,
	PptxTagCollection,
	PptxThemeColorScheme,
	PptxThemeFontScheme,
	PptxThemeFormatScheme,
	PptxThemeOption,
	PptxViewProperties,
	SignatureSummary,
} from 'pptx-viewer-core';

import type { ChartPartSelection } from '../render';

/** Why the last password attempt failed; see `checkModifyPassword` (`ooxml-ui/pptx`). */
export type ModifyPasswordErrorReason = ReadOnlyBannerPasswordError;

/** `zoom` is either an explicit scale factor (1 = 100%) or fit-to-viewport. */
export type ZoomLevel = number | 'fit';

/**
 * The Draw ribbon tab's active tool. `'select'` means normal editing gestures
 * (move/resize/rotate/inline-edit) apply on the stage; every other value
 * routes stage pointer events to the ink-drawing gesture controller instead
 * (see `editor-draw-gestures.ts`).
 */
export type DrawTool = 'select' | 'pen' | 'highlighter' | 'eraser' | 'freeform';

/**
 * The vanilla viewer's reactive view state. Kept intentionally flat and small;
 * everything here is what the DOM render layer consumes.
 */
export interface ViewerState {
	/** Parsed slides (image/media URLs already patched in by the load pipeline). */
	slides: PptxSlide[];
	/** Presentation sections used to group slides in the thumbnail rail. */
	sections: PptxSection[];
	presentationProperties: PptxPresentationProperties;
	/**
	 * View properties (`ppt/viewProps.xml`, `p:viewPr`): grid spacing, snap /
	 * guide toggles, last view, splitter state, etc. `gridSpacing` lives here,
	 * NOT on `presentationProperties` -- `p:gridSpacing` is a child of
	 * `p:viewPr`, and a real PowerPoint file never populates it under
	 * `p:presentationPr`.
	 */
	viewProperties: PptxViewProperties | undefined;
	headerFooter: PptxHeaderFooter;
	firstSlideNumber?: number | undefined;
	coreProperties?: PptxCoreProperties;
	appProperties?: PptxAppProperties;
	customProperties: PptxCustomProperty[];
	customShows: PptxCustomShow[];
	/** Office 2021 (p188) comment authors, for the `@`-mention typeahead. */
	modernCommentAuthors: PptxModernCommentAuthor[];
	/** Legacy `ppt/commentAuthors.xml` authors, mapped into the typeahead too. */
	commentAuthors: PptxCommentAuthor[];
	/**
	 * The custom show a started slide show is restricted to, or null for the
	 * whole deck. Custom shows were definable here but nothing could select one,
	 * so picking a show had no effect on what actually presented; this is the
	 * state the show-order rule needs to honour membership (React, Vue and
	 * Angular each hold the same id).
	 */
	activeCustomShowId: string | null;
	embeddedFonts: PptxEmbeddedFont[];
	/**
	 * Bumped whenever a catalogue webfont's glyph-outline bytes are newly
	 * registered into `glyph-outline-cache.ts`'s `GlyphOutlineFontCache` (see
	 * `PptxViewer.ts`'s webfonts subscription). Not read for its value: only
	 * listed in `state-sync.ts`'s repaint condition so a WordArt envelope
	 * glyph that just became outline-warpable repaints without needing any
	 * OTHER field to also change.
	 */
	outlineFontsTick: number;
	/**
	 * File > Fonts > "Embed fonts in the file". Read by the save path, which
	 * hands it to the shared `embeddedFontSaveOptions`: off passes
	 * `embeddedFontList: null` and strips `p:embeddedFontLst`, the `/font`
	 * relationships and the `.fntdata` parts, while on leaves core's lossless
	 * re-embed alone. Seeded per load from {@link embeddedFonts} (see
	 * `describeFontEmbedding`), because a deck that arrived with embedded fonts
	 * keeps them on save and the switch has to say so. It used to be a private
	 * field on `PptxViewer` that nothing downstream read, so moving it produced a
	 * byte-identical file.
	 */
	embedFonts: boolean;
	/**
	 * The loaded deck's verified signature state, absent when it carries no
	 * signature parts. Every signature surface derives from
	 * `signatureStatusView(signatures, locale)`; a deck reads as signed only when
	 * its signatures verify.
	 */
	signatures: SignatureSummary | undefined;
	isPasswordProtected: boolean;
	/**
	 * The File > Info > Protect Presentation secret, or null when the deck saves
	 * in the clear. Read by the save path and handed to the shared
	 * `planDeckSave`, which routes a protected save through `saveEncrypted` so
	 * the produced file is an encrypted OLE2 container, not a plain ZIP.
	 * Deliberately separate from {@link isPasswordProtected}, which the LOAD
	 * pipeline also sets for a deck that merely arrived protected.
	 */
	presentationPassword: string | null;
	/** Inherited layout/master elements, separated so interaction can be gated. */
	templateElementsBySlideId: Record<string, PptxElement[]>;
	/** Parsed slide masters and layouts used by the dedicated master canvas. */
	slideMasters: PptxSlideMaster[];
	/** Theme parts discovered in the package (inspector THEME card). */
	themeOptions: PptxThemeOption[];
	/** Parsed notes master and its portrait page size. */
	notesMaster?: PptxNotesMaster;
	notesCanvasSize?: CanvasSize;
	/** Parsed handout master. */
	handoutMaster?: PptxHandoutMaster;
	/** Whether the loaded package contains a VBA project. */
	hasMacros: boolean;
	/** Active master-workspace tab. */
	masterViewTab: MasterViewTab;
	/** Preview layout used by the handout master workspace. */
	handoutSlidesPerPage: number;
	/** Active master/layout canvas, or null for normal slide view. */
	masterViewTarget: { masterIndex: number; layoutIndex: number | null } | null;
	/** Slide canvas size in CSS pixels. */
	canvasSize: CanvasSize;
	/**
	 * The deck's `p:sldSz` in EMU, seeded from the parse and re-written by the
	 * inspector's Slide Size preset / orientation controls.
	 *
	 * Held alongside {@link canvasSize} rather than derived from it because the
	 * pixel size is lossy: Ledger is 12179300 EMU (1278.5px), so a round-trip
	 * through an integer pixel would move it 6350 EMU and cost the deck its
	 * `ppSlideSizeLedgerPaper` identity. `resolveSlideSizeSelection` decides
	 * which of the two wins at save time.
	 */
	slideSize?: SlideSizeEmu;
	/** Archive-path to displayable URL map for media + poster frames. */
	mediaDataUrls: Map<string, string>;
	/** Presentation theme colours used by scheme-based rendering. */
	colorScheme?: PptxThemeColorScheme;
	/** Presentation theme fonts used by table-style font resolution. */
	fontScheme?: PptxThemeFontScheme;
	/** Presentation theme format scheme, for table styles' theme fill and line references. */
	formatScheme?: PptxThemeFormatScheme;
	/** The loaded theme's name (inspector THEME EDITOR card). */
	themeName?: string;
	/**
	 * True while a Design gallery hover preview shows over the slides: autosave and collaboration
	 * then keep to the real document, and nothing here is an edit.
	 */
	deckStyleHeld: boolean;
	/**
	 * Families the user registered from a local font file this session
	 * (File > Options > Fonts, off by default).
	 *
	 * Session state, never persisted and never written into the deck: the font
	 * binary is the user's, not ours to store.
	 */
	customFontFamilies: string[];
	/**
	 * Families of the host's fonts (the `fonts` option) registered and loaded; the font picker
	 * offers them ahead of {@link customFontFamilies}.
	 */
	hostFontFamilies: string[];
	/** Tag collections parsed from `ppt/tags/*.xml` (inspector TAGS card). */
	tagCollections: PptxTagCollection[];
	/** Parsed presentation table styles keyed by style id. */
	tableStyleMap?: ParsedTableStyleMap;
	/** `ppt/tableStyles.xml`'s `<a:tblStyleLst @def>` default style GUID. */
	tableStylesDefaultId?: string;
	/**
	 * Style GUIDs deleted from `tableStyleMap` via the table style editor,
	 * pending removal from `ppt/tableStyles.xml` on the next save. See
	 * `tableStyleSaveOptions` / `applyTableStyleDelete` in `pptx-viewer-shared`.
	 */
	tableStylesToDelete: string[];
	/** Zero-based index of the visible slide. */
	currentSlide: number;
	/** Requested zoom (explicit factor or fit-to-viewport). */
	zoom: ZoomLevel;
	/** True while a load is in flight. */
	loading: boolean;
	/**
	 * Names the presentation load the deck comes from: each load and each collaboration join whose
	 * room replaced the slides bumps it, and nothing else does (edits, master and layout changes and
	 * slide paste keep it). The AI bridge's `getDeckLoad`.
	 */
	deckLoad: number;
	/** Webfont download progress while a load waits for the deck's fonts (after a short delay). */
	fontProgress?: DeckWebfontProgress | null;
	/** Error message from the last failed load, or null. */
	error: string | null;
	/** True while presentation (fullscreen) mode is active. */
	presenting: boolean;
	/**
	 * True once the show has run past its last slide and the black "End of slide
	 * show" screen is up. It MUST be surfaced: while it is up the next input
	 * either goes nowhere (backward) or ends the show (forward), so a deck that
	 * kept painting its last slide looked stuck and swallowed every advance.
	 */
	endOfShow: boolean;
	/**
	 * True for a single render pass when the show stepped BACKWARD onto the
	 * current slide, so its builds are seeded already-complete (PowerPoint).
	 */
	enteringBackward?: boolean;
	/** True when editing interactions (select/move/resize/...) are enabled. */
	editable: boolean;
	/**
	 * True while a freshly-opened deck is held read-only by Trust Center >
	 * "Open documents in Protected View" (see `shouldOpenInProtectedView`).
	 * While set, `editable` is forced off regardless of the host's own
	 * `editable` option; the "Enable Editing" banner clears it for the session.
	 */
	protectedView: boolean;
	/** Id of the selected element on the current slide, or null. */
	selectedElementId: string | null;
	/** All selected top-level element ids; the primary selection is listed last. */
	selectedElementIds: string[];
	/** Active table cell for cell-scoped inspector formatting. */
	selectedTableCell: { row: number; column: number } | null;
	/** Shift-select range of active table cells, including the anchor. */
	selectedTableCells: Array<{ row: number; column: number }>;
	/** Active rich-text range captured from the inline editor. */
	selectedTextRange: InlineTextSelection | null;
	/**
	 * On-canvas chart part selection (a clicked bar/dot/slice/series line),
	 * surfaced to the chart inspector's data grid + point-index picker. Cleared
	 * whenever the general element selection changes (see `selectionState`).
	 */
	chartPartSelection: ChartPartSelection | null;
	/**
	 * The Find bar's matches and current match, which the editing canvas marks in
	 * the text (`findTextHighlightsByElement`). Set by the ribbon's Find & Replace
	 * session, or by a host find bar (the building blocks).
	 */
	findMatches: readonly FindResult[];
	findMatchIndex: number;
	/**
	 * The chart element Chart Format > Current Selection and the chart Format pane
	 * target (`chartArea`, `series:0`, ...), for the chart `elementId`. Read it
	 * through `chartFormatTargetOf`, which falls back to the chart area once
	 * another element is selected.
	 */
	chartFormat: { elementId: string; target: string } | null;
	/** The chart Format task pane is open (only shown while a chart is selected). */
	chartFormatPaneOpen: boolean;
	/** Source element id while the one-shot Format Painter is armed. */
	formatPainterSourceId: string | null;
	/** When true, selection and element mutations target inherited template elements. */
	editTemplateMode: boolean;
	/** True when the document has unsaved edits (cleared by a save). */
	dirty: boolean;
	/**
	 * True while a pointer gesture (drag/resize/rotate) is in flight. Thumbnail
	 * re-renders are deferred until the gesture ends.
	 */
	interactionActive: boolean;
	/**
	 * True when the speaker-notes panel body is expanded. Persists across slide
	 * navigation for the life of the viewer instance (in-memory only).
	 */
	notesExpanded: boolean;
	/** True when the right-hand property inspector panel is shown (editing chrome). */
	inspectorOpen: boolean;
	/** Remote collaborators currently in the session (empty when not collaborating). */
	remotePresences: SanitizedPresence[];
	/** Remote cursors visible on the current slide, projected from `remotePresences`. */
	cursors: RemoteCursor[];
	/** Client id of the peer the local user is following, or null when free. */
	followedClientId: number | null;
	/** In-memory clipboard payload from the last copy/cut, or null. */
	clipboardPayload: ElementClipboardPayload | null;
	/** The Paste Options toolbar's target: the elements a normal paste just inserted. */
	pasteOptionsToolbar: { id: string; sourceClone: PptxElement }[] | null;
	/** Active Draw ribbon tool; `'select'` disables the ink-drawing gesture controller. */
	drawTool: DrawTool;
	/** The shape in Edit Points mode (right-click > Edit Points), or null. */
	editPointsElementId: string | null;
	/** The armed Freeform: Shape / Curve drawing tool, or null. */
	freeformTool: FreeformToolKind | null;
	/** Stroke colour for the pen/highlighter tools. */
	drawColor: string;
	/** Stroke width (px) for the pen/highlighter tools. */
	drawWidth: number;
	showGrid: boolean;
	showRulers: boolean;
	snapToGrid: boolean;
	snapToShape: boolean;
	/**
	 * Whether the drawing guides are painted on the stage (View > Guides).
	 *
	 * Visibility only: `guides` keeps the full list either way, so hiding them
	 * neither drops a guide from the saved deck nor stops a drag snapping to
	 * one. Guide visibility and shape snapping are separate settings and each
	 * has its own View-tab control.
	 */
	showGuides: boolean;
	guides: Guide[];
	eyedropperActive: boolean;
	/**
	 * The on-canvas picture crop session (Picture Format > Crop), or null when
	 * crop mode is off. Holds the pre-crop snapshot Escape restores.
	 */
	cropSession: CropSession | null;
	spellCheckEnabled: boolean;
	/**
	 * The user chose Enable Content on the security bar for this presentation, in this viewer
	 * only (`resolveExternalContentView`). Reset on every load; a collaborator's choice never
	 * reaches it.
	 */
	externalContentEnabled: boolean;
	/** The user closed the security bar for this presentation. Reset on every load. */
	externalContentBarClosed: boolean;
	/**
	 * Whether the loaded deck recommends opening read-only (`p:modifyVerifier`
	 * or `docProps/custom.xml`'s "Mark as Final"), and why; null when it does
	 * not. See `readOnlyRecommendation` in `pptx-viewer-shared`. Reset on every
	 * load.
	 */
	readOnlyRecommendation: ReadOnlyRecommendation | null;
	/**
	 * Whether the read-only recommendation banner has been closed for this
	 * load, by either "Edit anyway" or the plain dismiss button. Independent
	 * from whether editing is actually locked: "Dismiss" hides the banner but
	 * keeps the lock, only "Edit anyway" lifts it too (see
	 * {@link readOnlyEditAnyway}).
	 */
	readOnlyBannerDismissed: boolean;
	/**
	 * Whether "Edit anyway" (or the right password) lifted the read-only
	 * recommendation's lock for this load. The lock is ANDed into the editable
	 * state, so the host's `setEditable(true)` does not lift it. Optional so a
	 * host state built before this field still type-checks; missing reads as
	 * false (`createInitialViewerState` sets it).
	 */
	readOnlyEditAnyway?: boolean;
	/**
	 * The loaded deck's raw `p:modifyVerifier`, kept alongside
	 * {@link readOnlyRecommendation} so `submitReadOnlyPassword` can check a
	 * candidate password against it (`checkModifyPassword`, `pptx-viewer-shared`).
	 */
	modifyVerifier?: PptxModifyVerifier;
	/**
	 * Whether the read-only recommendation banner's inline password prompt is
	 * open (replaces "Edit anyway"/"Dismiss" while true). Only reachable when
	 * `readOnlyRecommendation.requiresPassword` is set.
	 */
	readOnlyPasswordPromptOpen: boolean;
	/** Reason the last password attempt failed, or null before any attempt / after success. */
	readOnlyPasswordError: ModifyPasswordErrorReason | null;
	/** True while a submitted password is being checked; disables the form. */
	readOnlyCheckingPassword: boolean;
	/**
	 * Which password check a result belongs to (`ReadOnlySession.passwordCheck`
	 * in `ooxml-ui/pptx`): a new load, Cancel and every new check move it on,
	 * so a check that finishes late is dropped. Optional like
	 * {@link readOnlyEditAnyway}; missing reads as 0.
	 */
	readOnlyPasswordCheck?: number;
	/**
	 * Compatibility-warning toasts for the current load (deck-level
	 * `data.warnings` concatenated with every slide's own `warnings`, deduped
	 * by code through the shared `compatibilityWarningToasts`). Load
	 * diagnostics, not auto-hiding; cleared on the next load. Dismissing a
	 * toast (or all of them) removes it from this list.
	 */
	compatToasts: CompatibilityWarningToast[];
	/**
	 * Non-blocking notices for a running show's `ppaction://program` ("Run
	 * program") action clicks (see `buildRunProgramNotice`, `pptx-viewer-shared`).
	 * A browser cannot launch a local executable, so each click appends one
	 * notice naming the resolved command instead of doing nothing or blocking
	 * the show with a native dialog. Unlike {@link compatToasts} (seeded once
	 * per load), this grows per click and is cleared only by dismissal.
	 */
	runProgramNotices: RunProgramNotice[];
}

export function createInitialViewerState(inspectorInitiallyOpen?: boolean): ViewerState {
	return {
		slides: [],
		sections: [],
		presentationProperties: {},
		viewProperties: undefined,
		headerFooter: {},
		coreProperties: undefined,
		appProperties: undefined,
		customProperties: [],
		customShows: [],
		modernCommentAuthors: [],
		commentAuthors: [],
		activeCustomShowId: null,
		embeddedFonts: [],
		outlineFontsTick: 0,
		embedFonts: true,
		customFontFamilies: [],
		hostFontFamilies: [],
		signatures: undefined,
		isPasswordProtected: false,
		presentationPassword: null,
		templateElementsBySlideId: {},
		slideMasters: [],
		themeOptions: [],
		notesMaster: undefined,
		notesCanvasSize: undefined,
		handoutMaster: undefined,
		hasMacros: false,
		masterViewTab: 'slides',
		handoutSlidesPerPage: 4,
		masterViewTarget: null,
		canvasSize: { width: DEFAULT_CANVAS_WIDTH, height: DEFAULT_CANVAS_HEIGHT },
		slideSize: undefined,
		mediaDataUrls: new Map(),
		colorScheme: undefined,
		fontScheme: undefined,
		formatScheme: undefined,
		themeName: undefined,
		deckStyleHeld: false,
		tagCollections: [],
		tableStyleMap: undefined,
		tableStylesDefaultId: undefined,
		tableStylesToDelete: [],
		currentSlide: 0,
		zoom: 'fit',
		loading: false,
		deckLoad: 0,
		error: null,
		presenting: false,
		endOfShow: false,
		enteringBackward: false,
		editable: false,
		protectedView: false,
		selectedElementId: null,
		selectedElementIds: [],
		selectedTableCell: null,
		selectedTableCells: [],
		selectedTextRange: null,
		chartPartSelection: null,
		findMatches: [],
		findMatchIndex: -1,
		chartFormat: null,
		chartFormatPaneOpen: false,
		formatPainterSourceId: null,
		editTemplateMode: false,
		dirty: false,
		interactionActive: false,
		notesExpanded: false,
		inspectorOpen: initialInspectorOpen(inspectorInitiallyOpen),
		remotePresences: [],
		cursors: [],
		followedClientId: null,
		clipboardPayload: null,
		pasteOptionsToolbar: null,
		drawTool: 'select',
		editPointsElementId: null,
		freeformTool: null,
		drawColor: DEFAULT_STROKE_COLOR,
		drawWidth: 3,
		showGrid: false,
		showRulers: false,
		snapToGrid: false,
		snapToShape: true,
		showGuides: true,
		guides: [],
		eyedropperActive: false,
		cropSession: null,
		spellCheckEnabled: false,
		externalContentEnabled: false,
		externalContentBarClosed: false,
		readOnlyRecommendation: null,
		readOnlyBannerDismissed: false,
		readOnlyEditAnyway: false,
		modifyVerifier: undefined,
		readOnlyPasswordPromptOpen: false,
		readOnlyPasswordError: null,
		readOnlyCheckingPassword: false,
		readOnlyPasswordCheck: 0,
		compatToasts: [],
		runProgramNotices: [],
	};
}

/** Clamp a slide index into the valid range for the given slide count. */
export function clampSlideIndex(index: number, slideCount: number): number {
	if (slideCount <= 0) {
		return 0;
	}
	return Math.min(Math.max(Math.trunc(index), 0), slideCount - 1);
}
