import type {
	DeckWebfontProgress,
	AccountAuthConfig,
	CompatibilityWarningToast,
	ReadOnlyRecommendation,
	RunProgramNotice,
	ToolbarActionId,
} from 'ooxml-ui/pptx';
import { observeEditorChromeState, observeElementHeight, signatureStatusView } from 'ooxml-ui/pptx';
import type { SignatureSummary, TextSegment } from 'pptx-viewer-core';

import type { Translator } from '../i18n';
import { createEl } from '../render';
import type { AccessibilityPanel } from './accessibility-panel';
import { createAccessibilityPanel } from './accessibility-panel';
import { createCompatToastStack } from './compat-toasts';
import { createExternalContentBar } from './external-content-bar';
import type { Inspector, InspectorHandlers } from './inspector';
import { createInspector } from './inspector';
import type { MasterViewSidebar } from './master-view-sidebar';
import { createMasterViewSidebar } from './master-view-sidebar';
import type { MobileActionSheets } from './mobile-action-sheets';
import { createMobileActionSheets } from './mobile-action-sheets';
import type { MobileToolbar } from './mobile-toolbar';
import { createMobileToolbar } from './mobile-toolbar';
import type { NotesPanel } from './notes-panel';
import { createNotesPanel } from './notes-panel';
import type { PresentationToolbar, PresentationToolbarHandlers } from './presentation-toolbar';
import { createPresentationToolbar } from './presentation-toolbar';
import type { PresentationTouchControls } from './presentation-touch-controls';
import { createPresentationTouchControls } from './presentation-touch-controls';
import type { ProtectedViewBanner } from './protected-view-banner';
import { createProtectedViewBanner } from './protected-view-banner';
import type { ModifyPasswordErrorReason, ReadOnlyBanner } from './read-only-banner';
import { createReadOnlyBanner } from './read-only-banner';
import type { RegionSet } from './region-set';
import { NO_REGIONS, replaceFrameContent } from './region-set';
import type { Ribbon } from './ribbon/ribbon';
import { createRibbon } from './ribbon/ribbon';
import { mountRibbonCustomizationStyle } from './ribbon/ribbon-customization-style';
import type { RibbonHandlers } from './ribbon/ribbon-types';
import type { RunProgramNoticeStack } from './run-program-notices';
import { createRunProgramNoticeStack } from './run-program-notices';
import type { ShortcutPanel } from './shortcut-panel';
import { createShortcutPanel } from './shortcut-panel';
import type { SignatureBadge } from './signature-badge';
import { createSignatureBadge } from './signature-badge';
import type { StatusBar } from './status-bar';
import { createStatusBar } from './status-bar';
import type { ThumbnailRail, ThumbnailRailMenuDeps } from './thumbnails';
import { createThumbnailRail } from './thumbnails';
import type { TitleBar, TitleBarDeps } from './title-bar';
import { createTitleBar } from './title-bar';

