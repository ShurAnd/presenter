/**
 * host-fonts.ts: the vanilla viewer's `fonts` option over the shared host-fonts controller
 * (`createPptxHostFonts` in `ooxml-ui/pptx`).
 *
 * One controller per `PptxViewer`: it adds the host's faces to the viewer document's
 * `FontFaceSet` (and removes them again on a change or `destroy()`), gives their bytes to the
 * WordArt outline cache, and records the loaded families in the store's `hostFontFamilies`, which
 * the Home tab's font picker offers ahead of the session's custom fonts. The loading controller
 * awaits its `ready` before showing a deck, and the PDF export embeds its files.
 *
 * @module viewer/host-fonts
 */
import { createPptxHostFonts } from 'ooxml-ui/pptx';
import type { HostFontsOption, PptxHostFonts } from 'ooxml-ui/pptx';

import { glyphOutlineFontCache } from './glyph-outline-cache';
import type { Store } from './state/store';
import type { ViewerState } from './state/viewer-state';

/** Create the viewer's host fonts and apply the initial `fonts` option at once. */
export function createViewerHostFonts(
	doc: Document,
	store: Store<ViewerState>,
	fonts: HostFontsOption,
): PptxHostFonts {
	const hostFonts = createPptxHostFonts({
		target: () => doc.fonts,
		outlineCache: glyphOutlineFontCache,
		onChange: (families) => store.set({ hostFontFamilies: [...families] }),
	});
	void hostFonts.update(fonts);
	return hostFonts;
}
