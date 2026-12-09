import type { ToolbarActionId } from 'ooxml-ui/pptx';
import type { PptxElement, PptxLayoutPreview } from 'pptx-viewer-core';
import { hasShapeProperties } from 'pptx-viewer-core';

import type { EditActions } from '../../../editor/editor-edit-ops';
import { canFormatText, readTextFormatState } from '../../../editor/editor-format-mutations';
import type { Translator } from '../../../i18n';
import { createEl, createLazyChartRegistry, renderSlideStage } from '../../../render';
import type { RibbonGalleryHub } from '../gallery/gallery-hub';
import { createRibbonGalleryHub } from '../gallery/gallery-hub';
import type { LayoutOption } from '../ribbon-types';
import type { ClipboardGroup } from './clipboard-group';
import { createClipboardGroup } from './clipboard-group';
import type { DrawingGroup } from './drawing-group';
import { createDrawingGroup } from './drawing-group';
import type { EditingGroup } from './editing-group';
import { createEditingGroup } from './editing-group';
import type { FontGroup } from './font-group';
import { createFontGroup } from './font-group';
import type { ParagraphGroup } from './paragraph-group';
import { createParagraphGroup } from './paragraph-group';
import type { SlidesGroup } from './slides-group';
import { createSlidesGroup } from './slides-group';

/** Cap on artwork drawn per thumbnail; layouts never legitimately exceed this. */
const MAX_PREVIEW_ELEMENTS = 100;

export interface HomeTabDeps {
	edit: EditActions;
	onToggleFindReplace(): void;
	openSelectionPane?(): void;
	openPositionPane?(): void;
	/** False when the host removed the Slide Templates dialog (default: available). */
	isSlideTemplatesAvailable?(): boolean;
	/** Host-hidden ribbon controls (Merge Shapes / Crop are never built when hidden). */
	hiddenActions?: readonly ToolbarActionId[];
	/** The ribbon's gallery hub (omitted: a private one dispatching through `edit`). */
	galleryHub?: RibbonGalleryHub;
}

export interface HomeTabSyncState {
	editable: boolean;
	selectedElement: PptxElement | undefined;
	hasClipboard: boolean;
	slideCount: number;
	selectedCount: number;
	/** Whether every selected element allows `a:spLocks/@noGrp` grouping. */
	selectionGroupable: boolean;
	formatPainterActive: boolean;
	layouts: readonly LayoutOption[];
	/** Artwork for the layout gallery thumbnails, keyed by layout path. */
	layoutPreviews?: ReadonlyMap<string, PptxLayoutPreview>;
	/** `layoutPath` of the active slide, marking the current gallery tile. */
	currentLayoutPath?: string;
	/** Theme major/minor latin faces, leading the font dropdown. */
	themeFonts?: { heading?: string; body?: string };
	/** Families the deck embeds, offered as their own dropdown group. */
	embeddedFontFamilies?: readonly string[];
	/** Families registered this session via File > Options > Fonts. */
	customFontFamilies?: readonly string[];
	/** B6: the deck's `p:clrMru`, most-recent-first. */
	recentColors?: readonly string[];
	/** The deck's resolved theme colour map, feeding the font-colour "Theme Colors" grid. */
	themeColorMap?: Record<string, string>;
	/** Shared `canMergeShapes` over the selection. */
	canMergeShapes?: boolean;
	/** A single croppable picture is selected. */
	canCrop?: boolean;
	/** Picture crop mode is on. */
	cropActive?: boolean;
}

export interface HomeTab {
	el: HTMLElement;
	update(state: HomeTabSyncState): void;
}

/**
 * Composes the Home tab's Clipboard, Slides, Font, Paragraph, Drawing and Editing groups.
 */