export interface ChromeOptions {
	showToolbar: boolean;
	showThumbnails: boolean;
	/**
	 * Mount the compatibility warning toast stack (default true). When false the
	 * stack is never built and `setCompatToasts` is a no-op; the store still
	 * collects the warnings.
	 */
	showCompatibilityToasts?: boolean;
	/** Show the ribbon's editing surface (tab bar + Home/Insert/View content); default true. */
	showFormatToolbar: boolean;
	/** Build the property inspector panel (default true; shown only when editable). */
	showInspector: boolean;
	/**
	 * The region set that mounts host-replaced panels (`customization.regions`);
	 * omitted: every built-in panel is rendered.
	 */
	regions?: RegionSet;
	/** Close the inspector (the `inspector` region's `close`). */
	closeInspector?: () => void;
	/** Host customisation region gates (default true): see `customization-lifecycle`. */
	showTitleBar?: boolean;
	showStatusBar?: boolean;
	showNotes?: boolean;
	/** Whether editing is initially enabled (gates ribbon tab content/inspector visibility). */
	editable: boolean;
	/**
	 * Individually hidden toolbar buttons/ribbon tabs (default: nothing
	 * hidden). Threaded down to every chrome surface that renders a hideable
	 * action so DOM nodes for hidden actions are never constructed.
	 */
	hiddenActions?: readonly ToolbarActionId[];
	/** Every ribbon handler (nav/primary/file/insert/edit/findReplace). */
	ribbonHandlers: RibbonHandlers;
	/**
	 * The slides pane thumbnail context menu's multi-select bulk operations
	 * (New Slide/Duplicate/Delete/Layout/Hide/Add Section). Omit to fall back
	 * to the rail's single-slide "+ Add Slide" behaviour only, with no
	 * right-click menu or Ctrl/Shift multi-select.
	 */
	thumbnailMenu?: ThumbnailRailMenuDeps;
	/** Inspector actions (geometry + shape fill/stroke). */
	inspectorHandlers: InspectorHandlers;
	/**
	 * Slide-show toolbar actions (annotation tools, presenter view, end show).
	 * Navigation and exit reuse `ribbonHandlers.nav`; only the annotation and
	 * presenter-console actions have no ribbon equivalent, so they arrive here.
	 */
	presentationToolbarHandlers: Pick<
		PresentationToolbarHandlers,
		'setTool' | 'setColor' | 'toggleBlackboard' | 'clearAnnotations' | 'togglePresenterView'
	>;
	/** PowerPoint-style top chrome, built when the toolbar is visible. */
	titleBar: TitleBarDeps;
	/** Optional File > Account sign-in hook point; disabled/absent by default. */
	accountAuth?: AccountAuthConfig;
	/**
	 * The UI locale this chrome's labels are built in (a locale switch rebuilds
	 * the chrome); the signature badge words its state in it. Default `'en'`.
	 */
	locale?: string;
	/** Signature badge click: opens File > Info > Digital Signatures. */
	onOpenSignatures?(): void;
	onSelectSlide(index: number): void;
	/** Header click on the notes panel; shares the ribbon Notes button's handler. */
	onToggleNotes(): void;
	/** Fired when the notes textarea commits (change/blur) in editable mode. */
	onCommitNotes(notes: string, notesSegments?: TextSegment[]): void;
	/** "Enable Editing" click on the Protected View banner. */
	onEnableEditing(): void;
	/** "Edit anyway" click on the read-only recommendation banner. */
	onEditAnywayFromReadOnly(): void;
	/** Close click on the read-only recommendation banner. */
	onDismissReadOnlyBanner(): void;
	/** The read-only recommendation banner's password form submit. */
	onSubmitReadOnlyPassword(password: string): void;
	/** The read-only recommendation banner's password form "Cancel". */
	onCancelReadOnlyPasswordPrompt(): void;
	/** Enable Content on the security bar for linked pictures and media. */
	onEnableExternalContent(): void;
	/** The security bar's close button: the linked content stays blocked. */
	onCloseExternalContentBar(): void;
	/** One compatibility toast's own dismiss button. */
	onDismissCompatToast(id: string): void;
	/** The compatibility toast stack's "Dismiss all" button. */
	onDismissAllCompatToasts(): void;
	/** One run-program notice's own dismiss button. */
	onDismissRunProgramNotice(id: string): void;
}

