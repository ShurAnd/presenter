import type {
	ChartPartRef,
	ElementRenderErrorHandler,
	ElementRenderFailures,
	MasterViewCrudAction,
	MasterViewCrudActionId,
	ViewportFitOptions,
	ZoomNavigationTarget,
} from 'ooxml-ui/pptx';
import {
	computeGridSpacingPx,
	createElementRenderFailures,
	DEFAULT_MASTER_PAGE_SIZE,
	findTextHighlightsByElement,
	masterViewCrudActions,
	masterViewPseudoSlide,
	stageKeepsElementIds,
	visibleTemplateElements,
} from 'ooxml-ui/pptx';
/* oxlint-disable eslint/one-var -- pervasive pre-existing pattern in this file
   (many independent short-lived `const`s per render pass); merging them
   isn't a style choice here. */
import type { PptxChartData, PptxElement, PptxSlide } from 'pptx-viewer-core';
import { buildThemeColorMap } from 'pptx-viewer-core';

import type { PresentationPlayback } from './animation';
import { createPresentationPlayback } from './animation';
import { fullTarget, toPptxData } from './editor/editor-master-view-crud-actions';
import type { Translator } from './i18n';
import type { ElementRenderContext, ElementRendererRegistry } from './render';
import {
	collectThreeViews,
	disposePptxRenderStage,
	renderSlideStage,
	reRenderPresentationElements,
	withReusableThreeViews,
} from './render';
import { buildRenderFieldContext } from './render-field-context';
import { appendCommentMarkers } from './render/comment-markers';
import type { Store, ViewerState } from './state';
import type { ViewerChrome } from './ui';
import { renderHandoutMasterCanvas, renderNotesMasterCanvas } from './ui/master-canvases';
import { fitViewerViewport } from './viewport-fit';
import type { ViewportMeasureCache } from './viewport-fit';

/** The sidebar's action list for the current master-view target, or `[]` when there is none. */
function currentMasterViewCrudActions(state: ViewerState): MasterViewCrudAction[] {
	const target = fullTarget(state);
	return target ? masterViewCrudActions(toPptxData(state), target) : [];
}