export function createHomeTab(doc: Document, t: Translator, deps: HomeTabDeps): HomeTab {
	const el = createEl(doc, 'div', 'pptxv-ribbon-tab-content');
	const { edit } = deps;
	let arrangeSelection: PptxElement | undefined;
	const galleryHub =
		deps.galleryHub ??
		createRibbonGalleryHub((result) => edit.applyRibbonGalleryResult(result), {
			preview: (result) => edit.previewRibbonGalleryResult(result),
			end: () => edit.endRibbonGalleryPreview(),
		});

	const clipboard: ClipboardGroup = createClipboardGroup(doc, t, {
		copy: edit.copy,
		cut: edit.cut,
		paste: edit.paste,
		toggleFormatPainter: edit.toggleFormatPainter,
	});
	const slides: SlidesGroup = createSlidesGroup(doc, t, {
		addSlide: edit.addSlide,
		insertSlideFromLayout: edit.insertSlideFromLayout,
		insertSlideFromTemplate: edit.insertSlideFromTemplate,
		isSlideTemplatesAvailable: deps.isSlideTemplatesAvailable,
		applyLayout: edit.applyLayout,
		resetSlide: edit.resetSlide,
		addSection: () => edit.sections.addSection(t('pptx.sections.defaultName')),
		getTemplateScheme: () => edit.getTemplateScheme(),
		renderLayoutPreview: (preview, geometry) =>
			renderSlideStage({
				document: doc,
				// The layout's artwork stands in for a slide so the element
				// renderers resolve fills and colours exactly as on the canvas.
				slide: {
					id: `layout-preview-${preview.path}`,
					rId: '',
					slideNumber: 0,
					elements: preview.elements.slice(0, MAX_PREVIEW_ELEMENTS),
					...geometry.slideBackground,
				},
				canvasSize: { width: geometry.surfaceWidth, height: geometry.surfaceHeight },
				// Images in a layout preview arrive already decoded as data URLs.
				mediaDataUrls: new Map<string, string>(),
				registry: createLazyChartRegistry(),
				t,
				exposeElementIds: false,
			}),
	});
	const font: FontGroup = createFontGroup(doc, t, {
		toggleBold: edit.toggleBold,
		toggleItalic: edit.toggleItalic,
		toggleUnderline: edit.toggleUnderline,
		toggleStrikethrough: edit.toggleStrikethrough,
		toggleTextShadow: edit.toggleTextShadow,
		setFontFamily: edit.setFontFamily,
		setFontSize: edit.setFontSize,
		changeFontSize: edit.changeFontSize,
		setTextColor: edit.setTextColor,
		setHighlightColor: edit.setHighlightColor,
		setCharacterSpacing: edit.setCharacterSpacing,
		changeCase: edit.changeCase,
		clearFormatting: edit.clearFormatting,
	});
	const paragraph: ParagraphGroup = createParagraphGroup(
		doc,
		t,
		{
			toggleBulletList: edit.toggleBulletList,
			toggleNumberedList: edit.toggleNumberedList,
			increaseIndent: edit.increaseIndent,
			decreaseIndent: edit.decreaseIndent,
			setTextAlign: edit.setTextAlign,
			setLineSpacing: edit.setLineSpacing,
			setTextDirection: edit.setTextDirection,
			setColumnCount: edit.setColumnCount,
		},
		galleryHub,
	);
	const editing: EditingGroup = createEditingGroup(doc, t, {
		toggleFindReplace: deps.onToggleFindReplace,
		selectAll: edit.selectAll,
	});
	const drawing: DrawingGroup = createDrawingGroup(
		doc,
		t,
		{
			arrange: {
				align: edit.alignElements,
				distribute: edit.distributeElements,
				flip: (axis) => (axis === 'horizontal' ? edit.flipHorizontal() : edit.flipVertical()),
				rotation: () => ({
					element: arrangeSelection,
					patch: (elementId, patch) =>
						edit.applyRibbonGalleryResult({ kind: 'element', elementId, patch }),
				}),
				group: edit.groupSelected,
				ungroup: edit.ungroupSelected,
				position: deps.openPositionPane,
				selectionPane: deps.openSelectionPane,
			},
			insertShape: (shapeType) => edit.insert('shape', shapeType),
			bringForward: edit.bringForward,
			sendBackward: edit.sendBackward,
			bringToFront: edit.bringToFront,
			sendToBack: edit.sendToBack,
			setShapeFill: edit.setShapeFill,
			setShapeStroke: edit.setShapeStroke,
		},
		galleryHub,
	);
	const addIns = doc.createElement('pptx-ui-ribbon-home-add-ins');
	el.append(clipboard.el, slides.el, font.el, paragraph.el, drawing.el, editing.el, addIns);

	return {
		el,
		update({
			editable,
			selectedElement,
			hasClipboard,
			slideCount,
			selectedCount,
			selectionGroupable,
			formatPainterActive,
			layouts,
			layoutPreviews,
			currentLayoutPath,
			themeFonts,
			embeddedFontFamilies,
			customFontFamilies,
			recentColors,
			themeColorMap,
		}) {
			arrangeSelection = selectedElement;
			const canFormat = canFormatText(selectedElement);
			const text = readTextFormatState(selectedElement);
			const hasSelection = selectedElement !== undefined;
			const shapeStyle =
				selectedElement && hasShapeProperties(selectedElement)
					? selectedElement.shapeStyle
					: undefined;
			clipboard.update({ hasSelection, hasClipboard, editable, formatPainterActive });
			slides.update({ editable, slideCount, layouts, layoutPreviews, currentLayoutPath });
			font.update({
				// A selected table formats its selected cells' runs (PowerPoint).
				canFormat: canFormat || selectedElement?.type === 'table',
				editable,
				text,
				themeFonts,
				embeddedFontFamilies,
				customFontFamilies,
				recentColors,
				themeColorMap,
			});
			paragraph.update({ canFormat, editable, text });
			editing.update({ editable });
			addIns.state = { controls: {}, translate: t };
			drawing.update({
				editable,
				hasSelection,
				selectedCount,
				selectedElement,
				canGroup: selectedCount > 1 && selectionGroupable,
				recentColors,
				themeColorMap,
				fillColor: shapeStyle?.fillColor,
				fillColorRef: shapeStyle?.fillColorRef,
				strokeColor: shapeStyle?.strokeColor,
				strokeColorRef: shapeStyle?.strokeColorRef,
			});
		},
	};
}