/** The viewer's static DOM skeleton plus the mutable overlay controls. */
export interface ViewerChrome {
	/** `.pptxv` root (focusable; keyboard navigation attaches here). */
	root: HTMLElement;
	/** The tabbed ribbon (primary row, nav row, tab bar + File/Home/Insert/View content); null when disabled. */
	ribbon: Ribbon | null;
	/** Top document title and quick-access row; null when the toolbar is hidden. */
	titleBar: TitleBar | null;
	/** Property inspector panel; null when disabled. */
	inspector: Inspector | null;
	/** Cross-slide accessibility checker results, opened from the View ribbon. */
	accessibility: AccessibilityPanel;
	/** Keyboard-shortcut cheat sheet, toggled by "?". */
	shortcuts: ShortcutPanel;
	/** Dedicated Slide/Notes/Handout master workspace navigation. */
	masterSidebar: MasterViewSidebar;
	thumbnails: ThumbnailRail | null;
	/** Scrollable centring viewport around the stage. */
	viewport: HTMLElement;
	/** Box sized to `canvasSize * scale`; the rendered stage goes inside. */
	stageWrap: HTMLElement;
	/** Collapsible speaker-notes panel docked below the slide area. */
	notes: NotesPanel;
	/** Bottom navigation and zoom bar, matching React's status-bar placement. */
	statusBar: StatusBar | null;
	/** Every host-replaced panel mounted in this chrome; destroyed with it. */
	regions: RegionSet;
	/** Compact menu/edit/save/present toolbar, visible only on phones. */
	mobileToolbar: MobileToolbar | null;
	mobileActionSheets: MobileActionSheets | null;
	/** Persistent exit and navigation affordances for touch slide shows. */
	presentationTouchControls: PresentationTouchControls;
	/** Auto-hiding floating show toolbar (desktop slide-show chrome). */
	presentationToolbar: PresentationToolbar;
	/** Release what the chrome observes (call once, when it is torn down). */
	dispose(): void;
	/** Show or hide the loading overlay; `fontProgress` switches its text to the font download. */
	setLoading(loading: boolean, fontProgress?: DeckWebfontProgress | null): void;
	setError(message: string | null): void;
	setEmpty(empty: boolean): void;
	setPresenting(presenting: boolean): void;
	/**
	 * Move the Quick Access strip between the title bar (above the Ribbon,
	 * PowerPoint's default) and a dedicated row directly under the Ribbon
	 * (Options > Quick Access Toolbar > position). A no-op when the toolbar is
	 * hidden, since neither the title bar nor the strip exist.
	 */
	setQuickAccessPosition(position: 'above' | 'below'): void;
	/** Show/hide the Protected View "Enable Editing" banner. */
	setProtectedView(active: boolean): void;
	/**
	 * Show the loaded deck's verified signature state in the badge under the
	 * Ribbon; no badge for an unsigned deck. A no-op when the toolbar is hidden.
	 */
	setSignatures(summary: SignatureSummary | undefined): void;
	/** Show/hide + populate the read-only recommendation banner. */
	setReadOnlyRecommendation(
		recommendation: ReadOnlyRecommendation | null,
		dismissed: boolean,
		passwordState: {
			promptOpen: boolean;
			error: ModifyPasswordErrorReason | null;
			checking: boolean;
		},
	): void;
	/** Show (or remove) the security bar for linked pictures and media. */
	setExternalContentBar(visible: boolean): void;
	/**
	 * Replace the compatibility-warning toast stack. `rightInset` (default 0)
	 * is the open format/inspector panel's width, so the stack clears it
	 * instead of rendering under its content; see {@link CompatToastStack.update}.
	 */
	setCompatToasts(toasts: readonly CompatibilityWarningToast[], rightInset?: number): void;
	/** Replace the running-show "Run program" notice stack. */
	setRunProgramNotices(notices: readonly RunProgramNotice[]): void;
}

/**
 * Build the viewer chrome: ribbon (optional), thumbnail rail (optional),
 * viewport + stage host, and the loading/error/empty overlays. Pure DOM
 * assembly; all behaviour is wired by the caller through the handlers.
 */
