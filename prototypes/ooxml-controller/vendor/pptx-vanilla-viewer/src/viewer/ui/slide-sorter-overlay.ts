import {
	createSlideSorterController,
	defineZoomSlider,
	HIDDEN_SLIDE_ATTRIBUTE,
	HIDDEN_SLIDE_LABEL_KEY,
	hiddenSlideCue,
	slideClipboardLabels,
	slideSorterView,
} from 'ooxml-ui/pptx';
import type { SlideSorterState, SlidePasteRequest } from 'ooxml-ui/pptx';
import type { PptxElement, PptxSlide } from 'pptx-viewer-core';

import type { Translator } from '../i18n';
import { createEl } from '../render';
import { openSlideSorterContextMenu } from './slide-sorter-context-menu';

export interface SlideSorterOptions {
	slides: readonly PptxSlide[];
	clipboardTemplates?: Record<string, PptxElement[]>;
	current: number;
	renderSlide?(slide: PptxSlide, scale: number): HTMLElement;
	onSelect(index: number): void;
	onReorder(from: number, to: number): void;
	onDelete(index: number): void;
	onDuplicate(index: number): void;
	onPaste?(request: SlidePasteRequest): void;
	onCopySystem?(indexes: number[]): Promise<void>;
	onPasteSystem?(insertAt: number): Promise<void>;
	onUndo?(): void;
	onRedo?(): void;
	onToggleHidden(index: number): void;
	/** Whether the host allows edits; gates the deck-writing shortcuts. */
	canEdit?: boolean;
	/**
	 * Slide ids copied in the sorter. The caller keeps the object when it
	 * re-opens the overlay after an edit, so Copy then Paste survives the
	 * re-render.
	 */
	clipboard?: { ids: string[]; state?: SlideSorterState };
}

/** The scale a sorter thumbnail is drawn at before it is scaled to fit its card. */
const THUMBNAIL_RENDER_SCALE = 0.4;

