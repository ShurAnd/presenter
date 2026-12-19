import type {
	EditorHistoryController,
	ElementBoxPatch,
	HistoryTheme,
	TableCellEditEnd,
	TableCellEditOutcome,
} from 'ooxml-ui/pptx';
import {
	applyFormatToElement,
	buildDeckSaveOptions,
	buildSaveSlides,
	cloneSlide,
	cloneSlides,
	cloneTemplateElementsBySlideId,
	copyFormatFromElement,
	overlayInlineTextSnapshot,
	overlayMasterViewInlineSnapshot,
	createEditorHistoryController,
	resolveSlideSizeSelection,
	saveDeckWithPassword,
	updateSlideNotes,
} from 'ooxml-ui/pptx';
import type {
	PptxAppProperties,
	PptxCoreProperties,
	PptxCustomProperty,
	PptxCustomShow,
	PptxElement,
	PptxHandoutMaster,
	PptxHeaderFooter,
	PptxHandler,
	PptxNotesMaster,
	PptxPresentationProperties,
	PptxSaveFormat,
	PptxSection,
	PptxSlide,
	PptxSlideMaster,
	TablePptxElement,
	TextSegment,
	TextStyle,
} from 'pptx-viewer-core';
import { duplicateElement } from 'pptx-viewer-core';

import { clampSlideIndex } from '../state';
import type { Store, ViewerState } from '../state';
import {
	findActiveElement,
	getActiveElements,
	mapActiveElement,
	replaceActiveElements,
} from './editor-active-elements';
import { setHandoutSlidesPerPage } from './editor-master-actions';
import { selectionState } from './editor-selection-state';
import { createStructuredEditorOperations } from './editor-structured-operations';
import { restoreStoreTheme, storeHistoryTheme } from './editor-theme-history';
import {
	remapInlineText,
	resolveInlineTextAutoFitHeight,
	resolveInlineTextNormAutofitShrink,
} from './inline-text-editor';

/**
 * History-tracked editing operations over the viewer store: the vanilla
 * counterpart of Vue's `useEditorOperations` + `useEditorHistory`, built on
 * the shared `EditorHistory` stack and the pure `editor-mutations` helpers.
 *
 * Operations snapshot, mutate immutably, mark dirty, and notify the host.
 */
export interface EditorOpsDeps {
	store: Store<ViewerState>;
	getHandler(): PptxHandler | null;
	/** Host `onChange` callback: fired after every committed mutation. */
	onChange?: () => void;
	/** Host `onNotesUpdate` callback: the new text after a speaker-notes edit lands. */
	onNotesUpdate?: (notes: string) => void;
	/** Fired whenever canUndo/canRedo may have changed (toolbar refresh). */
	onHistoryChange(): void;
	/** Options > Proofing > AutoCorrect, applied to committed inline-edit text. */
	transformCommittedText?: (text: string, previous?: string) => string;
	getPendingInlineTextEdit?: () => import('ooxml-ui/pptx').PendingInlineTextEdit | undefined;
	readInlineList?: () => import('ooxml-ui/pptx').InlineListReadResult | undefined;
	formatInlineList?: (snapshot: import('ooxml-ui/pptx').InlineTextEditSnapshot) => boolean;
	cancelInlineList?: () => void;
}