export interface RenderControllerDeps {
	doc: Document;
	store: Store<ViewerState>;
	registry: ElementRendererRegistry;
	/**
	 * Getters, not plain booleans, so chrome/translator swaps (setLocale) and
	 * the six 3D flags below are picked up live.
	 */
	getChrome(): ViewerChrome;
	getTranslator(): Translator;
	getFitOptions?(): ViewportFitOptions;
	/**
	 * Opt-in WebGL SmartArt renderer flag; see `PptxViewerOptions.smartArt3D`.
	 * Already ANDed with Options > Advanced > "Disable 3D rendering" by the
	 * caller (see `resolve3DRenderingFlags`), so this getter alone decides
	 * whether the WebGL scene renders.
	 */
	getSmartArt3D(): boolean;
	/**
	 * Opt-in interactive WebGL surface-chart renderer flag; see
	 * `PptxViewerOptions.surfaceChart3D`. Same "already ANDed" note as
	 * `getSmartArt3D`.
	 */
	getSurfaceChart3D(): boolean;
	/**
	 * Opt-in interactive WebGL bar3D-chart renderer flag; see
	 * `PptxViewerOptions.barChart3D`. Same "already ANDed" note as
	 * `getSmartArt3D`.
	 */
	getBarChart3D(): boolean;
	/**
	 * Opt-in interactive WebGL line3D-chart renderer flag; see
	 * `PptxViewerOptions.lineChart3D`. Same "already ANDed" note as
	 * `getSmartArt3D`.
	 */
	getLineChart3D(): boolean;
	/**
	 * Opt-in interactive WebGL area3D-chart renderer flag; see
	 * `PptxViewerOptions.areaChart3D`. Same "already ANDed" note as
	 * `getSmartArt3D`.
	 */
	getAreaChart3D(): boolean;
	/**
	 * Opt-in interactive WebGL pie3D-chart renderer flag; see
	 * `PptxViewerOptions.pieChart3D`. Same "already ANDed" note as
	 * `getSmartArt3D`.
	 */
	getPieChart3D(): boolean;
	/**
	 * Whether this viewer draws the deck's linked web content now (`linkedContentAllowed`):
	 * every stage, thumbnail and preview this controller builds passes it on.
	 */
	getLinkedContentAllowed(): boolean;
	/**
	 * `viewerOptions.advanced.pixelateMosaicAnimation`. `true` plays the
	 * blocky mosaic reveal for `p:animEffect/@filter="pixelate"`; `false`
	 * (the default, matching PowerPoint's own behaviour) snaps the element
	 * to its end state. See `resolveFilterEffect`'s doc in
	 * `pptx-viewer-shared`'s `animation-filter-effects.ts`.
	 */
	getPixelateMosaicAnimation(): boolean;
	/** History-integrated handout master layout mutation. */
	onHandoutSlidesPerPageChange(count: number): void;
	onMasterBackgroundColorChange(color: string): void;
	/** Run a Slide Master view sidebar CRUD command (B4). */
	onMasterCrudAction(id: MasterViewCrudActionId): void;
	onSectionToggle(sectionId: string): void;
	onSectionRename(sectionId: string, name: string): void;
	onSectionDelete(sectionId: string): void;
	onSectionMove(sectionId: string, direction: 'up' | 'down'): void;
	onSectionAddAfter(slideIndex: number): void;
	/** Navigate from a presentation Zoom tile. */
	onZoomClick(target: ZoomNavigationTarget, returnSlideIndex: number): void;
	/** A canvas comment marker dot was clicked; bring the comments UI on screen. */
	onCommentMarkerClick?(commentId: string): void;
	onSmartArtNodeTextChange?(element: PptxElement, nodeId: string, text: string): void;
	onSmartArtNodeFillChange?(element: PptxElement, nodeId: string, fill: string): void;
	/**
	 * Commit a chart data point dragged on the canvas. Gated on `interactive`
	 * below with the SmartArt hooks, so thumbnails, the presenter console and
	 * export rasters never arm the chart marks.
	 */
	onChartPointChange?(element: PptxElement, chartData: PptxChartData): void;
	/**
	 * A table column/row boundary was dragged on the canvas. Gated on
	 * `interactive` with the other on-canvas edit hooks.
	 */
	onTableResizeColumns?(element: PptxElement, widths: number[]): void;
	onTableResizeRow?(element: PptxElement, rowIndex: number, height: number): void;
	/**
	 * A chart part was pressed on the canvas. Gated on `interactive` with the
	 * other chart/SmartArt hooks. See `ElementRenderContext.onChartPartSelect`.
	 */
	onChartPartSelect?(element: PptxElement, part: ChartPartRef): void;
	/**
	 * Invoked after every stage render (the stage host is rebuilt with
	 * `replaceChildren`); the editor re-mounts its overlay layer here.
	 */
	onStageRendered?(): void;
	/** The host's `onElementRenderError`, read at render time (`console.error` when absent). */
	getElementRenderErrorHandler?(): ElementRenderErrorHandler | undefined;
}

export interface RenderController {
	/** Re-render everything (used after a chrome rebuild). */
	renderAll(): void;
	/** Re-render the main stage + toolbar counters at the current state. */
	renderStage(): void;
	/** Forget the viewport measurement the fit scale reuses; call when the viewport resizes. */
	invalidateViewportSize(): void;
	/** Rebuild the thumbnail rail from the current slide list. */
	renderThumbnails(forceRepaint?: boolean): void;
	/**
	 * Render one slide statically at `scale` (template elements included), for
	 * surfaces outside the main canvas such as Reading View. Same path the
	 * thumbnail rail draws through, so no surface grows its own element renderer.
	 */
	renderSlideNode(slide: PptxSlide, scale: number): HTMLElement;
	/** Resolve the requested zoom into a concrete scale factor. */
	effectiveScale(): number;
	/**
	 * The editing canvas's scale, also during a slide show, which draws at its own
	 * fit instead: the stored zoom, or at fit the editing canvas's last fit.
	 */
	editingScale(): number;
	/**
	 * Scale at which the slide exactly fits the viewport, i.e. the scale that
	 * {@link zoomPercent} reports as 100%. The zoom controls need it because the
	 * stored zoom is an ABSOLUTE scale while the shared zoom step is expressed
	 * relative to fit, exactly as React's is.
	 */
	fitScale(): number;
	/** Display zoom relative to fit-to-viewport (fit === 100%), like React. */
	zoomPercent(): number;
	/**
	 * Presentation-mode animation/transition playback, driven by the stage
	 * rebuild flow. Navigation (`viewer-controls`) consults `advance()` so a
	 * "next" first steps the on-click animation timeline before advancing slides.
	 */
	readonly presentationPlayback: PresentationPlayback;
}

