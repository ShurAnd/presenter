import type { RibbonViewZoom } from 'ooxml-ui/pptx';
import {
	EMPTY_RESOLVED_CUSTOMIZATION,
	FREEFORM_TOOL_IDS,
	isDrawingToolVisible,
} from 'ooxml-ui/pptx';
import type {
	FreeformToolKind,
	ResolvedCustomization,
	RibbonTransitionDraft,
	ViewerOptionsStore,
} from 'ooxml-ui/pptx';
import type {
	ParsedTableStyleMap,
	PptxPresentationProperties,
	PptxSaveFormat,
	PptxSlide,
	PptxSlideTransition,
	TextSegment,
} from 'pptx-viewer-core';

import type { EditActions } from './editor/editor-edit-ops';
import type { FindReplaceActions } from './editor/editor-find-replace-actions';
import { createLazyActions } from './editor/editor-lazy-actions';
import type { DrawTool } from './state';
import type { ChromeOptions } from './ui';
import type { RegionSet } from './ui/region-set';
import type { BackstageCloudFiles } from './ui/ribbon/ribbon-types';

/** No File > Open cloud places (the host passed no `fileProviders`). */
const NO_CLOUD_FILES: BackstageCloudFiles = { providers: [], locale: undefined, open: () => {} };

/**
 * The subset of {@link PptxViewer} behaviour the chrome (ribbon + notes
 * panel) needs to call back into. Kept as a narrow interface (not the whole
 * class) so this module has no circular dependency on `PptxViewer`.
 */