export interface EditorOps {
	readInlineList?: () => import('ooxml-ui/pptx').InlineListReadResult | undefined;
	formatInlineList?: (snapshot: import('ooxml-ui/pptx').InlineTextEditSnapshot) => boolean;
	cancelInlineList?: () => void;
	/** The selected element resolved against (optionally provided) state. */
	selectedElement(state?: ViewerState): PptxElement | undefined;
	select(id: string | null, ids?: string[]): void;
	/** Snapshot the current slides onto the undo stack (before a mutation). */
	pushHistory(label?: string): void;
	/** Mark dirty + notify host after a committed mutation. */
	commitChange(): void;
	/** Patch geometry WITHOUT history (live gesture preview frames). */
	patchGeometry(id: string, box: ElementBoxPatch): void;
	/** Batch multiple geometry patches into a single store update (multi-select drag/resize). */
	patchGeometries?(patches: ReadonlyArray<{ id: string; box: ElementBoxPatch }>): void;
	/**
	 * Merge `patch` into an element WITHOUT history or the dirty flag: a live
	 * frame its caller commits later as one undo step (a gesture frame, or a
	 * shade of a colour picker drag, which shared `createLiveColorInput` puts
	 * back before its one committed edit).
	 */
	previewElement(id: string, patch: Partial<PptxElement>): void;
	deleteSelected(): void;
	duplicateSelected(): string | null;
	nudgeSelected(dx: number, dy: number): void;
	commitInlineText(
		id: string,
		text: string,
		snapshot?: import('ooxml-ui/pptx').InlineTextEditSnapshot,
	): void;
	/** Commit speaker notes and optional rich segments onto the current slide. */
	commitNotes(notes: string, notesSegments?: TextSegment[]): void;
	/** Change the handout master layout with full undo/save integration. */
	setHandoutSlidesPerPage(count: number): void;
	applyFormatPainter(sourceId: string, targetId: string): boolean;
	commitTableCell(id: string, row: number, column: number, text: string): void;
	/** The rich cell editor closed: apply the shared outcome as one history entry. */
	endTableCellEdit(
		id: string,
		row: number,
		column: number,
		end: TableCellEditEnd,
	): TableCellEditOutcome | undefined;
	/** Replace a table element as one undoable step (a paste into selected cells). */
	replaceTableElement(next: TablePptxElement): void;
	updateEquation(id: string, omml: Record<string, unknown>): void;
	updateDocumentProperties(
		core: PptxCoreProperties,
		app: PptxAppProperties,
		custom: PptxCustomProperty[],
	): void;
	updatePresentationProperties(value: PptxPresentationProperties): void;
	/** Replace the whole section list as one undoable step (AI deck seam). */
	updateSections(value: PptxSection[]): void;
	updateHeaderFooter(value: PptxHeaderFooter): void;
	updateCustomShows(value: PptxCustomShow[]): void;
	/** The shared undo/redo controller (subscribe to follow `canUndo` / labels). */
	readonly history: EditorHistoryController<EditorSnapshot>;
	undo(): void;
	redo(): void;
	canUndo(): boolean;
	canRedo(): boolean;
	/** Label of the step Undo / Redo would apply, when one was recorded. */
	undoLabel(): string | undefined;
	redoLabel(): string | undefined;
	clearHistory(): void;
	/** File > Options > Advanced > "Maximum number of undos". */
	setHistoryDepth(depth: number): void;
	/** Serialise and mark the document clean (`getContent`). */
	save(format?: PptxSaveFormat): Promise<Uint8Array>;
	/** Serialise without touching the dirty flag: File > Save decides once the bytes are stored. */
	serialize(format?: PptxSaveFormat): Promise<Uint8Array>;
}

export interface EditorSnapshot {
	slides: PptxSlide[];
	sections: PptxSection[];
	coreProperties?: PptxCoreProperties;
	appProperties?: PptxAppProperties;
	customProperties: PptxCustomProperty[];
	templateElementsBySlideId: Record<string, PptxElement[]>;
	slideMasters: PptxSlideMaster[];
	notesMaster?: PptxNotesMaster;
	handoutMaster?: PptxHandoutMaster;
	handoutSlidesPerPage: number;
	presentationProperties: PptxPresentationProperties;
	headerFooter: PptxHeaderFooter;
	customShows: PptxCustomShow[];
	/** The theme's colour scheme, font scheme and name, so Undo takes a theme pick back too. */
	theme?: HistoryTheme;
}

/** Consecutive arrow-key nudges within this window share one history entry. */
const NUDGE_COALESCE_MS = 800;