/**
 * The DOM render orchestration for {@link PptxViewer}: turns store state into
 * stage / thumbnail / toolbar updates. Split from the class to keep both
 * halves small; it owns no state of its own.
 */
export function createRenderController(deps: RenderControllerDeps): RenderController {
	const { doc, store, registry } = deps;
	const presentationPlayback = createPresentationPlayback();

	// Render context + stage node of the last presentation render, so playback can
	// re-render single elements (staged build, `p:animClr`) without a full rebuild.
	let presentationContext: ElementRenderContext | null = null;
	let presentationStageNode: HTMLElement | null = null;
	const captureContext = (context: ElementRenderContext): void => {
		presentationContext = context;
	};
	// Failed elements per kind of surface (canvas, show, stills): an unchanged failed element is
	// neither retried nor reported again on every rebuild; a replaced element object retries.
	const failuresBySurface = new Map<string, ElementRenderFailures>();
	const failuresFor = (presenting: boolean, interactive: boolean): ElementRenderFailures => {
		const key = `${presenting}:${interactive}`;
		let failures = failuresBySurface.get(key);
		if (!failures) {
			failures = createElementRenderFailures();
			failuresBySurface.set(key, failures);
		}
		return failures;
	};

	const renderStageFor = (
		slide: PptxSlide,
		scale: number,
		presenting = false,
		interactive = false,
		canvasSize = store.get().canvasSize,
	): HTMLElement => {
		const state = store.get();
		const template = visibleTemplateElements(
			slide,
			state.templateElementsBySlideId[slide.id] ?? [],
		);
		const renderSlide = template.length
			? { ...slide, elements: [...template, ...slide.elements] }
			: slide;
		return renderSlideStage({
			document: doc,
			slide: renderSlide,
			linkedContent: deps.getLinkedContentAllowed(),
			canvasSize,
			mediaDataUrls: state.mediaDataUrls,
			colorScheme: state.colorScheme,
			fontScheme: state.fontScheme,
			formatScheme: state.formatScheme,
			tableStyleMap: state.tableStyleMap,
			fieldContext: buildRenderFieldContext(state, slide),
			// Only the editing canvas marks the Find bar's matches.
			findHighlights:
				interactive && !presenting
					? findTextHighlightsByElement(state.findMatches, state.findMatchIndex, state.currentSlide)
					: undefined,
			registry,
			t: deps.getTranslator(),
			scale,
			gridSpacingPx: computeGridSpacingPx(state.viewProperties?.gridSpacing, 10),
			smartArt3D: deps.getSmartArt3D(),
			surfaceChart3D: deps.getSurfaceChart3D(),
			barChart3D: deps.getBarChart3D(),
			lineChart3D: deps.getLineChart3D(),
			areaChart3D: deps.getAreaChart3D(),
			pieChart3D: deps.getPieChart3D(),
			presenting,
			slides: state.slides,
			currentSlideIndex: state.currentSlide,
			onZoomClick: deps.onZoomClick,
			onSmartArtNodeTextChange: interactive ? deps.onSmartArtNodeTextChange : undefined,
			onSmartArtNodeFillChange: interactive ? deps.onSmartArtNodeFillChange : undefined,
			onChartPointChange: interactive ? deps.onChartPointChange : undefined,
			onTableResizeColumns: interactive ? deps.onTableResizeColumns : undefined,
			onTableResizeRow: interactive ? deps.onTableResizeRow : undefined,
			chartPartSelection: state.chartPartSelection,
			onChartPartSelect: interactive ? deps.onChartPartSelect : undefined,
			// Only the interactive canvas arms a chart's on-canvas mark hit-testing
			// (`chart-editable.ts` requires BOTH `interactive` and this to include the
			// chart's id), so thumbnails and export rasters never see it either way.
			selectedElementIds: interactive ? new Set(state.selectedElementIds) : undefined,
			interactive,
			// Thumbnails, sorter tiles, presenter previews and the reading view are
			// static: element ids stay unique to the canvas and the show stage.
			exposeElementIds: stageKeepsElementIds({ interactive, presenting }),
			templateEditing: state.editTemplateMode || state.masterViewTarget !== null,
			// Native-animation state + context capture only for the live presentation
			// stage; the editor canvas and thumbnails render statically.
			presentationStates: presenting ? presentationPlayback.elementStates : undefined,
			captureContext: presenting ? captureContext : undefined,
			onElementRenderError: deps.getElementRenderErrorHandler?.(),
			elementRenderFailures: failuresFor(presenting, interactive),
		});
	};

	/** Re-render tracked elements in place against the current playback states. */
	const reRenderElements = (ids: readonly string[]): void => {
		if (presentationContext && presentationStageNode) {
			reRenderPresentationElements(presentationContext, presentationStageNode, ids);
		}
	};
	// The scale is read on every pointer event; measure the viewport once per stage render or
	// resize instead of on each read.
	const viewportMeasure: ViewportMeasureCache = {};
	const invalidateViewportSize = (): void => {
		viewportMeasure.client = undefined;
	};
	const fitScaleFor = (canvasSize: { width: number; height: number }): number => {
		const state = store.get();
		const viewport = deps.getChrome().viewport;
		return fitViewerViewport(
			viewport,
			canvasSize,
			deps.getFitOptions?.() ?? {},
			state.presenting,
			viewportMeasure,
		);
	};
	const effectiveScaleFor = (canvasSize: { width: number; height: number }): number => {
		const state = store.get();
		// The zoom belongs to the editing canvas: the show always fits the slide to the
		// screen, and the editing zoom is still there when the show ends.
		return state.zoom !== 'fit' && !state.presenting ? state.zoom : fitScaleFor(canvasSize);
	};

	const effectiveScale = (): number => {
		return effectiveScaleFor(store.get().canvasSize);
	};

	const fitScale = (): number => {
		return fitScaleFor(store.get().canvasSize);
	};

	// The editing canvas's fit when the stage last drew outside a show. During a show
	// the viewport has the show's layout, so the editing fit cannot be measured then.
	let lastEditingFit: number | undefined;
	const editingScale = (): number => {
		const state = store.get();
		if (state.zoom !== 'fit') {
			return state.zoom;
		}
		return state.presenting ? (lastEditingFit ?? fitScale()) : fitScale();
	};

	const zoomPercent = (): number => {
		const canvasSize = store.get().canvasSize;
		return (effectiveScaleFor(canvasSize) / fitScaleFor(canvasSize)) * 100;
	};

	const renderStage = (): void => {
		invalidateViewportSize();
		const chrome = deps.getChrome();
		const state = store.get();
		const target = state.masterViewTarget;
		const slide: PptxSlide | undefined = target
			? masterViewPseudoSlide(
					{ slideMasters: state.slideMasters },
					{
						tab: 'slides',
						masterIndex: target.masterIndex,
						layoutIndex: target.layoutIndex,
					},
				)
			: state.slides[state.currentSlide];
		const specialMaster = target && state.masterViewTab !== 'slides';
		const pageSize = specialMaster
			? state.masterViewTab === 'notes'
				? (state.notesCanvasSize ?? DEFAULT_MASTER_PAGE_SIZE)
				: DEFAULT_MASTER_PAGE_SIZE
			: state.canvasSize;
		const hasContent = specialMaster || Boolean(slide);
		chrome.setEmpty(!hasContent);
		const scale = effectiveScaleFor(pageSize);
		if (!state.presenting) {
			lastEditingFit = fitScaleFor(state.canvasSize);
		}
		chrome.stageWrap.style.width = `${pageSize.width * scale}px`;
		chrome.stageWrap.style.height = `${pageSize.height * scale}px`;
		// A live editor owns native selection/history. Repaint its model underneath
		// the existing overlay without detaching (or re-appending) that surface.
		const liveOverlay =
			hasContent && state.editable && !state.presenting && !state.loading
				? Array.from(chrome.stageWrap.children).find(
						(node) =>
							node.classList.contains('pptxv-editor-overlay') &&
							node.querySelector('[data-inline-editor]'),
					)
				: undefined;
		// Keep the outgoing stage's live 3D views for the rebuild below
		// (render/elements/three-view-reuse.ts).
		const liveThreeViews = collectThreeViews(chrome.stageWrap);
		// Build the new stage before clearing the old one: a rebuild that throws leaves the last
		// good canvas on screen instead of an empty one (a failing element alone is omitted by
		// the stage itself).
		let stageNode: HTMLElement | null = null;
		if (specialMaster) {
			const selectedMaster =
				state.masterViewTab === 'notes' ? state.notesMaster : state.handoutMaster;
			if (selectedMaster?.elements?.length) {
				stageNode = renderStageFor(
					{
						id: selectedMaster.path,
						rId: '',
						slideNumber: 0,
						elements: selectedMaster.elements,
						backgroundColor: selectedMaster.backgroundColor,
						backgroundImage: selectedMaster.backgroundImage,
					},
					scale,
					false,
					true,
					pageSize,
				);
				stageNode.dataset.testid =
					state.masterViewTab === 'notes' ? 'notes-master-page' : 'handout-master-page';
			} else {
				const scaledSize = { width: pageSize.width * scale, height: pageSize.height * scale };
				stageNode =
					state.masterViewTab === 'notes'
						? renderNotesMasterCanvas(
								doc,
								deps.getTranslator(),
								state.notesMaster,
								scaledSize,
								scale,
							)
						: renderHandoutMasterCanvas(
								doc,
								deps.getTranslator(),
								state.handoutMaster,
								scaledSize,
								state.handoutSlidesPerPage,
							);
			}
		} else if (slide) {
			stageNode = withReusableThreeViews(liveThreeViews, () =>
				renderStageFor(slide, scale, state.presenting, true, pageSize),
			);
			// Numbered comment markers, drawn inside the stage whenever an editable
			// slide has comments (Vue's visibility semantics). The stage is rebuilt
			// on every store change, so the dots track the comment model live.
			if (state.editable && !state.presenting) {
				appendCommentMarkers(
					doc,
					stageNode,
					slide.comments ?? [],
					pageSize,
					deps.getTranslator(),
					deps.onCommentMarkerClick,
				);
			}
		}
		disposePptxRenderStage(chrome.stageWrap);
		if (liveOverlay) {
			for (const child of Array.from(chrome.stageWrap.childNodes)) {
				if (child !== liveOverlay) {
					child.remove();
				}
			}
		} else {
			chrome.stageWrap.replaceChildren();
		}
		if (stageNode && slide) {
			chrome.stageWrap.insertBefore(stageNode, liveOverlay ?? null);
		}
		// React shows zoom relative to fit-to-viewport (fit === 100%), so the
		// default reads 100% instead of the raw stage scale factor.
		const stageZoomPercent = (scale / fitScaleFor(pageSize)) * 100;
		chrome.ribbon?.update({
			current: state.currentSlide,
			total: state.slides.length,
			zoomPercent: stageZoomPercent,
		});
		chrome.statusBar?.update({
			current: state.currentSlide,
			total: state.slides.length,
			zoomPercent: stageZoomPercent,
		});
		chrome.presentationTouchControls.update(state.currentSlide, state.slides.length);
		// The phone's Slides sheet paints real thumbnails, so it needs the same
		// stage renderer the desktop rail is handed.
		chrome.mobileActionSheets?.setThumbnailRenderer(
			(thumbSlide, thumbScale) => renderStageFor(thumbSlide, thumbScale),
			state.canvasSize.width,
			state.canvasSize.height,
		);
		chrome.mobileActionSheets?.update(state.currentSlide, state.slides, slide?.comments ?? []);
		chrome.notes.update({
			slide: specialMaster ? undefined : slide,
			editable: state.editable,
			notesStyle: state.notesMaster?.notesStyle,
		});
		deps.onStageRendered?.();
		// Drive presentation-mode entrance state + slide transitions off the fresh
		// stage. Guarded on `presenting` inside `syncStage`; a no-op otherwise.
		if (stageNode) {
			presentationStageNode = stageNode;
			presentationPlayback.syncStage({
				doc,
				stageWrap: chrome.stageWrap,
				stage: stageNode,
				slide,
				slideIndex: state.currentSlide,
				presenting: state.presenting,
				showWithAnimation: state.presentationProperties.showWithAnimation,
				mediaDataUrls: state.mediaDataUrls,
				getLinkedContentAllowed: deps.getLinkedContentAllowed,
				reRenderElements,
				// PowerPoint shows a slide you step BACK onto with its builds already
				// played; the store marks the pending entry as backward.
				seedCompleted: state.enteringBackward === true,
				// Lets the controller resolve a `p:anim` formula that needs the
				// animated shape's real box (Grow And Turn's `-#ppt_w/2` fly-in) and
				// a scheme-colour ramp stop instead of falling back.
				canvasSize: state.canvasSize,
				themeColorMap: state.colorScheme ? buildThemeColorMap(state.colorScheme) : undefined,
				pixelateMosaicAnimation: deps.getPixelateMosaicAnimation(),
			});
		} else {
			presentationStageNode = null;
			presentationContext = null;
			presentationPlayback.reset();
		}
	};

	const renderThumbnails = (forceRepaint = true): void => {
		const state = store.get();
		const rail = deps.getChrome().thumbnails;
		if (state.masterViewTarget) {
			rail?.setVisible(false);
			deps.getChrome().masterSidebar.setVisible(true);
			deps.getChrome().masterSidebar.render({
				tab: state.masterViewTab,
				masters: state.slideMasters,
				active: state.masterViewTarget,
				canvasSize: state.canvasSize,
				notesBackground: state.notesMaster?.backgroundColor,
				notesPlaceholders: state.notesMaster?.placeholders,
				notesMasterPresent: Boolean(state.notesMaster),
				handoutBackground: state.handoutMaster?.backgroundColor,
				handoutPlaceholders: state.handoutMaster?.placeholders,
				handoutMasterPresent: Boolean(state.handoutMaster),
				handoutSlidesPerPage: state.handoutSlidesPerPage,
				editable: state.editable,
				crudActions: currentMasterViewCrudActions(state),
				onCrudAction: deps.onMasterCrudAction,
				renderStage: renderStageFor,
				onSelect: (masterIndex, layoutIndex) => {
					store.set({
						masterViewTarget: { masterIndex, layoutIndex },
						selectedElementId: null,
						selectedElementIds: [],
					});
				},
				onTabChange: (masterViewTab) => {
					store.set({ masterViewTab, selectedElementId: null, selectedElementIds: [] });
				},
				onCollapse: () => {
					store.set({
						masterViewTarget: null,
						masterViewTab: 'slides',
						editTemplateMode: false,
						selectedElementId: null,
						selectedElementIds: [],
					});
				},
				onHandoutSlidesPerPageChange: (handoutSlidesPerPage) => {
					deps.onHandoutSlidesPerPageChange(handoutSlidesPerPage);
				},
				onMasterBackgroundColorChange: deps.onMasterBackgroundColorChange,
			});
		} else {
			deps.getChrome().masterSidebar.setVisible(false);
			rail?.setVisible(true);
			rail?.render(
				state.slides,
				state.canvasSize,
				renderStageFor,
				state.sections,
				state.editable
					? {
							toggle: deps.onSectionToggle,
							rename: deps.onSectionRename,
							delete: deps.onSectionDelete,
							move: deps.onSectionMove,
							addAfter: deps.onSectionAddAfter,
						}
					: undefined,
				{ forceRepaint },
			);
		}
	};

	return {
		renderAll() {
			const chrome = deps.getChrome();
			const state = store.get();
			chrome.setLoading(state.loading, state.fontProgress);
			chrome.setError(state.error);
			chrome.setPresenting(state.presenting);
			renderThumbnails();
			renderStage();
			chrome.thumbnails?.setActive(state.currentSlide);
			chrome.notes.setExpanded(state.notesExpanded);
			chrome.ribbon?.setNotesExpanded(state.notesExpanded);
			chrome.mobileActionSheets?.setNotesExpanded(state.notesExpanded);
			chrome.ribbon?.setTemplateEditing(state.editTemplateMode);
			chrome.ribbon?.setViewOptions(state);
		},
		renderStage,
		invalidateViewportSize,
		renderThumbnails,
		renderSlideNode: (slide, scale) => renderStageFor(slide, scale),
		effectiveScale,
		editingScale,
		fitScale,
		zoomPercent,
		presentationPlayback,
	};
}
