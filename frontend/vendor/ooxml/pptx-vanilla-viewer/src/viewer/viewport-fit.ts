import {
	calculateViewportFit,
	editorViewportFitFor,
	measureViewportClientSize,
	resolveViewportFitOptions,
} from 'ooxml-ui/pptx';
import type { CanvasSize, ViewportClientSize, ViewportFitOptions } from 'ooxml-ui/pptx';

/**
 * The last fractional measurement of a viewport, reused until its owner clears it (a stage
 * render, a viewport resize). The fit scale is read on every pointer event and selection
 * change, and a full measurement (computed style and bounding rect) on each of those slowed a
 * tap enough to miss the double-tap window.
 */
export interface ViewportMeasureCache {
	/** The viewport measured; another element (a rebuilt chrome) starts afresh. */
	viewport?: HTMLElement | undefined;
	/** The padding last written to it; writing a different one discards `client`. */
	padding?: string | undefined;
	client?: ViewportClientSize | undefined;
	/** `clientWidth` read with `client`, and dropped with it. */
	clientWidth?: number | undefined;
}

/** Apply explicit host padding to both the CSS box and its fit measurement. */
export function fitViewerViewport(
	viewport: HTMLElement,
	canvasSize: CanvasSize,
	options: ViewportFitOptions,
	presenting: boolean,
	cache: ViewportMeasureCache = {},
): number {
	const policy = presenting ? { fitPadding: 0, maxFitScale: null } : options;
	// Reading clientWidth forces a layout whenever the DOM changed since the last one, and the fit
	// is read several times per slide switch: take it from the cache while the measurement holds.
	const cached = cache.viewport === viewport && cache.client !== undefined;
	const clientWidth =
		cached && cache.clientWidth !== undefined ? cache.clientWidth : viewport.clientWidth;
	const defaults = editorViewportFitFor(clientWidth);
	{
		const { horizontal, vertical } = resolveViewportFitOptions(policy, defaults).fitPadding;
		const padding = `${vertical}px ${horizontal}px`;
		if (cache.viewport !== viewport || cache.padding !== padding) {
			viewport.style.padding = padding;
			cache.viewport = viewport;
			cache.padding = padding;
			cache.client = undefined;
		}
	}
	// Fractional, not clientWidth: a whole-pixel size rounds up by up to half a pixel and the
	// fitted slide would overflow the viewport by that much.
	if (cache.client === undefined) {
		cache.client = measureViewportClientSize(viewport);
		cache.clientWidth = clientWidth;
	}
	const client = cache.client;
	return calculateViewportFit(
		{
			viewportWidth: client.width,
			viewportHeight: client.height,
			canvasWidth: Math.max(canvasSize.width, 1),
			canvasHeight: Math.max(canvasSize.height, 1),
			...policy,
		},
		defaults,
	).scale;
}