export interface ChromeCallbackDeps {
	viewZoom?: RibbonViewZoom | undefined;
	subtitleOptionsStore?(): ViewerOptionsStore | undefined;
	prev(): void;
	next(): void;
	/** Set an ABSOLUTE stage scale (the units the pinch gesture reports). */
	setZoom(zoom: number): void;
	zoomIn(): void;
	zoomOut(): void;
	zoomToFit(): void;
	togglePresentation(): void;
	/** Return to the normal editing view (exit presentation + close slide sorter). */
	returnToNormalView(): void;
	undo(): void;
	redo(): void;
	save(): void;
	downloadAs(format: PptxSaveFormat): Promise<void>;
	toggleAutosave(): boolean;
	startPresentationFromBeginning(): void;
	startPresentationFromCurrent(): void;
	openPresenterView(): void;
	openBroadcast(): void;
	openShare(): void;
	toggleNotes(): void;
	openAccessibility(): void;
	openSettings(tab?: 'general' | 'shortcuts'): void;
	/** The host's resolved UI customisation, read lazily by the ribbon builders. */
	getCustomization?(): ResolvedCustomization;
	/** The chrome's region set (host File tab pages and replaced page bodies). */
	getRegionSet?(): RegionSet;
	openHeaderFooter(): void;
	openCompare(): void;
	openSetUpSlideShow(): void;
	/** PowerPoint's Hide Slide: toggle the active slide's skip-in-show flag. */
	toggleHideCurrentSlide(): void;
	startRehearsal(): void;
	toggleSubtitles(): void;
	openSelectionPane(): void;
	openSlideSorter(): void;
	/** Open Reading View (windowed deck at full window size). */
	openReadingView(): void;
	/** Open Outline view (the deck as editable indented text). */
	openOutlineView(): void;
	openComments(toggle?: boolean): void;
	/** The deck's slides and active slide, read straight from the store (the editor is built after the chrome). */
	getSlides?(): readonly PptxSlide[];
	getCurrentSlide?(): number;
	getGraphicTarget?: import('ooxml-ui/pptx').RibbonInsertState['getGraphicTarget'];
	openHyperlink(): void;
	openCustomShows(): void;
	openDocumentProperties(): void;
	openFontEmbedding(): void;
	openDigitalSignatures(): void;
	openPasswordProtection(): void;
	openVersionHistory(): void;
	toggleTemplateEditing(): void;
	toggleMasterNavigation(): void;
	/** Show/hide the right-hand property inspector panel. */
	toggleInspector(): void;
	/** The viewer's Format pane controller (one per viewer). */
	formatPane?: import('ooxml-ui/pptx').FormatPaneController;
	/** The viewer's Ribbon Display Options state. */
	getRibbonDisplay(): import('ooxml-ui/pptx').RibbonDisplayController;
	/** Select a single element by id (inspector Elements tab). */
	selectElement(id: string): void;
	/** Drop the current selection (Design > Slide Size opens the deck panel). */
	clearSelection(): void;
	goToSlide(index: number): void;
	/** Insert a new slide after `afterIndex` (the thumbnail menu's New Slide, and Enter on a focused thumbnail). */
	addSlide(afterIndex?: number): void;
	/** The slides pane thumbnail menu's multi-select bulk Duplicate. */
	duplicateSlides(indexes: number[]): void;
	/** The slides pane thumbnail menu's multi-select bulk Delete. */
	deleteSlides(indexes: number[]): void;
	/** The slides pane thumbnail menu's multi-select bulk Hide/Show. */
	toggleHideSlides(indexes: number[]): void;
	commitNotes(notes: string, notesSegments?: TextSegment[]): void;
	exportSlidePng(): Promise<void>;
	copySlideAsImage(): Promise<void>;
	exportPdf(): Promise<void>;
	exportGif(): Promise<void>;
	exportVideo(): Promise<void>;
	exportJson(): void;
	print(): Promise<boolean>;
	openFile(): void;
	openRecentFile(key: string): void;
	createPresentation(templateId: string): void;
	/** The host's `fileProviders` as File > Open places. */
	getCloudFiles?(): BackstageCloudFiles | undefined;
	/** Lazily resolve the editor's edit actions (editor is built after chrome). */
	getEditActions(): EditActions;
	/**
	 * File > Options > Advanced > "Properties follow chart data point for
	 * current workbook", read fresh on every chart category removal.
	 */
	getChartFollowDataPoint(): boolean;
	/**
	 * File > Options > Advanced > "Quickly access this number of Recent
	 * Documents" (0-50), read fresh whenever the File backstage's Recent list
	 * loads.
	 */
	getRecentPresentationsCount(): number;
	/** The host `storage` option: Recent and Account read its recovery store when it has one. */
	getStorage?(): import('ooxml-ui/pptx').DocumentStorage | undefined;
	/**
	 * Store reads the ribbon needs WHILE IT IS BEING BUILT, which is before the
	 * editor exists: the Transitions tab seeds its draft from the active slide
	 * and the Slide Show tab's Options checkboxes from the deck's show settings.
	 * Routing them through `getEditActions` would dereference an editor that is
	 * not there yet.
	 */
	readTransitionDraft(): RibbonTransitionDraft;
	/** The ACTIVE slide's raw transition, for fields the draft does not carry (the Sound picker). */
	readTransition(): PptxSlideTransition | undefined;
	presentationProperties(): PptxPresentationProperties;
	/** Lazily resolve the editor's find/replace actions (same timing as edit actions). */
	getFindReplaceActions(): FindReplaceActions;
	/** Design > Browse Themes: re-theme the deck with a shared gallery preset. */
	applyPresentationTheme(presetId: string): void;
	/** Switch the Draw ribbon tab's active tool. */
	setDrawTool(tool: DrawTool): void;
	/** Arm (or, with null, disarm) the Freeform: Shape / Curve drawing tool. */
	armFreeformTool?(tool: FreeformToolKind | null): void;
	/** Set the pen/highlighter stroke colour (Draw tab). */
	setDrawColor(color: string, committed?: boolean): void;
	/** Set the pen/highlighter stroke width (Draw tab). */
	setDrawWidth(width: number): void;
	/**
	 * The deck's parsed `ppt/tableStyles.xml` map, for the table properties
	 * panel's "Edit style...". `undefined` means the deck has no table styles
	 * part; the button then simply does not render.
	 */
	getTableStyleMap(): ParsedTableStyleMap | undefined;
	/** The current theme colour map (scheme key -> hex), for resolving scheme-based table style colours. */
	getThemeColorMap(): Record<string, string> | undefined;
}

