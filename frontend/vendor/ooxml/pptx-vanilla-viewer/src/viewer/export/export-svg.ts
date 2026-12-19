import { svgFileBlob } from 'ooxml-ui/pptx';
import type { SvgFileOptions } from 'ooxml-ui/pptx';
import type {
	PptxData,
	PptxSlide,
	SvgExportOptions as CoreSvgExportOptions,
} from 'pptx-viewer-core';
import { SvgExporter } from 'pptx-viewer-core';

/**
 * Options for the SVG exporters. A local alias rather than a re-export of
 * `pptx-viewer-core`: the declaration bundler wrote a re-export reached
 * through `export *` as a dotted name in an export list, which is a syntax
 * error for consumers (issue #33).
 */
export type SvgExportOptions = CoreSvgExportOptions & SvgFileOptions;

/** Export one parsed slide as resolution-independent SVG markup. */
export function exportSlideToSvg(
	slide: PptxSlide,
	width: number,
	height: number,
	options: SvgExportOptions = {},
): string {
	return SvgExporter.exportSlide(slide, width, height, options);
}

/** Export the selected slides in a parsed presentation as SVG markup. */
export function exportAllSlidesToSvg(data: PptxData, options: SvgExportOptions = {}): string[] {
	return SvgExporter.exportAll(data, options);
}

/** Export one parsed slide as an SVG file Blob, with the symbol face it needs embedded. */
export function exportSlideToSvgBlob(
	slide: PptxSlide,
	width: number,
	height: number,
	options: SvgExportOptions = {},
): Blob {
	return svgFileBlob(exportSlideToSvg(slide, width, height, options), options);
}

/** Export the selected slides as SVG file Blobs. */
export function exportAllSlidesToSvgBlobs(data: PptxData, options: SvgExportOptions = {}): Blob[] {
	return exportAllSlidesToSvg(data, options).map((svg) => svgFileBlob(svg, options));
}