export function openSlideSorterOverlay(
	doc: Document,
	host: HTMLElement,
	t: Translator,
	options: SlideSorterOptions,
): void {
	host.querySelector('[data-pptx-slide-sorter]')?.remove();
	const overlay = createEl(doc, 'section', 'pptxv-slide-sorter');
	overlay.dataset.pptxSlideSorter = 'true';
	overlay.setAttribute('role', 'dialog');
	const header = createEl(doc, 'header');
	const title = createEl(doc, 'h2');
	title.textContent = t('pptx.slideSorter.title');
	const count = createEl(doc, 'span');
	count.textContent = t('pptx.slideSorter.slideCount', { count: options.slides.length });
	const close = createEl(doc, 'button');
	close.type = 'button';
	close.textContent = '×';
	close.setAttribute('aria-label', t('pptx.slideSorter.close'));
	const clipboardControl = doc.createElement(
		'pptx-ui-slide-clipboard',
	) as import('ooxml-ui/pptx').PptxUiSlideClipboardElement;
	clipboardControl.labels = slideClipboardLabels(t);
	clipboardControl.copyAction = options.onCopySystem
		? () => options.onCopySystem!(controller.selectedIndexes())
		: undefined;
	clipboardControl.pasteAction =
		options.canEdit !== false && options.onPasteSystem
			? () => options.onPasteSystem!(controller.pasteInsertAt())
			: undefined;
	header.append(title, count, clipboardControl, close);
	overlay.appendChild(header);
	const grid = createEl(doc, 'div', 'pptxv-sorter-grid');

	// Slide ids copied in this sorter session (the shared Copy / Paste pair).
	const clipboard = options.clipboard ?? { ids: [] };
	let closeMenu: (() => void) | null = null;
	const controller = createSlideSorterController(
		{
			slides: () => options.slides,
			activeIndex: () => options.current,
			canEdit: () => options.canEdit !== false,
			clipboardTemplates: () => options.clipboardTemplates,
			onOperation: (operation, indexes) => {
				for (const index of indexes) {
					if (operation === 'delete') {
						options.onDelete(index);
					} else if (operation === 'duplicate') {
						options.onDuplicate(index);
					} else {
						options.onToggleHidden(index);
					}
				}
			},
			onPaste: (request) => options.onPaste?.(request),
			onMove: (from, to) => options.onReorder(from, to),
			onClose: () => dismiss(),
			onUndo: options.onUndo,
			onRedo: options.onRedo,
		},
		{ initial: clipboard.state },
	);
	const refreshSelection = (): void => {
		const { sorter } = controller.getSnapshot();
		clipboard.state = sorter;
		clipboard.ids = sorter.clipboardIds;
		const view = slideSorterView(controller.getSnapshot(), options.slides);
		if (!controller.getSnapshot().menu) {
			closeMenu?.();
			closeMenu = null;
		}
		overlay
			.querySelectorAll<HTMLElement>('[data-pptx-chrome="sorter-tile"]')
			.forEach((card, index) => {
				const selected = view.selectedIds.has(options.slides[index].id);
				card.dataset.pptxSelected = String(selected);
				card.classList.toggle('is-current', selected);
				card.classList.toggle('is-drop-target', controller.getSnapshot().dragOverIndex === index);
			});
		if (zoom.value !== sorter.zoom) {
			zoom.value = sorter.zoom;
		}
		grid.style.gridTemplateColumns = `repeat(${view.gridColumns}, minmax(0, 1fr))`;
		fitThumbnails();
	};
	/**
	 * Each thumbnail is drawn once at {@link THUMBNAIL_RENDER_SCALE} and scaled to its card's
	 * width, so it fills the card at the slide's own aspect ratio at every zoom (the card height
	 * follows the ratio rather than a fixed pixel height that cropped it).
	 */
	const fitThumbnails = (): void => {
		for (const frame of grid.querySelectorAll<HTMLElement>('.pptxv-sorter-thumb')) {
			const slide = frame.firstElementChild as HTMLElement | null;
			const width = slide?.offsetWidth ?? 0;
			const height = slide?.offsetHeight ?? 0;
			if (!slide || width <= 0 || height <= 0) {
				continue;
			}
			frame.style.aspectRatio = `${width} / ${height}`;
			const fit = frame.clientWidth / width;
			if (fit > 0) {
				slide.style.transform = `scale(${fit})`;
			}
		}
	};
	const resize =
		typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => fitThumbnails());
	defineZoomSlider(doc.defaultView?.customElements ?? customElements);
	const zoom = doc.createElement('office-ui-zoom-slider') as HTMLElement & { value: number };
	zoom.className = 'pptxv-sorter-zoom';
	zoom.setAttribute('min', '50');
	zoom.setAttribute('max', '200');
	zoom.setAttribute('step', '10');
	zoom.setAttribute('label', t('pptx.slideSorter.zoom'));
	zoom.setAttribute('slider-label', t('pptx.slideSorter.zoom'));
	zoom.setAttribute('out-label', t('pptx.slideSorter.zoomOut'));
	zoom.setAttribute('in-label', t('pptx.slideSorter.zoomIn'));
	zoom.value = controller.getSnapshot().sorter.zoom;
	zoom.addEventListener('input', () => controller.setZoom(Number(zoom.value)));
	const unsubscribe = controller.subscribe(refreshSelection);
	options.slides.forEach((slide, index) => {
		const card = createEl(doc, 'article', 'pptxv-sorter-card');
		card.dataset.pptxChrome = 'sorter-tile';
		card.dataset.pptxTouchPress = 'menu dblclick';
		card.addEventListener('contextmenu', (event) => {
			closeMenu?.();
			closeMenu = null;
			if (!controller.openMenu(index, event.clientX, event.clientY)) {
				return;
			}
			event.preventDefault();
			closeMenu = openSlideSorterContextMenu({
				doc,
				t,
				host: overlay,
				x: event.clientX,
				y: event.clientY,
				context: slideSorterView(controller.getSnapshot(), options.slides).menuContext,
				onCommand: (command) => controller.run(command),
			});
		});
		card.draggable = options.canEdit !== false;
		card.classList.toggle('is-current', index === options.current);
		card.classList.toggle('is-hidden', Boolean(slide.hidden));
		const preview = createEl(doc, 'button');
		preview.type = 'button';
		// The number lives in its own span so the hidden-slide slash can be drawn
		// across the number alone rather than the whole preview button.
		const num = createEl(doc, 'span', 'pptxv-sorter-num');
		num.textContent = String(index + 1);
		preview.appendChild(num);
		if (options.renderSlide) {
			const frame = createEl(doc, 'span', 'pptxv-sorter-thumb');
			frame.appendChild(options.renderSlide(slide, THUMBNAIL_RENDER_SCALE));
			preview.appendChild(frame);
			resize?.observe(frame);
		}
		preview.setAttribute('aria-label', t('pptx.compare.slideNumber', { number: index + 1 }));
		const cue = hiddenSlideCue(slide.hidden, 'sorter', index);
		if (cue.marker && cue.labelId) {
			card.setAttribute(HIDDEN_SLIDE_ATTRIBUTE, cue.marker);
			preview.setAttribute('aria-describedby', cue.labelId);
			const badge = createEl(doc, 'span', 'pptxv-sorter-hidden');
			badge.id = cue.labelId;
			badge.textContent = t(HIDDEN_SLIDE_LABEL_KEY);
			preview.appendChild(badge);
		}
		preview.addEventListener('click', (event) => controller.select(index, event));
		preview.addEventListener('dblclick', () => {
			options.onSelect(index);
			overlay.remove();
		});
		card.addEventListener('dragstart', (event) => {
			event.dataTransfer?.setData('text/plain', String(index));
			controller.dragStart(index);
		});
		card.addEventListener('dragover', (event) => {
			event.preventDefault();
			controller.dragOver(index);
		});
		card.addEventListener('dragleave', () => controller.dragLeave());
		card.addEventListener('dragend', () => controller.dragEnd());
		card.addEventListener('drop', (event) => {
			event.preventDefault();
			const data = event.dataTransfer?.getData('text/plain');
			controller.drop(index, data ? Number(data) : undefined);
		});
		card.append(preview);
		grid.appendChild(card);
	});
	overlay.appendChild(grid);

	const dismiss = (): void => {
		closeMenu?.();
		unsubscribe();
		resize?.disconnect();
		doc.removeEventListener('keydown', onKeyDown, true);
		overlay.remove();
	};
	const onKeyDown = (event: KeyboardEvent): void => {
		if (!overlay.isConnected) {
			unsubscribe();
			resize?.disconnect();
			doc.removeEventListener('keydown', onKeyDown, true);
			return;
		}
		controller.handleKeydown(event);
	};
	doc.addEventListener('keydown', onKeyDown, true);

	// The zoom control sits in a status bar at the bottom right, as in PowerPoint's Slide Sorter.
	const footer = createEl(doc, 'footer', 'pptxv-sorter-footer');
	footer.appendChild(zoom);
	overlay.appendChild(footer);
	close.addEventListener('click', dismiss);
	host.appendChild(overlay);
	refreshSelection();
	overlay.tabIndex = -1;
	overlay.focus();
}
