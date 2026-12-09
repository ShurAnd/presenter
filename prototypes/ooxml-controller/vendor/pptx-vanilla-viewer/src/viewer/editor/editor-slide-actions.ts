import {
	buildSlideTemplateSlide,
	createBlankSlide,
	makeSlideId,
	placeInsertedLayout,
	resetSlideLayoutPath,
	templateSchemeFromTheme,
} from 'ooxml-ui/pptx';
import type { InsertedLayoutCompletion, SlideTemplateId } from 'ooxml-ui/pptx';
/* oxlint-disable eslint/one-var -- pervasive pre-existing pattern in this file
   (many independent short-lived `const`s per action, each computed from the
   previous statement's result); merging them isn't a style choice here. */
import { cloneElement, duplicateSlide } from 'pptx-viewer-core';
import type { PptxHandler, PptxSlide } from 'pptx-viewer-core';

import type { Store, ViewerState } from '../state';
import type { EditorOps } from './editor-operations';

/**
 * New/duplicate/delete-slide actions for the ribbon's Home > Slides group,
 * backed by the shared `slide-operations.ts` factory. Every mutation is
 * history-integrated (matches the element-level actions in `editor-edit-ops`)
 * and renumbers `slideNumber` across the whole deck so it always matches the
 * array index (mirrors the Vue `useSlideOperations` contract).
 *
 * The layout-driven actions (`insertSlideFromLayout`, `applyLayout`,
 * `resetSlide`) mirror React's `SlidesGroup` (New Slide dropdown, Layout, and
 * Reset buttons): they ask the live handler to walk the chosen layout XML and
 * populate placeholders/background, exactly like React's
 * `handleInsertSlideFromLayout`.
 */
export interface SlideActions {
	addSlide(): void;
	duplicateSlide(): void;
	deleteSlide(): void;
	/** Insert a new slide below the current one, keyed to the given layout. */
	insertSlideFromLayout(layoutPath: string, layoutName?: string): void;
	/** Insert a pre-designed starter slide from the shared template catalog. */
	insertSlideFromTemplate(templateId: SlideTemplateId): void;
	/** Resolved deck theme scheme map for template builds and gallery previews. */
	getTemplateScheme(): Record<string, string>;
	/**
	 * Re-key the current slide onto another layout (React's Layout button). Settles once the
	 * layout landed: true when it was applied, false when it could not be (not editable, no deck,
	 * or a layout the deck cannot resolve).
	 */
	applyLayout(layoutPath: string): Promise<boolean>;
	/** Reset the current slide to its own layout's defaults (React's Reset). */
	resetSlide(): void;
}

export interface SlideActionsDeps {
	store: Store<ViewerState>;
	ops: EditorOps;
	/** Live handler getter (layout XML resolution); null before a load. */
	getHandler(): PptxHandler | null;
}

/** Renumber `slideNumber` so it always matches the 0-based array index + 1. */
function renumber(slides: PptxSlide[]): PptxSlide[] {
	return slides.map((slide, index) => ({ ...slide, slideNumber: index + 1 }));
}