export function buildViewerChrome(
	doc: Document,
	t: Translator,
	options: ChromeOptions,
): ViewerChrome {
	const regions = options.regions ?? NO_REGIONS;
	const root = createEl(doc, 'div', 'pptxv');
	root.setAttribute('data-pptx-theme-root', '');
	root.dataset.pptxEditorChrome = '';
	root.tabIndex = 0;
	root.setAttribute('role', 'region');
	root.setAttribute('aria-label', t('pptx.titleBar.defaultFileName'));
	root.setAttribute('aria-busy', 'false');
	// In editable mode the slide stage owns all touch gestures (see the
	// `.pptxv-editable .pptxv-stage-wrap { touch-action: none }` rule) so a finger
	// drag/resize is a move, not a browser pan/zoom. Kept in sync at runtime by
	// state-sync when `setEditable` toggles.
	root.classList.toggle('pptxv-editable', options.editable);

	let titleBar: TitleBar | null = null;
	let ribbon: Ribbon | null = null;
	let quickAccessRow: HTMLElement | null = null;
	let quickAccessDetached = false;
	if (options.showToolbar && options.showTitleBar !== false) {
		titleBar = createTitleBar(doc, t, {
			...options.titleBar,
			// Mirror the strip's own visibility onto the below-the-ribbon dock so
			// a read-only view or "Show Quick Access Toolbar" off does not leave
			// an empty bordered row when the strip lives there.
			onQuickAccessVisibilityChange: (hidden) => {
				if (quickAccessDetached && quickAccessRow) {
					quickAccessRow.hidden = hidden;
				}
				options.titleBar.onQuickAccessVisibilityChange?.(hidden);
			},
		});
		root.appendChild(titleBar.el);
	}
	if (options.showToolbar) {
		ribbon = createRibbon(
			doc,
			t,
			options.ribbonHandlers,
			options.hiddenActions,
			options.accountAuth,
		);
		ribbon.setFileName(options.titleBar.fileName);
		if (!options.showFormatToolbar) {
			ribbon.setEditable(false);
		}
		root.appendChild(ribbon.el);
		const commentsRibbon = ribbon;
		root.addEventListener('pptx-comments-visibility', (event) => {
			commentsRibbon.setCommentsOpen(event instanceof CustomEvent && event.detail === true);
		});
		// Group / control hiding from the host customisation (`ribbon.hiddenGroups`
		// / `hiddenButtons`): one scoped stylesheet built by shared. A
		// customisation change rebuilds the chrome, and with it this element.
		mountRibbonCustomizationStyle(doc, root, options.ribbonHandlers.nav.getCustomization?.());
		// Below-the-Ribbon Quick Access dock (Options > Quick Access Toolbar).
		// Hidden until `setQuickAccessPosition('below')` moves the live strip
		// element in; otherwise it stays docked inside the title bar.
		quickAccessRow = createEl(doc, 'div', 'pptxv-qat-row');
		quickAccessRow.hidden = true;
		root.appendChild(quickAccessRow);
	}
	const signatureBadge: SignatureBadge | null = options.showToolbar
		? createSignatureBadge(doc, () => options.onOpenSignatures?.())
		: null;
	if (signatureBadge) {
		root.appendChild(signatureBadge.el);
	}
	const protectedViewBanner: ProtectedViewBanner | null = options.showToolbar
		? createProtectedViewBanner(doc, t, () => options.onEnableEditing())
		: null;
	if (protectedViewBanner) {
		root.appendChild(protectedViewBanner.el);
	}
	const readOnlyBanner: ReadOnlyBanner | null = options.showToolbar
		? createReadOnlyBanner(
				doc,
				t,
				() => options.onEditAnywayFromReadOnly(),
				() => options.onDismissReadOnlyBanner(),
				(password) => options.onSubmitReadOnlyPassword(password),
				() => options.onCancelReadOnlyPasswordPrompt(),
			)
		: null;
	if (readOnlyBanner) {
		root.appendChild(readOnlyBanner.el);
	}
	// Shown with or without the toolbar: it is the only way to download the content
	// of a deck opened with it blocked (the suite's Simple view has no ribbon).
	const externalContentBar = createExternalContentBar(
		doc,
		t,
		() => options.onEnableExternalContent(),
		() => options.onCloseExternalContentBar(),
	);
	root.appendChild(externalContentBar.anchor);
	let mobileActionSheets: MobileActionSheets | null = null;
	const mobileToolbar = options.showToolbar
		? createMobileToolbar(
				doc,
				t,
				{
					openMenu: () => mobileActionSheets?.toggle('menu'),
					undo: options.ribbonHandlers.primary.undo,
					redo: options.ribbonHandlers.primary.redo,
					save: options.ribbonHandlers.file.save,
					present: options.ribbonHandlers.slideShow.startFromCurrent,
				},
				options.hiddenActions,
			)
		: null;
	if (mobileToolbar) {
		mobileToolbar.setEditState({ editable: options.editable, canUndo: false, canRedo: false });
		root.appendChild(mobileToolbar.el);
	}

	const body = createEl(doc, 'div', 'pptxv-body');
	body.dataset.pptxChrome = 'body';
	root.appendChild(body);
	const accessibility = createAccessibilityPanel(doc, t, options.onSelectSlide);
	root.appendChild(accessibility.el);
	const shortcuts = createShortcutPanel(doc, t);
	root.appendChild(shortcuts.el);
	const masterSidebar = createMasterViewSidebar(doc, t);
	body.appendChild(masterSidebar.el);

	let thumbnails: ThumbnailRail | null = null;
	if (options.showThumbnails) {
		// The pinned Add Slide footer reuses the ribbon Home > New Slide action.
		thumbnails = createThumbnailRail(
			doc,
			t,
			options.onSelectSlide,
			() => options.ribbonHandlers.edit.addSlide(),
			options.thumbnailMenu,
		);
		body.appendChild(thumbnails.el);
		replaceFrameContent(thumbnails.el, regions, 'slidesPane');
	}

	const viewport = createEl(doc, 'div', 'pptxv-viewport');
	// A touch long-press opens the canvas and element menus (issue #290).
	viewport.setAttribute('data-pptx-touch-press', 'menu');
	viewport.setAttribute('data-pptx-viewport', '');
	body.appendChild(viewport);

	let inspector: Inspector | null = null;
	if (options.showInspector) {
		inspector = createInspector(doc, t, options.inspectorHandlers);
		inspector.setEditable(options.editable);
		body.appendChild(inspector.el);
		replaceFrameContent(inspector.el, regions, 'inspector', { close: options.closeInspector });
	}

	const stageWrap = createEl(doc, 'div', 'pptxv-stage-wrap');
	viewport.appendChild(stageWrap);

	const emptyMessage = createEl(doc, 'div', 'pptxv-empty');
	emptyMessage.textContent = t('pptx.statusBar.noSlides');
	emptyMessage.hidden = true;
	viewport.appendChild(emptyMessage);

	// Docked below the slide area (thumbnails + viewport), spanning the full
	// chrome width, so it stays visible regardless of the thumbnail rail.
	const notes = createNotesPanel(doc, t, options.onToggleNotes, options.onCommitNotes);
	root.appendChild(notes.el);
	if (options.showNotes === false) {
		notes.el.style.display = 'none';
	} else {
		replaceFrameContent(notes.el, regions, 'notes');
	}

	const statusBar =
		options.showToolbar && options.showStatusBar !== false
			? createStatusBar(
					doc,
					t,
					{
						toggleNotes: options.ribbonHandlers.nav.toggleNotes,
						normalView: options.ribbonHandlers.nav.normalView,
						openSlideSorter: options.ribbonHandlers.nav.openSlideSorter,
						togglePresentation: options.ribbonHandlers.nav.togglePresentation,
						zoomIn: options.ribbonHandlers.nav.zoomIn,
						zoomOut: options.ribbonHandlers.nav.zoomOut,
						zoomToFit: options.ribbonHandlers.nav.zoomToFit,
					},
					options.hiddenActions,
				)
			: null;
	if (statusBar) {
		root.appendChild(statusBar.el);
		// The status bar is a custom element that renders its own children, so the
		// host's region takes its place as a sibling instead of living inside it.
		const replacement = regions.mount('statusBar', root);
		if (replacement) {
			statusBar.el.style.display = 'none';
			// Same hide rules as the built-in (presenting, phones).
			replacement.el.classList.add('pptxv-statusbar');
			statusBar.el.after(replacement.el);
		}
	}
	mobileActionSheets = options.showToolbar
		? createMobileActionSheets(
				doc,
				t,
				options.ribbonHandlers,
				options.onSelectSlide,
				inspector?.el ?? null,
				options.hiddenActions,
				() => ribbon?.el.querySelector('pptx-ui-ribbon-insert') ?? null,
			)
		: null;
	if (mobileActionSheets) {
		mobileActionSheets.setEditable(options.editable);
		root.appendChild(mobileActionSheets.el);
	}
	const presentationTouchControls = createPresentationTouchControls(
		doc,
		t,
		{
			previous: options.ribbonHandlers.nav.prev,
			next: options.ribbonHandlers.nav.next,
			exit: options.ribbonHandlers.nav.togglePresentation,
		},
		options.hiddenActions,
	);
	presentationTouchControls.update(0, 0);
	root.appendChild(presentationTouchControls.el);

	// The desktop bar measures its bottom trigger zone against `root`, which is
	// also the element the Fullscreen API promotes, so the zone stays correct in
	// and out of fullscreen without re-reading the viewport.
	const presentationToolbar = createPresentationToolbar(doc, t, root, {
		previous: options.ribbonHandlers.nav.prev,
		next: options.ribbonHandlers.nav.next,
		end: options.ribbonHandlers.nav.togglePresentation,
		...options.presentationToolbarHandlers,
	});
	root.appendChild(presentationToolbar.el);

	// Load-diagnostics toast stack, bottom-right of the chrome; not part of the
	// slide-show surface, so it mounts on `root` alongside the touch/desktop
	// show controls rather than inside `body`.
	// The host's `showCompatibilityToasts: false` skips the stack entirely.
	const compatToasts =
		options.showCompatibilityToasts === false
			? null
			: createCompatToastStack(
					doc,
					t,
					(id) => options.onDismissCompatToast(id),
					() => options.onDismissAllCompatToasts(),
				);
	// The observer keeps the notes strip (and through it the whole chrome) alive until disposed.
	let stopNotesHeight: () => void = () => undefined;
	if (compatToasts) {
		root.appendChild(compatToasts.el);
		// The notes strip is docked between the canvas and the status bar, so the
		// stack has to clear its live height (it grows when the pane expands and
		// reads 0 while hidden, e.g. presenting or on mobile).
		stopNotesHeight = observeElementHeight(notes.el, (height) =>
			compatToasts.setBottomInset(height),
		);
	}

	// "Run program" notices for a running show; same anchor as the compat
	// toasts (the two never compete for the same screen: compat toasts are
	// load diagnostics, these only appear while presenting).
	const runProgramNotices: RunProgramNoticeStack = createRunProgramNoticeStack(doc, t, (id) =>
		options.onDismissRunProgramNotice(id),
	);
	root.appendChild(runProgramNotices.el);

	const loadingOverlay = createEl(doc, 'div', 'pptxv-overlay pptxv-loading');
	const loadingMessage = createEl(doc, 'div');
	loadingOverlay.style.flexDirection = 'column';
	loadingOverlay.dataset.pptxLoadPreviewHost = '';
	loadingOverlay.append(loadingMessage);
	loadingOverlay.setAttribute('role', 'status');
	loadingOverlay.setAttribute('aria-live', 'polite');
	loadingOverlay.hidden = true;
	root.appendChild(loadingOverlay);

	const errorOverlay = createEl(doc, 'div', 'pptxv-overlay pptxv-error');
	errorOverlay.setAttribute('role', 'alert');
	const errorMessage = createEl(doc, 'div', 'pptxv-error-message');
	errorOverlay.appendChild(errorMessage);
	errorOverlay.hidden = true;
	root.appendChild(errorOverlay);
	// The shared chrome sheet selects panes and wrappers by the attributes this writes.
	const stopChromeState = observeEditorChromeState(root);

	return {
		root,
		ribbon,
		titleBar,
		inspector,
		accessibility,
		shortcuts,
		masterSidebar,
		thumbnails,
		viewport,
		stageWrap,
		notes,
		statusBar,
		mobileToolbar,
		mobileActionSheets,
		presentationTouchControls,
		presentationToolbar,
		regions,
		dispose() {
			presentationToolbar.dispose();
			stopNotesHeight();
			stopChromeState();
		},
		setLoading(loading, fontProgress) {
			loadingOverlay.hidden = !loading;
			loadingMessage.textContent = fontProgress
				? t('pptx.viewer.loadingFonts', { loaded: fontProgress.loaded, total: fontProgress.total })
				: t('pptx.common.loading');
			root.setAttribute('aria-busy', String(loading));
			// After the deck is shown its webfonts may still be downloading.
			statusBar?.setFontProgress(fontProgress ?? null);
		},
		setError(message) {
			errorOverlay.hidden = message === null;
			errorMessage.textContent = message ?? '';
		},
		setEmpty(empty) {
			emptyMessage.hidden = !empty;
			stageWrap.hidden = empty;
		},
		setPresenting(presenting) {
			root.classList.toggle('pptxv-presenting', presenting);
			// The bar owns an auto-hide timer and a document mousemove listener;
			// both are armed only for the duration of the show.
			presentationToolbar.setPresenting(presenting);
		},
		setQuickAccessPosition(position) {
			if (!titleBar || !quickAccessRow) {
				return;
			}
			if (position === 'below') {
				quickAccessRow.appendChild(titleBar.getQuickAccessElement());
				quickAccessDetached = true;
				// The title bar reports whether the docked strip has anything to show
				// (Options > "Show Quick Access Toolbar" off, or a read-only chrome):
				// an empty docked row would otherwise still draw its border.
				titleBar.setQuickAccessDetached(true);
			} else {
				quickAccessDetached = false;
				titleBar.dockQuickAccessElement();
				quickAccessRow.hidden = true;
				titleBar.setQuickAccessDetached(false);
			}
		},
		setProtectedView(active) {
			protectedViewBanner?.setActive(active);
		},
		setSignatures(summary) {
			signatureBadge?.update(signatureStatusView(summary, options.locale));
		},
		setReadOnlyRecommendation(recommendation, dismissed, passwordState) {
			readOnlyBanner?.update(recommendation, dismissed, passwordState);
		},
		setExternalContentBar(visible) {
			externalContentBar.update(visible);
		},
		setCompatToasts(toasts, rightInset) {
			compatToasts?.update(toasts, rightInset);
		},
		setRunProgramNotices(notices) {
			runProgramNotices.update(notices);
		},
	};
}