export function createEditorOps(deps: EditorOpsDeps): EditorOps {
	const { store } = deps;
	// The shared history controller owns the stack and its one default depth.
	const history = createEditorHistoryController<EditorSnapshot>();
	let lastNudgeAt = 0;

	const selectedElement = (state: ViewerState = store.get()): PptxElement | undefined =>
		state.selectedElementId ? findActiveElement(state, state.selectedElementId) : undefined;

	const select = (id: string | null, ids = id ? [id] : []): void =>
		store.set(selectionState(id, ids));
	let lastSnapshotSource: ViewerState | undefined;
	let lastSnapshot: EditorSnapshot | undefined;
	const snapshot = (): EditorSnapshot => {
		const state = store.get();
		const prevSource = lastSnapshotSource;
		const prev = lastSnapshot;
		const slides =
			prevSource && prev
				? state.slides.map((slide, index) => {
						if (index !== state.currentSlide && prevSource.slides[index] === slide) {
							const reused = prev.slides[index];
							if (reused) return reused;
						}
						return cloneSlide(slide);
					})
				: cloneSlides(state.slides);
		const snap: EditorSnapshot = {
			slides,
			sections:
				prevSource && prev && prevSource.sections === state.sections
					? prev.sections
					: structuredClone(state.sections),
			coreProperties:
				prevSource && prev && prevSource.coreProperties === state.coreProperties
					? prev.coreProperties
					: structuredClone(state.coreProperties),
			appProperties:
				prevSource && prev && prevSource.appProperties === state.appProperties
					? prev.appProperties
					: structuredClone(state.appProperties),
			customProperties:
				prevSource && prev && prevSource.customProperties === state.customProperties
					? prev.customProperties
					: structuredClone(state.customProperties),
			templateElementsBySlideId:
				prevSource &&
				prev &&
				prevSource.templateElementsBySlideId === state.templateElementsBySlideId
					? prev.templateElementsBySlideId
					: cloneTemplateElementsBySlideId(state.templateElementsBySlideId),
			slideMasters:
				prevSource && prev && prevSource.slideMasters === state.slideMasters
					? prev.slideMasters
					: structuredClone(state.slideMasters),
			notesMaster:
				prevSource && prev && prevSource.notesMaster === state.notesMaster
					? prev.notesMaster
					: structuredClone(state.notesMaster),
			handoutMaster:
				prevSource && prev && prevSource.handoutMaster === state.handoutMaster
					? prev.handoutMaster
					: structuredClone(state.handoutMaster),
			handoutSlidesPerPage: state.handoutSlidesPerPage,
			presentationProperties:
				prevSource && prev && prevSource.presentationProperties === state.presentationProperties
					? prev.presentationProperties
					: structuredClone(state.presentationProperties),
			headerFooter:
				prevSource && prev && prevSource.headerFooter === state.headerFooter
					? prev.headerFooter
					: structuredClone(state.headerFooter),
			customShows:
				prevSource && prev && prevSource.customShows === state.customShows
					? prev.customShows
					: structuredClone(state.customShows),
			theme: storeHistoryTheme(state),
		};
		lastSnapshotSource = state;
		lastSnapshot = snap;
		return snap;
	};

	const pushHistory = (label = ''): void => {
		history.record(snapshot(), label);
		lastNudgeAt = 0;
		deps.onHistoryChange();
	};

	const commitChange = (): void => {
		store.set({ dirty: true });
		deps.onHistoryChange();
		deps.onChange?.();
	};

	const previewElement = (id: string, patch: Partial<PptxElement>): void => {
		const state = store.get();
		// A group member's box is slide space; `mapActiveElement` writes it back
		// into the group's space.
		const elements = mapActiveElement(
			state,
			id,
			(element) => ({ ...element, ...patch }) as PptxElement,
		);
		store.set(replaceActiveElements(state, elements));
	};
	const patchGeometry = (id: string, box: ElementBoxPatch): void =>
		previewElement(id, box as Partial<PptxElement>);
	const patchGeometries = (patches: ReadonlyArray<{ id: string; box: ElementBoxPatch }>): void => {
		if (patches.length === 0) return;
		if (patches.length === 1) {
			const only = patches[0]!;
			patchGeometry(only.id, only.box);
			return;
		}
		const state = store.get();
		let elements = getActiveElements(state);
		for (const { id, box } of patches) {
			elements = mapActiveElement(
				{ ...state, ...replaceActiveElements(state, elements) },
				id,
				(element) => ({ ...element, ...(box as Partial<PptxElement>) }) as PptxElement,
			);
		}
		store.set(replaceActiveElements(state, elements));
	};

	const restore = (next: EditorSnapshot | undefined): void => {
		if (!next) {
			return;
		}
		store.set({
			slides: cloneSlides(next.slides),
			sections: structuredClone(next.sections),
			coreProperties: structuredClone(next.coreProperties),
			appProperties: structuredClone(next.appProperties),
			customProperties: structuredClone(next.customProperties),
			templateElementsBySlideId: cloneTemplateElementsBySlideId(next.templateElementsBySlideId),
			slideMasters: structuredClone(next.slideMasters),
			notesMaster: structuredClone(next.notesMaster),
			handoutMaster: structuredClone(next.handoutMaster),
			handoutSlidesPerPage: next.handoutSlidesPerPage,
			presentationProperties: structuredClone(next.presentationProperties),
			headerFooter: structuredClone(next.headerFooter),
			customShows: structuredClone(next.customShows),
			// Undo or redo can shorten the deck under the slide on screen: undoing
			// New Slide on the last slide removes the slide being shown, and the
			// stage then pointed past the end of the deck and drew nothing.
			currentSlide: clampSlideIndex(store.get().currentSlide, next.slides.length),
			interactionActive: false,
		});
		commitChange();
	};
	/** Undo or redo one step; a step that crosses a theme change puts that theme back too. */
	const step = (move: (current: EditorSnapshot) => EditorSnapshot | undefined): void => {
		const current = snapshot();
		const next = move(current);
		if (next) {
			restoreStoreTheme(store, deps.getHandler(), current.theme, next.theme);
		}
		restore(next);
	};
	const structured = createStructuredEditorOperations({
		store,
		pushHistory,
		commitChange,
		transformCommittedText: deps.transformCommittedText,
	});

	const ops: EditorOps = {
		readInlineList: deps.readInlineList,
		formatInlineList: deps.formatInlineList,
		cancelInlineList: deps.cancelInlineList,
		selectedElement,
		select,
		pushHistory,
		commitChange,
		patchGeometry,
		patchGeometries,
		previewElement,

		deleteSelected() {
			const state = store.get();
			const id = state.selectedElementId;
			if (!state.editable || !id || !selectedElement(state)) {
				return;
			}
			pushHistory();
			store.set({
				...replaceActiveElements(
					state,
					getActiveElements(state).filter(
						(element) => !state.selectedElementIds.includes(element.id),
					),
				),
				selectedElementId: null,
				selectedElementIds: [],
			});
			commitChange();
		},

		duplicateSelected() {
			const state = store.get();
			const id = state.selectedElementId;
			if (!state.editable || !id) {
				return null;
			}
			const source = selectedElement(state);
			if (!source) {
				return null;
			}
			const copy = duplicateElement(source);
			copy.x += 20;
			copy.y += 20;
			pushHistory();
			store.set({
				...replaceActiveElements(state, [...getActiveElements(state), copy]),
				selectedElementId: copy.id,
				selectedElementIds: [copy.id],
			});
			commitChange();
			return copy.id;
		},

		nudgeSelected(dx, dy) {
			const state = store.get();
			const el = selectedElement(state);
			const id = state.selectedElementId;
			if (!el || !id) {
				return;
			}
			const now = Date.now();
			if (now - lastNudgeAt > NUDGE_COALESCE_MS) {
				pushHistory();
			}
			lastNudgeAt = now;
			store.set(
				replaceActiveElements(
					state,
					mapActiveElement(
						state,
						id,
						(element) => ({ ...element, x: el.x + dx, y: el.y + dy }) as PptxElement,
					),
				),
			);
			commitChange();
		},

		commitInlineText(id, rawText, richSnapshot) {
			const state = store.get();
			const target = findActiveElement(state, id);
			if (!target) {
				return;
			}
			const text = deps.transformCommittedText
				? deps.transformCommittedText(rawText, (target as { text?: string }).text)
				: rawText;
			pushHistory();
			// `a:spAutoFit`: grow/shrink the shape to the text's natural content
			// height, the way PowerPoint does. See `resolveInlineTextAutoFitHeight`
			// for why the editor DOM node is still resolvable here.
			const editorEl =
				typeof document !== 'undefined'
					? document.querySelector<HTMLElement>('[data-inline-editor]')
					: null;
			const newHeight = resolveInlineTextAutoFitHeight(target, editorEl);
			// `a:normAutofit` ("Shrink text on overflow"): recompute the font
			// scale/line-spacing reduction so the (possibly now longer or
			// shorter) text still fits the shape. Mutually exclusive with the
			// `spAutoFit` resize above (both read `autoFitMode`, only one mode is
			// ever set).
			const shrink = resolveInlineTextNormAutofitShrink(target, editorEl);
			store.set(
				replaceActiveElements(
					state,
					mapActiveElement(
						state,
						id,
						(element) =>
							({
								...element,
								...remapInlineText(target, text, richSnapshot),
								...(newHeight !== undefined ? { height: newHeight } : {}),
								...(shrink !== 'unchanged'
									? {
											textStyle: {
												...(target as { textStyle?: TextStyle }).textStyle,
												autoFitFontScale: shrink.fontScale,
												autoFitLineSpacingReduction: shrink.lnSpcReduction,
											},
										}
									: {}),
							}) as PptxElement,
					),
				),
			);
			commitChange();
		},

		commitNotes(notes, notesSegments) {
			const state = store.get();
			const slide = state.slides[state.currentSlide];
			if (!state.editable || !slide || (slide.notes === notes && notesSegments === undefined)) {
				return;
			}
			pushHistory();
			store.set({
				slides: updateSlideNotes(state.slides, state.currentSlide, notes, notesSegments),
			});
			commitChange();
			deps.onNotesUpdate?.(notes);
		},

		setHandoutSlidesPerPage(count) {
			setHandoutSlidesPerPage({ store, pushHistory, commitChange }, count);
		},

		applyFormatPainter(sourceId, targetId) {
			const state = store.get();
			const source = findActiveElement(state, sourceId);
			const target = findActiveElement(state, targetId);
			if (!state.editable || !source || !target || sourceId === targetId) {
				return false;
			}
			pushHistory();
			store.set(
				replaceActiveElements(
					state,
					mapActiveElement(state, targetId, (element) =>
						applyFormatToElement(element, copyFormatFromElement(source)),
					),
				),
			);
			commitChange();
			return true;
		},

		...structured,

		updateDocumentProperties(core, app, custom) {
			if (!store.get().editable) {
				return;
			}
			pushHistory();
			store.set({
				coreProperties: structuredClone(core),
				appProperties: structuredClone(app),
				customProperties: structuredClone(custom),
			});
			commitChange();
		},

		updatePresentationProperties(value) {
			if (!store.get().editable) {
				return;
			}
			pushHistory();
			store.set({ presentationProperties: structuredClone(value) });
			commitChange();
		},

		updateSections(value) {
			if (!store.get().editable) {
				return;
			}
			pushHistory();
			store.set({ sections: structuredClone(value) });
			commitChange();
		},

		updateHeaderFooter(value) {
			if (!store.get().editable) {
				return;
			}
			pushHistory();
			store.set({ headerFooter: structuredClone(value) });
			commitChange();
		},

		updateCustomShows(value) {
			if (!store.get().editable) {
				return;
			}
			pushHistory();
			store.set({ customShows: structuredClone(value) });
			commitChange();
		},

		undo() {
			step((current) => history.undo(current)?.snapshot);
		},
		redo() {
			step((current) => history.redo(current)?.snapshot);
		},
		history,
		canUndo: () => history.getSnapshot().canUndo,
		canRedo: () => history.getSnapshot().canRedo,
		undoLabel: () => history.getSnapshot().undoLabel,
		redoLabel: () => history.getSnapshot().redoLabel,
		clearHistory() {
			history.clear();
			lastNudgeAt = 0;
			deps.onHistoryChange();
		},
		setHistoryDepth(depth) {
			history.setMaxDepth(depth);
		},

		async save(format?: PptxSaveFormat) {
			const bytes = await ops.serialize(format);
			store.set({ dirty: false });
			return bytes;
		},

		async serialize(format?: PptxSaveFormat) {
			const handler = deps.getHandler();
			if (!handler) {
				throw new Error('No presentation is loaded.');
			}
			const state = store.get();
			const pending = deps.getPendingInlineTextEdit?.();
			const pendingText = pending
				? (deps.transformCommittedText?.(
						pending.snapshot.text,
						(findActiveElement(state, pending.snapshot.elementId) as { text?: string } | undefined)
							?.text,
					) ?? pending.snapshot.text)
				: undefined;
			const masterWrite =
				pending && 'masterView' in pending.target
					? overlayMasterViewInlineSnapshot(
							state,
							pending.target.masterView,
							pending.snapshot,
							pendingText,
						)
					: null;
			const slides = buildSaveSlides(state.slides, state.templateElementsBySlideId).map((slide) =>
				pending && 'slideId' in pending.target && slide.id === pending.target.slideId
					? {
							...slide,
							elements: [
								...overlayInlineTextSnapshot(slide.elements, pending.snapshot, pendingText),
							],
						}
					: slide,
			);
			// File > Info > Protect Presentation: the shared decision routes a
			// protected deck through `saveEncrypted`, so the downloaded file is an
			// encrypted OLE2 container rather than a plain ZIP.
			const bytes = await saveDeckWithPassword(
				handler,
				slides,
				buildDeckSaveOptions({
					sections: state.sections,
					coreProperties: state.coreProperties,
					appProperties: state.appProperties,
					customProperties: state.customProperties,
					headerFooter: state.headerFooter,
					presentationProperties: state.presentationProperties,
					// Deck view preferences (grid/snap/guide toggles, `p:viewPr`): without
					// this the serialiser fell back to whatever `ppt/viewProps.xml` said
					// at load time, so a toggle flipped in the ribbon never reached a
					// saved file (see `viewPropertiesPatchFromPreferences` write-back in
					// `editor-edit-ops.ts`'s `toggleViewOption`).
					viewProperties: state.viewProperties,
					customShows: state.customShows,
					tagCollections: state.tagCollections,
					slideMasters: masterWrite?.slideMasters ?? state.slideMasters,
					notesMaster: masterWrite?.notesMaster ?? state.notesMaster,
					handoutMaster: masterWrite?.handoutMaster ?? state.handoutMaster,
					tableStyleMap: state.tableStyleMap,
					tableStylesDefaultId: state.tableStylesDefaultId,
					tableStylesToDelete: state.tableStylesToDelete,
					...(format && { outputFormat: format }),
					// Design > Slide Size. Omitting the option makes core re-emit the
					// load-time `p:sldSz` verbatim, so a preset or orientation pick made
					// in the inspector never reached the written file. The EMU state
					// wins wherever it still agrees with the pixel canvas (a pixel
					// round-trip would cost Ledger its preset identity); once the raw
					// W/H inputs disagree, the pixels win.
					slideSize: resolveSlideSizeSelection({
						current: state.slideSize,
						canvas: state.canvasSize,
					}).size,
					// File > Fonts > "Embed fonts in the file": off strips the deck's
					// embedded font data from the written package. The toggle reached
					// no save call at all before this, so it changed nothing.
					embedFonts: state.embedFonts,
				}),
				{
					password: state.presentationPassword,
					passwordProtected: state.presentationPassword !== null,
				},
			);
			return bytes;
		},
	};
	return ops;
}