/**
 * Build the ribbon handler bundle + chrome callbacks wired to the viewer's
 * own methods. Extracted from `PptxViewer.mountChrome` (pure wiring, no state
 * of its own) to keep the orchestrator class focused on lifecycle/public API.
 */
export function buildChromeCallbacks(
	deps: ChromeCallbackDeps,
): Pick<
	ChromeOptions,
	'ribbonHandlers' | 'inspectorHandlers' | 'onSelectSlide' | 'onToggleNotes' | 'onCommitNotes'
> {
	const ribbonHandlers: ChromeOptions['ribbonHandlers'] = {
		nav: {
			prev: () => deps.prev(),
			next: () => deps.next(),
			zoomIn: () => deps.zoomIn(),
			zoomOut: () => deps.zoomOut(),
			zoomToFit: () => deps.zoomToFit(),
			viewZoom: deps.viewZoom,
			togglePresentation: () => deps.togglePresentation(),
			normalView: () => deps.returnToNormalView(),
			toggleNotes: () => deps.toggleNotes(),
			openAccessibility: () => deps.openAccessibility(),
			openSettings: (tab) => deps.openSettings(tab),
			getCustomization: deps.getCustomization,
			openHeaderFooter: () => deps.openHeaderFooter(),
			openCompare: () => deps.openCompare(),
			openSelectionPane: () => deps.openSelectionPane(),
			openSlideSorter: () => deps.openSlideSorter(),
			openReadingView: () => deps.openReadingView(),
			openOutlineView: () => deps.openOutlineView(),
			openComments: (toggle) => deps.openComments(toggle),
			reviewComments: {
				slides: () => deps.getSlides?.() ?? [],
				currentSlide: () => deps.getCurrentSlide?.() ?? 0,
				goToSlide: (index) => deps.goToSlide(index),
				// The pane renders its own rows; only open one when no comment rows are on screen.
				ensureCommentsOpen: () => {
					if (!document.querySelector('[data-comment-id]')) {
						deps.openComments();
					}
				},
				applyComments: (changes) => deps.getEditActions().comments.applyChanges(changes),
			},
			openHyperlink: () => deps.openHyperlink(),
			toggleTemplateEditing: () => deps.toggleTemplateEditing(),
			toggleMasterView: () => deps.toggleMasterNavigation(),
			toggleInspector: () => deps.toggleInspector(),
			...(deps.formatPane
				? {
						requestFormatPane: (section: import('ooxml-ui/pptx').FormatSectionId) =>
							deps.formatPane?.requestFormatPane(section, { focus: true }),
					}
				: {}),
			getRibbonDisplay: () => deps.getRibbonDisplay(),
			clearSelection: () => deps.clearSelection(),
			toggleViewOption: (option) => deps.getEditActions().toggleViewOption(option),
			addGuide: (axis) => deps.getEditActions().addGuide(axis),
			activateEyedropper: () => deps.getEditActions().activateEyedropper(),
			toggleSpellCheck: () => deps.getEditActions().toggleSpellCheck(),
		},
		primary: {
			undo: () => deps.undo(),
			redo: () => deps.redo(),
			save: () => deps.save(),
		},
		file: {
			openFile: () => deps.openFile(),
			openRecentFile: (key) => deps.openRecentFile(key),
			createPresentation: (templateId) => deps.createPresentation(templateId),
			getCloudFiles: () => deps.getCloudFiles?.() ?? NO_CLOUD_FILES,
			openSettings: () => deps.openSettings('general'),
			getCustomization: deps.getCustomization,
			getRegionSet: deps.getRegionSet,
			openShare: () => deps.openShare(),
			openDocumentProperties: () => deps.openDocumentProperties(),
			openFontEmbedding: () => deps.openFontEmbedding(),
			openDigitalSignatures: () => deps.openDigitalSignatures(),
			openPasswordProtection: () => deps.openPasswordProtection(),
			openVersionHistory: () => deps.openVersionHistory(),
			getRecentPresentationsCount: () => deps.getRecentPresentationsCount(),
			getStorage: () => deps.getStorage?.(),
			save: () => deps.save(),
			saveAsPptx: () => void deps.downloadAs('pptx'),
			saveAsPpsx: () => void deps.downloadAs('ppsx'),
			saveAsPptm: () => void deps.downloadAs('pptm'),
			saveAsPpt: () => void deps.downloadAs('ppt'),
			exportPng: () => void deps.exportSlidePng(),
			copySlideAsImage: () => void deps.copySlideAsImage(),
			exportPdf: () => void deps.exportPdf(),
			exportGif: () => void deps.exportGif(),
			exportVideo: () => void deps.exportVideo(),
			exportJson: () => deps.exportJson(),
			print: () => void deps.print(),
		},
		slideShow: {
			startFromBeginning: () => deps.startPresentationFromBeginning(),
			startFromCurrent: () => deps.startPresentationFromCurrent(),
			openPresenterView: () => deps.openPresenterView(),
			openBroadcast: () => deps.openBroadcast(),
			openSetUp: () => deps.openSetUpSlideShow(),
			toggleHideSlide: () => deps.toggleHideCurrentSlide(),
			startRehearsal: () => deps.startRehearsal(),
			openCustomShows: () => deps.openCustomShows(),
			toggleSubtitles: () => deps.toggleSubtitles(),
			openSubtitleSettings: () => deps.openSetUpSlideShow(),
			subtitleOptionsStore: deps.subtitleOptionsStore,
			// The Options cluster writes the deck's show settings through the same
			// deck action the Set Up Show dialog and the inspector's PRESENTATION
			// card use, so all three surfaces agree.
			showOptions: () => deps.presentationProperties(),
			updateShowOptions: (patch) => deps.getEditActions().updatePresentationSettings(patch),
		},
		// Every editing action delegates to the (lazily-resolved) editor edit
		// actions, so a click after mount always hits the live editor instance.
		edit: createLazyActions(() => deps.getEditActions()),
		insert: {
			insert: (kind, shapeType, tableSize) =>
				deps.getEditActions().insert(kind, shapeType, tableSize),
			getGraphicTarget: deps.getGraphicTarget,
			insertImage: () => deps.getEditActions().insertImage(),
			insertMedia: () => deps.getEditActions().insertMedia(),
			insertChart: (chartType, options) => deps.getEditActions().insertChart(chartType, options),
			insertSmartArt: (layout, defaultItems) =>
				deps.getEditActions().insertSmartArt(layout, defaultItems),
			insertEquation: (omml) => deps.getEditActions().insertEquation(omml),
			insertActionButton: (shapeType) => deps.getEditActions().insertActionButton(shapeType),
			insertField: (fieldType, value) => deps.getEditActions().insertField(fieldType, value),
			addSlide: () => deps.getEditActions().addSlide(),
			insertSlideFromLayout: (layoutPath, layoutName) =>
				deps.getEditActions().insertSlideFromLayout(layoutPath, layoutName),
			armFreeformTool: (tool) => deps.armFreeformTool?.(tool),
			visibleDrawingTools: () =>
				FREEFORM_TOOL_IDS.filter((tool) =>
					isDrawingToolVisible(deps.getCustomization?.() ?? EMPTY_RESOLVED_CUSTOMIZATION, tool),
				),
		},
		findReplace: createLazyActions(() => deps.getFindReplaceActions()),
		design: {
			applyPresentationTheme: (presetId) => deps.applyPresentationTheme(presetId),
			applyThemeEdit: (payload) => deps.getEditActions().applyThemeEdit(payload),
		},
		transitions: {
			readDraft: () => deps.readTransitionDraft(),
			applyDraft: (draft, applyToAll) =>
				deps.getEditActions().applyTransitionDraft(draft, applyToAll),
			readTransition: () => deps.readTransition(),
			applyChange: (changes) => deps.getEditActions().applyTransitionChange(changes),
		},
		draw: {
			setTool: (tool) => deps.setDrawTool(tool),
			setColor: (color, committed) => deps.setDrawColor(color, committed),
			setWidth: (width) => deps.setDrawWidth(width),
		},
	};
	const inspectorHandlers: ChromeOptions['inspectorHandlers'] = {
		...(deps.formatPane ? { formatPane: deps.formatPane } : {}),
		selectElement: (id) => deps.selectElement(id),
		openDocumentProperties: () => deps.openDocumentProperties(),
		getChartFollowDataPoint: () => deps.getChartFollowDataPoint(),
		updatePresentationSettings: (patch) => deps.getEditActions().updatePresentationSettings(patch),
		applyThemeByPath: (themePath, allMasters) =>
			deps.getEditActions().applyThemeByPath(themePath, allMasters),
		applyThemeEdit: (payload) => deps.getEditActions().applyThemeEdit(payload),
		updateTagCollections: (next) => deps.getEditActions().updateTagCollections(next),
		updateActiveSlide: (patch) => deps.getEditActions().updateActiveSlide(patch),
		getTableStyleMap: () => deps.getTableStyleMap(),
		getThemeColorMap: () => deps.getThemeColorMap(),
		updateTableStyleMap: (nextMap) => deps.getEditActions().updateTableStyleMap(nextMap),
		deleteTableStyle: (styleId) => deps.getEditActions().deleteTableStyle(styleId),
		setTemplateBackground: (path, backgroundColor) =>
			deps.getEditActions().setTemplateBackground(path, backgroundColor),
		getTemplateBackgroundColor: (path) => deps.getEditActions().getTemplateBackgroundColor(path),
		updateCanvasSize: (size) => deps.getEditActions().updateCanvasSize(size),
		updateSlideSize: (size) => deps.getEditActions().updateSlideSize(size),
		applySlideSizeRescale: (size, mode) => deps.getEditActions().applySlideSizeRescale(size, mode),
		commentsPanel: () => deps.getEditActions().comments.panel,
		addComment: (text, mentions) =>
			void deps.getEditActions().comments.addComment(text, undefined, mentions),
		addCommentReply: (parentId, text, mentions) =>
			void deps.getEditActions().comments.addCommentReply(parentId, text, mentions),
		editComment: (id, text) => deps.getEditActions().comments.editComment(id, text),
		deleteComment: (id) => deps.getEditActions().comments.deleteComment(id),
		toggleCommentResolved: (id) => deps.getEditActions().comments.toggleCommentResolved(id),
		setAnimationEffect: (group, preset) => deps.getEditActions().setAnimationEffect(group, preset),
		applyMotionPath: (presetId) => deps.getEditActions().applyMotionPath(presetId),
		setAnimationTiming: (elementId, patch) =>
			deps.getEditActions().setAnimationTiming(elementId, patch),
		setAnimationSound: (elementId, pick) =>
			deps.getEditActions().setAnimationSound(elementId, pick),
		setAnimationStockSound: (elementId, catalogueId) =>
			deps.getEditActions().setAnimationStockSound(elementId, catalogueId),
		reorderAnimation: (elementId, direction) =>
			deps.getEditActions().reorderAnimation(elementId, direction),
		moveAnimation: (elementId, index) => deps.getEditActions().moveAnimation(elementId, index),
		setGeometry: (patch) => deps.getEditActions().setGeometry(patch),
		toggleElementLock: () => deps.getEditActions().toggleElementLock(),
		setShapeFill: (color, ref, committed) =>
			deps.getEditActions().setShapeFill(color, ref, committed),
		setShapeStroke: (color, ref, committed) =>
			deps.getEditActions().setShapeStroke(color, ref, committed),
		setShapeStrokeWidth: (width) => deps.getEditActions().setShapeStrokeWidth(width),
		setShapeStyle: (patch) => deps.getEditActions().setShapeStyle(patch),
		liveColor: (target, type, hex) => deps.getEditActions().liveColor(target, type, hex),
		previewShapeStyle: (patch, target) => deps.getEditActions().previewShapeStyle(patch, target),
		shapeStyleOf: (id) => deps.getEditActions().shapeStyleOf(id),
		setShapeType: (shapeType) => deps.getEditActions().setShapeType(shapeType),
		pushRecentColor: (hex) => deps.getEditActions().pushRecentColor(hex),

		setTextVerticalAlign: (vAlign) => deps.getEditActions().setTextVerticalAlign(vAlign),
		setTextWrap: (wrap) => deps.getEditActions().setTextWrap(wrap),
		setAutoFitMode: (mode) => deps.getEditActions().setAutoFitMode(mode),
		setTextStyle: (patch, selection) => deps.getEditActions().setTextStyle(patch, selection),

		setStrokeOpacity: (opacity) => deps.getEditActions().setStrokeOpacity(opacity),

		patchSelectedElement: (patch) => deps.getEditActions().patchSelectedElement(patch),
		setImageEffects: (patch) => deps.getEditActions().setImageEffects(patch),
		replaceImage: () => void deps.getEditActions().replaceSelectedImage(),
		resetImage: () => deps.getEditActions().resetSelectedImage(),
		resetCrop: () => deps.getEditActions().resetSelectedCrop(),
		setElementAction: (trigger, action) => deps.getEditActions().setElementAction(trigger, action),
		setOleContent: (patch) => deps.getEditActions().setOleContent(patch),
		getDialogRegions: () => deps.getRegionSet?.(),
		setChartData: (data) => deps.getEditActions().setChartData(data),
		setMediaProperties: (patch) => deps.getEditActions().setMediaProperties(patch),

		setTableOptions: (patch, cellStyle) => deps.getEditActions().setTableOptions(patch, cellStyle),
		setTableData: (data, rawXml) => deps.getEditActions().setTableData(data, rawXml),
		setTableCellStyle: (row, column, patch) =>
			deps.getEditActions().setTableCellStyle(row, column, patch),
		setTableCellStyles: (cells, patch) => deps.getEditActions().setTableCellStyles(cells, patch),
		mutateTableStructure: (cell, action) =>
			deps.getEditActions().mutateTableStructure(cell, action),
		setTableColumnWidth: (column, percent) =>
			deps.getEditActions().setTableColumnWidth(column, percent),
		setTableRowHeight: (row, height) => deps.getEditActions().setTableRowHeight(row, height),
		mergeTableCells: (cells) => deps.getEditActions().mergeTableCells(cells),
		splitTableCell: (cell) => deps.getEditActions().splitTableCell(cell),

		replaceSmartArtData: (data) => deps.getEditActions().replaceSmartArtData(data),
		setSmartArtLayout: (layout) => deps.getEditActions().setSmartArtLayout(layout),
		setSmartArtColorScheme: (scheme) => deps.getEditActions().setSmartArtColorScheme(scheme),
	};
	return {
		ribbonHandlers,
		inspectorHandlers,
		onSelectSlide: (index) => deps.goToSlide(index),
		onToggleNotes: () => deps.toggleNotes(),
		onCommitNotes: (notes, notesSegments) => deps.commitNotes(notes, notesSegments),
	};
}