export function createSlideActions(deps: SlideActionsDeps): SlideActions {
	const { store, ops } = deps;

	/**
	 * Walk the layout XML for `index` and merge the handler's result back into
	 * the slide, but only while it still carries the id we started from (guards
	 * against a concurrent edit having moved/replaced it). A layout change is its
	 * own undo step; a new slide's layout (`placed`, the draft as the store holds
	 * it) completes the insertion, which recorded the step already, and leaves an
	 * edit made to the draft meanwhile in place, taking only the artwork.
	 */
	function resolveLayout(
		index: number,
		layoutPath: string,
		expectedId: string,
		placed?: PptxSlide,
	): Promise<boolean> {
		const handler = deps.getHandler();
		if (!handler) {
			return Promise.resolve(false);
		}
		return handler
			.applyLayoutToSlide(index, layoutPath, [...store.get().slides])
			.then(
				async (updated) => {
					const templateElements = await handler.getTemplateElementsForSlide(updated.id);
					const current = store.get();
					let completion: InsertedLayoutCompletion = 'none';
					let slides = [...current.slides];
					if (placed) {
						// Find the new slide by id. A collaborator's change meanwhile
						// rebuilds every slide object and can shift its index; the layout still lands on it.
						({ slides, completion } = placeInsertedLayout(slides, placed, updated));
					} else if (current.slides[index]?.id === expectedId) {
						completion = 'replace';
					}
					if (completion === 'none') {
						return undefined;
					}
					if (!placed) {
						ops.pushHistory();
						slides[index] = updated;
					}
					store.set({
						slides,
						templateElementsBySlideId: {
							...current.templateElementsBySlideId,
							[updated.id]: templateElements,
						},
					});
					ops.commitChange();
					return undefined;
				},
				() => {
					// Layout couldn't be resolved; the slide keeps its layoutPath so the
					// renderer can still resolve placeholders.
					return false;
				},
			)
			.then((outcome) => outcome !== false)
			.catch(() => false);
	}

	return {
		addSlide() {
			const state = store.get();
			if (!state.editable) {
				return;
			}
			ops.pushHistory();
			const insertAt = state.currentSlide + 1;
			const slide = createBlankSlide(insertAt + 1);
			const slides = renumber([
				...state.slides.slice(0, insertAt),
				slide,
				...state.slides.slice(insertAt),
			]);
			store.set({
				slides,
				currentSlide: insertAt,
				selectedElementId: null,
				selectedElementIds: [],
			});
			ops.commitChange();
		},

		duplicateSlide() {
			const state = store.get();
			const source = state.slides[state.currentSlide];
			if (!state.editable || !source) {
				return;
			}
			ops.pushHistory();
			const insertAt = state.currentSlide + 1;
			const copy = { ...duplicateSlide(source, state.slides.length + 1), id: makeSlideId() };
			const sourceTemplate = state.templateElementsBySlideId[source.id] ?? [];
			const slides = renumber([
				...state.slides.slice(0, insertAt),
				copy,
				...state.slides.slice(insertAt),
			]);
			store.set({
				slides,
				templateElementsBySlideId: {
					...state.templateElementsBySlideId,
					[copy.id]: sourceTemplate.map(cloneElement),
				},
				currentSlide: insertAt,
				selectedElementId: null,
				selectedElementIds: [],
			});
			ops.commitChange();
		},

		deleteSlide() {
			const state = store.get();
			if (!state.editable || state.slides.length <= 1) {
				return;
			}
			ops.pushHistory();
			const slides = renumber(state.slides.filter((_, i) => i !== state.currentSlide));
			const currentSlide = Math.min(state.currentSlide, slides.length - 1);
			const templateElementsBySlideId = { ...state.templateElementsBySlideId };
			delete templateElementsBySlideId[state.slides[state.currentSlide].id];
			store.set({
				slides,
				templateElementsBySlideId,
				currentSlide,
				selectedElementId: null,
				selectedElementIds: [],
			});
			ops.commitChange();
		},

		insertSlideFromLayout(layoutPath, layoutName) {
			const state = store.get();
			if (!state.editable || !layoutPath) {
				return;
			}
			ops.pushHistory();
			const insertAt = state.currentSlide + 1;
			const draft: PptxSlide = {
				...createBlankSlide(insertAt + 1),
				layoutPath,
				...(layoutName ? { layoutName } : {}),
			};
			const slides = renumber([
				...state.slides.slice(0, insertAt),
				draft,
				...state.slides.slice(insertAt),
			]);
			store.set({
				slides,
				currentSlide: insertAt,
				selectedElementId: null,
				selectedElementIds: [],
			});
			ops.commitChange();
			void resolveLayout(insertAt, layoutPath, draft.id, store.get().slides[insertAt]);
		},

		insertSlideFromTemplate(templateId) {
			const state = store.get();
			if (!state.editable) {
				return;
			}
			ops.pushHistory();
			const insertAt = state.currentSlide + 1;
			const slide = buildSlideTemplateSlide(templateId, makeSlideId(), insertAt + 1, {
				slideWidth: state.canvasSize.width,
				slideHeight: state.canvasSize.height,
				scheme: templateSchemeFromTheme(state.colorScheme),
			});
			const slides = renumber([
				...state.slides.slice(0, insertAt),
				slide,
				...state.slides.slice(insertAt),
			]);
			store.set({
				slides,
				currentSlide: insertAt,
				selectedElementId: null,
				selectedElementIds: [],
			});
			ops.commitChange();
		},

		getTemplateScheme() {
			return templateSchemeFromTheme(store.get().colorScheme);
		},

		applyLayout(layoutPath) {
			const state = store.get();
			const target = state.slides[state.currentSlide];
			if (!state.editable || !target || !layoutPath) {
				return Promise.resolve(false);
			}
			return resolveLayout(state.currentSlide, layoutPath, target.id);
		},

		resetSlide() {
			const state = store.get();
			const target = state.slides[state.currentSlide];
			// The layout-path decision itself comes from the shared
			// `resetSlideLayoutPath` function (React/Vue/Angular parity); this
			// keeps the extra `editable` gate the ribbon button's own disabled
			// state already relies on.
			const path = resetSlideLayoutPath(target);
			if (!state.editable || !target || !path) {
				return;
			}
			void resolveLayout(state.currentSlide, path, target.id);
		},
	};
}
